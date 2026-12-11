//! 位旋转统计：任意分块下的流式记录折叠。
//!
//! 记录流：每条 5 字节，1 字节 tag + 4 字节大端字。
//! tag 小于 4 的记录计入统计（并按最小左旋距离更新直方图），
//! 其余 tag 的整条记录拒绝且不影响其后的记录；末尾不足一条记录的字节丢弃。
//!
//! 设计要点
//! --------
//! - 语义上等价于先把所有块拼接成一条连续字节流，再从偏移 0 起按 5 字节
//!   定长切帧。实现不拼接、不复制：块间只保留至多 4 字节的残尾
//!   （[`fold_bits`] 内的 `carry`），跨块帧在栈上拼齐后处理。
//! - 全部状态都在调用栈上（`RotStats` 按值返回、carry 为定长数组），
//!   `fold_bits` 不发生任何堆分配，也没有可变全局状态，因此同一批数据
//!   重复投喂结果恒定，多线程并发调用同一份切片也不存在数据竞争。
//! - [`min_rotation`] 用 32 位候选掩码做位并行词法过滤，复杂度为
//!   至多 32 轮、随机字通常 5~6 轮即收敛，且与逐旋转朴素参照逐项一致。

/// 折叠结果：合法记录数、被拒绝条数、各旋转距离（0..=31）的计数。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RotStats {
    pub records: u64,
    pub rejected: u64,
    pub hist: [u64; 32],
}

/// 一个字的最小左旋值，以及取到该值所需的最小左旋位数。
///
/// 平局规则与朴素实现一致：`r = 0..=31` 依次比较，仅在严格更小时更新，
/// 因此多个旋转得到同一最小值（周期字）时返回最小的 `r`。
#[inline]
pub fn min_rotation(word: u32) -> (u32, u32) {
    // 把 word 的最高位起 32 个比特反转为掩码 B：
    // B 的第 r 位恰好是 word 从最高位起第 r 个比特，
    // 也就是 `word.rotate_left(r)` 的最高位（两个 u32 的数值比较
    // 等价于其最高位起比特串的字典序比较）。
    let bits = word.reverse_bits();

    // cand 的第 r 位为 1 表示旋转起点 r 仍在候选集合中。
    let mut cand: u32 = u32::MAX;

    // 逐位做字典序过滤：第 k 轮比较各候选旋转的第 k 个比特。
    // m 的第 r 位 = 候选 r 的第 k 个比特 = bits 的第 (r+k) mod 32 位，
    // 即 `bits.rotate_right(k)` 的第 r 位。
    for k in 0u32..32 {
        let m = bits.rotate_right(k);
        // 当前候选中第 k 位为 0 的那些；二进制字母表下最小比特只可能是 0/1。
        let with_zero = cand & !m;
        cand = if with_zero != 0 {
            // 存在第 k 位为 0 的候选：最小前缀比特是 0，只保留它们。
            with_zero
        } else {
            // 所有候选该位都是 1：保留全部（cand & m == cand）。
            cand & m
        };

        // 只剩唯一候选时它就是唯一（或最早）最小旋转，无需再比后续位。
        if cand.is_power_of_two() {
            break;
        }
    }

    // 周期字会留下多个并列最小起点；trailing_zeros 取最小起点 r，
    // 正好对应朴素实现“严格小于才更新”的平局选择。
    let dist = cand.trailing_zeros();
    (word.rotate_left(dist), dist)
}

/// 处理一条已经完整取到的记录帧（标量路径，也用于跨块拼出的边界帧）。
#[inline(always)]
fn account_frame(stats: &mut RotStats, tag: u8, word: u32) {
    if tag < 4 {
        stats.records += 1;
        let (_, dist) = min_rotation(word);
        // dist 由候选掩码的 trailing_zeros 得到，必在 0..=31。
        stats.hist[dist as usize] += 1;
    } else {
        stats.rejected += 1;
    }
}

