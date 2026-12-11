//! 内存约束验收：用线程本地分配记账测量 `fold_bits` 一次调用期间
//! 在当前线程上的堆分配次数与新增峰值。
//!
//! 本文件是独立测试二进制，自定义全局分配器只作用于本进程，
//! 不改变被验收库（q25_bitrot_hist 本身不定义全局分配器）。
//! 线程本地计数使其他测试线程（本二进制内只有这一个测试）互不干扰。

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use q25_bitrot_hist::fold_bits;

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
    static PEAK: Cell<isize> = const { Cell::new(0) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

struct TrackingAlloc;

unsafe impl GlobalAlloc for TrackingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            ALLOCS.with(|c| c.set(c.get() + 1));
            LIVE.with(|l| {
                let n = l.get() + layout.size() as isize;
                l.set(n);
                PEAK.with(|p| {
                    if n > p.get() {
                        p.set(n);
                    }
                });
            });
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        LIVE.with(|l| l.set(l.get() - layout.size() as isize));
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = System.realloc(ptr, layout, new_size);
        if !p.is_null() {
            ALLOCS.with(|c| c.set(c.get() + 1));
            LIVE.with(|l| {
                let n = l.get() + new_size as isize - layout.size() as isize;
                l.set(n);
                PEAK.with(|pk| {
                    if n > pk.get() {
                        pk.set(n);
                    }
                });
            });
        }
        p
    }
}

#[global_allocator]
static TRACKED: TrackingAlloc = TrackingAlloc;

#[derive(Debug)]
struct Mem {
    peak_delta: usize,
    allocs: u64,
}

fn measure<R>(f: impl FnOnce() -> R) -> (R, Mem) {
    let base = LIVE.with(|l| l.get());
    PEAK.with(|p| p.set(base));
    ALLOCS.with(|c| c.set(0));
    let r = f();
    let peak = PEAK.with(|p| p.get());
    let allocs = ALLOCS.with(|c| c.get());
    (
        r,
        Mem {
            peak_delta: (peak - base).max(0) as usize,
            allocs,
        },
    )
}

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

#[test]
fn fold_bits_is_allocation_free_and_far_under_16mib() {
    // 与 src/bin/bench.rs 同量级：800 万条 × 5 字节 = 40 MiB 输入。
    let records = 8_000_000usize;
    let words = lcg_words(records, 0x1234_5678_9abc_def0);
    let mut buf = Vec::with_capacity(records * 5);
    for (i, w) in words.iter().enumerate() {
        buf.push((i as u8) % 4); // 全部合法 tag，聚焦热路径内存行为
        buf.extend_from_slice(&w.to_be_bytes());
    }
    assert_eq!(buf.len(), 40_000_000);
    let chunks = [buf.as_slice()];

    // 预热一次，确认结果规模。
    let warm = fold_bits(&chunks);
    assert_eq!(warm.records, records as u64);
    assert_eq!(warm.rejected, 0);

    let (stats, mem) = measure(|| fold_bits(&chunks));
    assert_eq!(stats, warm);
    assert_eq!(
        mem.allocs, 0,
        "fold_bits 不应发生堆分配，实际 {} 次",
        mem.allocs
    );
    assert_eq!(
        mem.peak_delta, 0,
        "fold_bits 额外堆峰值应为 0，实际 {} 字节",
        mem.peak_delta
    );
    // 题面预算 16 MiB；即便记账口径包含少量栈外状态，也必须远低于此。
    assert!(mem.peak_delta <= 16 * 1024 * 1024);
}

#[test]
fn fold_bits_byte_splits_also_allocation_free() {
    let buf = vec![0u8, 1, 2, 3, 4, 9, 8, 7, 6, 5, 0, 0, 0, 0, 1];
    let pieces: Vec<&[u8]> = buf.chunks(1).collect();
    let (stats, mem) = measure(|| fold_bits(&pieces));
    // 3 条完整帧（15 字节）：tag 0/9/0 -> 2 合法 1 拒绝。
    assert_eq!(stats.records, 2);
    assert_eq!(stats.rejected, 1);
    assert_eq!(mem.allocs, 0);
    assert_eq!(mem.peak_delta, 0);
}
