//! 题面硬约束的额外验收（纯功能/并发，不替换分配器）：
//! - 8 线程并发调用 `fold_bits` 处理同一份共享切片，结果与单线程逐条一致；
//! - 多线程各自处理不同批次也互不干扰；
//! - 任意切分 + 重复投喂结果恒定；
//! - 空输入、单记录、尾部残字节、全零字、周期字五类必过。

use std::sync::Barrier;
use std::thread;

use q25_bitrot_hist::{fold_bits, min_rotation, RotStats};
fn lcg_words(count: usize, seed: u64) -> Vec<u32> {
    let mut state = seed | 1;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        out.push((state >> 32) as u32);
    }
    out
}

/// 构造带混合 tag（含越界 tag）的记录流。
fn corpus(records: usize, seed: u64) -> Vec<u8> {
    let words = lcg_words(records, seed);
    let mut raw = Vec::with_capacity(records * 5);
    let mut mask = seed | 1;
    for (i, w) in words.iter().enumerate() {
        mask = mask
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let tag = if (mask >> 33) % 16 == 0 {
            4 + (i as u8 % 252) // 4..=255 的越界 tag，u8 运算不溢出
        } else {
            (i as u8) % 4
        };
        raw.push(tag);
        raw.extend_from_slice(&w.to_be_bytes());
    }
    raw
}

fn naive_dist(word: u32) -> u32 {
    let mut best = word;
    let mut dist = 0u32;
    for r in 1..32 {
        let v = word.rotate_left(r);
        if v < best {
            best = v;
            dist = r;
        }
    }
    dist
}

#[test]
fn eight_threads_match_single_thread() {
    let raw = corpus(200_000, 0x82246_0001);
    let schemes: Vec<Vec<&[u8]>> = vec![
        raw.chunks(raw.len()).collect(), // 整块
        raw.chunks(1).collect(),         // 逐字节
        raw.chunks(9).collect(),         // 9 字节块（跨帧错位）
        raw.chunks(37).collect(),
        raw.chunks(4096).collect(),
    ];

    for (si, chunks) in schemes.iter().enumerate() {
        let want = fold_bits(chunks);

        // 单线程重复投喂必须恒定。
        for _ in 0..5 {
            assert_eq!(fold_bits(chunks), want, "scheme {si} replay");
        }

        // 8 线程同时反复处理同一份共享切片（thread::scope 允许借用局部数据，
        // 作用域结束时自动汇合，工作线程 panic 会传播到主线程）。
        let barrier = Barrier::new(8);
        thread::scope(|scope| {
            for _ in 0..8 {
                let chunks: &[&[u8]] = chunks;
                let want = want.clone();
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    for _ in 0..8 {
                        let got = fold_bits(chunks);
                        assert_eq!(got, want, "scheme {si} thread mismatch");
                    }
                });
            }
        });
    }
}

#[test]
fn concurrent_distinct_batches_are_independent() {
    // 每个线程处理各自的语料，但共用同一个纯函数；结果分别与单线程参照一致。
    let raws: Vec<Vec<u8>> = (0..8).map(|t| corpus(50_000, 0x9000 + t as u64)).collect();
    let wants: Vec<RotStats> = raws.iter().map(|r| fold_bits(&[r.as_slice()])).collect();

    thread::scope(|scope| {
        for t in 0..8 {
            let raw = raws[t].clone();
            let want = wants[t].clone();
            scope.spawn(move || {
                let pieces: Vec<&[u8]> = raw.chunks(13).collect();
                for _ in 0..10 {
                    assert_eq!(fold_bits(&pieces), want);
                    assert_eq!(fold_bits(&[raw.as_slice()]), want);
                }
            });
        }
    });
}

#[test]
fn five_required_classes() {
    // 1) 空输入
    assert_eq!(fold_bits(&[]), RotStats::default());
    assert_eq!(fold_bits(&[&[][..], &[][..]]), RotStats::default());

    // 2) 单记录（tag=0 + 字 0x12345678）
    let word = 0x1234_5678u32;
    let one = [0u8, 0x12, 0x34, 0x56, 0x78];
    let s = fold_bits(&[&one]);
    assert_eq!(s.records, 1);
    assert_eq!(s.rejected, 0);
    let d = naive_dist(word);
    assert_eq!(min_rotation(word), {
        let mut best = word;
        let mut bd = 0;
        for r in 1..32 {
            let x = word.rotate_left(r);
            if x < best {
                best = x;
                bd = r;
            }
        }
        (best, bd)
    });
    assert_eq!(s.hist[d as usize], 1);

    // 3) 尾部残字节：完整记录后随 1..4 残字节（含“半个字”2 字节）
    for tail in 1..=4usize {
        let mut buf = one.to_vec();
        buf.extend(std::iter::repeat_n(0x77, tail));
        let s = fold_bits(&[&buf]);
        assert_eq!(s.records, 1, "tail {tail}");
        assert_eq!(s.hist[d as usize], 1);
    }

    // 4) 全零字：距离 0
    let zeros = [0u8; 5];
    let s = fold_bits(&[&zeros]);
    assert_eq!(s.records, 1);
    assert_eq!(s.hist[0], 1);
    assert_eq!(min_rotation(0), (0, 0));
    let many_zeros = vec![0u8; 5 * 10_000];
    let s = fold_bits(&[&many_zeros]);
    assert_eq!(s.records, 10_000);
    assert_eq!(s.hist[0], 10_000);

    // 5) 周期字：0x01010101（周期 8）、0x55555555（周期 2）与
    //    0xAA55AA55（周期 16，距离交给朴素参照裁定）。
    for word in [0x0101_0101u32, 0x5555_5555, 0xAA55_AA55, 0x00FF_00FF] {
        let expect = naive_dist(word);
        let mut buf = Vec::new();
        buf.push(1); // 合法 tag
        buf.extend_from_slice(&word.to_be_bytes());
        let s = fold_bits(&[&buf]);
        assert_eq!(s.records, 1, "word={word:#x}");
        assert_eq!(
            s.hist[expect as usize], 1,
            "word={word:#x} expect d={expect}"
        );
        assert_eq!(min_rotation(word).1, expect);
    }
}