/// 与仓库朴素参照同构的 31 次旋转扫描，只返回距离。
///
/// 用作 SIMD 快速路径中极少数未在 K 轮内收敛车道的冷回退；
/// 写成独立的 `#[inline(never)]` 函数，避免把大循环内联进热核造成
/// 寄存器压力与代码膨胀。
#[inline(never)]
fn naive_rotation_dist(word: u32) -> u32 {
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

/// 连续、帧对齐（`body.len() % 5 == 0`）的标量折叠体。
#[inline]
fn fold_body_scalar(stats: &mut RotStats, body: &[u8]) {
    let mut i = 0usize;
    while i < body.len() {
        let tag = body[i];
        let word = u32::from_be_bytes([body[i + 1], body[i + 2], body[i + 3], body[i + 4]]);
        account_frame(stats, tag, word);
        i += 5;
    }
}

#[cfg(target_arch = "x86_64")]
mod simd {
    use super::naive_rotation_dist;
    use super::RotStats;
    use std::arch::x86_64::*;

    /// 一轮 q 编号候选掩码的位并行字典序过滤（AVX2，8 条记录并行）。
    ///
    /// 每个 256 位车道对应一条记录的 `cand: u32`（候选旋转起点 q 的掩码，
    /// q = 31 - r，r 为规范左旋距离）。第 k 轮比较各候选旋转的第 k 个比特，
    /// 该比特掩码恰为该记录字的 `rotate_left(k)`。
    macro_rules! round {
        ($cand:expr, $wv:expr, $zero:expr, $k:literal, $rk:literal) => {{
            // rol(w, k) = (w << k) | (w >> (32 - k))；k=0 时两侧均为 w。
            let m = _mm256_or_si256(_mm256_slli_epi32($wv, $k), _mm256_srli_epi32($wv, $rk));
            // z = cand & !m：本轮第 k 位为 0 的候选。
            let z = _mm256_andnot_si256(m, $cand);
            // 每条车道判断 z 是否为 0（即该记录的候选本轮是否全为 1）。
            let z0 = _mm256_cmpeq_epi32(z, $zero);
            let cm = _mm256_and_si256($cand, m);
            // z != 0 的车道保留 z（最小前缀比特为 0），否则保留 cand & m。
            $cand = _mm256_blendv_epi8(z, cm, z0);
        }};
    }

    /// AVX2 批量折叠：每批 8 条记录（40 字节），跨记录做位并行锦标赛。
    ///
    /// 安全性：所有切片访问都由 `i + 40 <= body.len()` 与帧内偏移界保证；
    /// SIMD 只读写栈上定长数组与调用者提供的 `body`，无堆分配、无全局状态。
    #[target_feature(enable = "avx2")]
    pub unsafe fn fold_body_avx2(stats: &mut RotStats, body: &[u8]) {
        let mut i = 0usize;

        while i + 40 <= body.len() {
            let mut words = [0u32; 8];
            let mut tags = [0u8; 8];
            // 安全前提：循环条件保证 i + 40 <= body.len()；每帧 5 字节，
            // 第 j 帧的 u32 读位于 i + 5j + 1 .. i + 5j + 4，
            // j=7 时最远读到 i + 39，仍在 body 内。
            let base = body.as_ptr().wrapping_add(i);
            for j in 0..8 {
                let o = j * 5;
                tags[j] = *base.add(o);
                let p = base.add(o + 1) as *const u32;
                words[j] = u32::from_be(p.read_unaligned());
            }

            let wv = _mm256_loadu_si256(words.as_ptr() as *const __m256i);
            let zero = _mm256_setzero_si256();
            let mut cand = _mm256_set1_epi32(u32::MAX as i32);

            round!(cand, wv, zero, 0, 0);
            round!(cand, wv, zero, 1, 31);
            round!(cand, wv, zero, 2, 30);
            round!(cand, wv, zero, 3, 29);
            round!(cand, wv, zero, 4, 28);
            round!(cand, wv, zero, 5, 27);
            round!(cand, wv, zero, 6, 26);
            round!(cand, wv, zero, 7, 25);
            round!(cand, wv, zero, 8, 24);
            round!(cand, wv, zero, 9, 23);
            round!(cand, wv, zero, 10, 22);

            let mut masks = [0u32; 8];
            _mm256_storeu_si256(masks.as_mut_ptr() as *mut __m256i, cand);

            for j in 0..8 {
                // 收敛为唯一候选时，q 掩码的 leading_zeros 就是规范左旋距离 r
                // （q = 31 - r，最小 r 对应最大 q）。
                // 未收敛（周期并列或前缀尚未区分）的极少数车道走精确标量回退。
                let dist = if masks[j].is_power_of_two() {
                    masks[j].leading_zeros()
                } else {
                    naive_rotation_dist(words[j])
                };
                if tags[j] < 4 {
                    stats.records += 1;
                    stats.hist[dist as usize] += 1;
                } else {
                    stats.rejected += 1;
                }
            }

            i += 40;
        }

        // 不足 8 条的尾批（每块最多 7 条）走标量。
        while i < body.len() {
            let tag = body[i];
            let word = u32::from_be_bytes([body[i + 1], body[i + 2], body[i + 3], body[i + 4]]);
            super::account_frame(stats, tag, word);
            i += 5;
        }
    }
}

/// 连续帧对齐体的分派：x86_64 且运行时支持 AVX2 时走向量批量内核，
/// 否则走纯标量内核。功能在任何目标上都正确，性能路径按 CPU 能力选择。
#[inline]
fn fold_body(stats: &mut RotStats, body: &[u8]) {
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx2") {
            // SAFETY: 已通过运行时特性检测确认 AVX2 可用；函数内部所有
            // 切片/栈数组访问均有界，且不涉及别名或未初始化内存。
            unsafe {
                simd::fold_body_avx2(stats, body);
            }
            return;
        }
    }
    fold_body_scalar(stats, body);
}

/// 按分块折叠整路记录流。
///
/// 任意块切分（含空块、逐字节块、块在记录中间断开、末尾残 1..4 字节）
/// 都等价于先拼接再按 5 字节定长解析；任何畸形输入都不会 panic 或越界，
/// 函数返回后调用方可以继续投喂新的一批数据。
#[inline]
pub fn fold_bits(chunks: &[&[u8]]) -> RotStats {
    let mut stats = RotStats::default();

    // 上一块末尾不足一条记录的残尾，长度始终 < 5（实际 0..=4）。
    let mut carry = [0u8; 4];
    let mut carry_len = 0usize;

    for chunk in chunks {
        let mut rest = *chunk;

        // 先把上一块的残尾与当前块开头拼成一条完整帧。
        if carry_len != 0 {
            let need = 5 - carry_len; // 补齐一条帧还需要的字节数（1..=4）
            if rest.len() < need {
                // 当前块连补齐都不够：全部并入残尾，等下一块。
                // 此时 carry_len + rest.len() < 5，故不会超过 carry 的 4 字节容量。
                carry[carry_len..carry_len + rest.len()].copy_from_slice(rest);
                carry_len += rest.len();
                continue;
            }

            let mut frame = [0u8; 5];
            frame[..carry_len].copy_from_slice(&carry[..carry_len]);
            frame[carry_len..5].copy_from_slice(&rest[..need]);
            let word = u32::from_be_bytes([frame[1], frame[2], frame[3], frame[4]]);
            account_frame(&mut stats, frame[0], word);

            rest = &rest[need..];
            // carry_len 会在本块末尾被新残尾长度覆盖，无需在此清零。
        }

        // 此刻 rest 的起点与全局 5 字节帧边界对齐。
        let frame_count = rest.len() / 5;
        let body_len = frame_count * 5;

        // 热路径：连续帧对齐体交给 AVX2 批量内核（运行时检测）或标量内核。
        // body_len <= rest.len()，内部按 5 字节定长推进，索引全部有界。
        fold_body(&mut stats, &rest[..body_len]);

        // 块尾不足一帧的字节留作下一块的 carry；流结束时直接丢弃。
        let tail = &rest[body_len..];
        carry[..tail.len()].copy_from_slice(tail);
        carry_len = tail.len();
    }

    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 仓库 tests/spec.rs 中朴素参照的同构实现，用于大规模对拍。
    fn naive_min(word: u32) -> (u32, u32) {
        let mut best = word;
        let mut dist = 0u32;
        for r in 1..32 {
            let v = word.rotate_left(r);
            if v < best {
                best = v;
                dist = r;
            }
        }
        (best, dist)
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
    fn min_rotation_matches_naive_random_and_edges() {
        let mut total = 0usize;
        for seed in [
            0x9e37_79b9_7f4a_7c15u64,
            0x0123_4567_89ab_cdef,
            0xdead_beef_cafe_f00d,
            0x1234_5678_9abc_def0,
        ] {
            for word in lcg_words(200_000, seed) {
                assert_eq!(min_rotation(word), naive_min(word), "word={word:#x}");
                total += 1;
            }
        }
        for word in [
            0u32,
            1,
            2,
            3,
            0x8000_0000,
            0x7fff_ffff,
            0xffff_ffff,
            0x0000_ffff,
            0xffff_0000,
            0x0101_0101,
            0x5555_5555,
            0xaaaa_aaaa,
            0x1234_5678,
            0x89ab_cdef,
            0x00ff_00ff,
            0xff00_ff00,
            0x0f0f_0f0f,
            0xf0f0_f0f0,
            0b0000_0000_0000_0000_0000_0000_0000_0001,
            0b1000_0000_0000_0000_0000_0000_0000_0000,
        ] {
            assert_eq!(min_rotation(word), naive_min(word), "edge word={word:#x}");
        }
        assert_eq!(total, 800_000);
    }

    #[test]
    fn min_rotation_is_invariant_under_rotation() {
        for word in lcg_words(20_000, 0x5151_5151_5151_5151) {
            let (value, _) = min_rotation(word);
            for r in 0..32u32 {
                let rotated = word.rotate_left(r);
                let (again, d) = min_rotation(rotated);
                assert_eq!(value, again, "word={word:#x} r={r}");
                assert!(d < 32);
                // d 是相对于 rotated 的最小左旋距离，组合回原字的旋转量。
                assert_eq!(rotated.rotate_left(d), value);
                assert_eq!(word.rotate_left((r + d) % 32), value);
                assert_eq!(again, naive_min(rotated).0);
            }
        }
    }

    #[test]
    fn fold_empty_and_degenerate() {
        assert_eq!(fold_bits(&[]), RotStats::default());
        assert_eq!(fold_bits(&[&[0u8, 1, 2], &[3]]), RotStats::default());
        let stats = fold_bits(&[&[0u8, 0, 0, 0, 0]]);
        assert_eq!(stats.records, 1);
        assert_eq!(stats.rejected, 0);
        assert_eq!(stats.hist[0], 1);
        assert_eq!(min_rotation(0), (0, 0));

        // 只有 tag、只有 tag+部分字、半个字等残字节一律不计数、不 panic。
        for input in [
            &[][..],
            &[1u8][..],
            &[1, 2][..],
            &[1, 2, 3][..],
            &[1, 2, 3, 4][..],
        ] {
            assert_eq!(fold_bits(&[input]), RotStats::default());
        }
    }

    #[test]
    fn fold_matches_concatenated_naive_under_many_splits() {
        let words = lcg_words(3000, 0xc0ffee_1234_5678);
        let mut raw = Vec::new();
        let mut mask = 0x1234_5678_9abc_def0u64 | 1;
        for (i, w) in words.iter().enumerate() {
            mask = mask
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let tag = if (mask >> 33) % 16 == 0 {
                4 + (i as u8 % 5)
            } else {
                (i as u8) % 4
            };
            raw.push(tag);
            raw.extend_from_slice(&w.to_be_bytes());
        }

        fn naive(chunks: &[&[u8]]) -> RotStats {
            let mut flat = Vec::new();
            for c in chunks {
                flat.extend_from_slice(c);
            }
            let mut s = RotStats::default();
            let mut i = 0;
            while i + 5 <= flat.len() {
                let tag = flat[i];
                let w = u32::from_be_bytes([flat[i + 1], flat[i + 2], flat[i + 3], flat[i + 4]]);
                if tag < 4 {
                    s.records += 1;
                    let (_, d) = naive_min(w);
                    s.hist[d as usize] += 1;
                } else {
                    s.rejected += 1;
                }
                i += 5;
            }
            s
        }

        let whole = [raw.as_slice()];
        let want = naive(&whole);
        assert_eq!(fold_bits(&whole), want);

        // 逐字节。
        let ones: Vec<&[u8]> = raw.chunks(1).collect();
        assert_eq!(fold_bits(&ones), want);

        // 各种固定块长（含 1..13 与非 5 倍数）。
        for block in 1..=13usize {
            let pieces: Vec<&[u8]> = raw.chunks(block).collect();
            assert_eq!(fold_bits(&pieces), want, "block={block}");
        }

        // 伪随机不规则分块。
        let mut pieces = Vec::new();
        let mut i = 0usize;
        let mut step = 1usize;
        while i < raw.len() {
            let end = (i + step).min(raw.len());
            pieces.push(&raw[i..end]);
            i = end;
            step = step * 3 % 17 + 1;
        }
        assert_eq!(fold_bits(&pieces), want);

        // 空块穿插、首尾残片。
        let mixed: Vec<&[u8]> = vec![
            &raw[..7],
            &[],
            &raw[7..raw.len() - 2],
            &[],
            &raw[raw.len() - 2..],
        ];
        assert_eq!(fold_bits(&mixed), naive(&mixed));
    }

    #[test]
    fn malformed_tags_truncation_and_all_cuts() {
        // 严格构造：每条记录都是完整 5 字节帧；tag 越界（200..=255）的帧
        // 计 rejected，且不影响后续帧。任意块长下与逐条期望一致。
        let mut clean = Vec::new();
        let mut want = RotStats::default();
        for i in 0..1000u32 {
            if i % 7 == 3 {
                clean.push(200u8 + (i as u8 % 56)); // 200..=255 越界 tag
                clean.extend_from_slice(&i.to_be_bytes());
                want.rejected += 1;
            } else {
                let tag = (i % 4) as u8;
                let w = (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) as u32;
                clean.push(tag);
                clean.extend_from_slice(&w.to_be_bytes());
                want.records += 1;
                let (_, d) = min_rotation(w);
                want.hist[d as usize] += 1;
            }
        }
        for block in [1usize, 2, 3, 4, 5, 7, 8, 9, 16, 64] {
            let pieces: Vec<&[u8]> = clean.chunks(block).collect();
            assert_eq!(fold_bits(&pieces), want, "block={block}");
        }

        // 流尾只到半个字 / 记录内字节被截断：在完整流后追加 1..=4 个残字节，
        // 残段按参照语义整体丢弃，统计与不加残字节完全相同。
        let base = fold_bits(&[&clean[..]]);
        for tail_len in 1..=4usize {
            let mut with_tail = clean.clone();
            with_tail.extend(std::iter::repeat_n(0xABu8, tail_len));
            assert_eq!(fold_bits(&[&with_tail[..]]), base, "tail_len={tail_len}");
            // 残字节跨块到达：最后一块只有残字节。
            let head = &with_tail[..clean.len()];
            let tail = &with_tail[clean.len()..];
            assert_eq!(fold_bits(&[head, tail]), base, "split tail={tail_len}");
        }
        // 残字节单独成流：任何长度 <5 都得到空统计且不 panic。
        for len in 0..5usize {
            let buf = vec![0xFFu8; len];
            assert_eq!(fold_bits(&[&buf]), RotStats::default());
        }

        // 块与块在任意位置切开（含记录中间）都等价于拼接流。
        for cut in 0..clean.len() {
            assert_eq!(
                fold_bits(&[&clean[..cut], &clean[cut..]]),
                want,
                "cut={cut}"
            );
        }

        // 调用之后仍可继续调用（函数无状态，等价于新批次）。
        assert_eq!(fold_bits(&[&clean[..]]), want);
        assert_eq!(fold_bits(&[&[0u8, 0, 0, 0, 0]]).hist[0], 1);
    }

    #[test]
    fn exhaustive_half_periodic_words_through_simd() {
        // 全部 65536 个由 16 位半字重复两次构成的字，覆盖所有旋转周期
        // 1/2/4/8/16 的并列最小情形（SIMD 中大量车道无法在 K 轮内收敛，
        // 会走 naive 回退；单候选车道走 leading_zeros 映射）。
        let mut raw = Vec::with_capacity(65_536 * 5);
        let mut want = RotStats::default();
        for x in 0u32..65_536 {
            let w = (x << 16) | x;
            raw.push(0); // 合法 tag
            raw.extend_from_slice(&w.to_be_bytes());
            want.records += 1;
            let mut best = w;
            let mut d = 0u32;
            for r in 1..32 {
                let v = w.rotate_left(r);
                if v < best {
                    best = v;
                    d = r;
                }
            }
            want.hist[d as usize] += 1;
        }
        // 整块（AVX2 批量）与逐记录小块（标量/跨块 carry）都要一致。
        assert_eq!(fold_bits(&[raw.as_slice()]), want);
        let pieces: Vec<&[u8]> = raw.chunks(40).collect(); // 恰好 8 条/批
        assert_eq!(fold_bits(&pieces), want);
        let one_each: Vec<&[u8]> = raw.chunks(5).collect();
        assert_eq!(fold_bits(&one_each), want);
    }

    #[test]
    fn replay_is_deterministic() {
        let words = lcg_words(10_000, 777);
        let mut raw = Vec::new();
        for (i, w) in words.iter().enumerate() {
            raw.push((i % 4) as u8);
            raw.extend_from_slice(&w.to_be_bytes());
        }
        let pieces: Vec<&[u8]> = raw.chunks(37).collect();
        let first = fold_bits(&pieces);
        for _ in 0..20 {
            assert_eq!(fold_bits(&pieces), first);
            assert_eq!(fold_bits(&[&raw[..]]), first);
        }
    }
}
