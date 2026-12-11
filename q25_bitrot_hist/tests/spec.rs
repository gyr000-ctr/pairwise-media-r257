use q25_bitrot_hist::{fold_bits, min_rotation, RotStats};

fn naive_min(word: u32) -> (u32, u32) {
    let mut best = word;
    let mut dist = 0u32;
    let mut r = 1u32;
    while r < 32 {
        let v = word.rotate_left(r);
        if v < best {
            best = v;
            dist = r;
        }
        r += 1;
    }
    (best, dist)
}

fn naive_fold(chunks: &[&[u8]]) -> RotStats {
    let mut flat: Vec<u8> = Vec::new();
    for chunk in chunks {
        flat.extend_from_slice(chunk);
    }
    let mut stats = RotStats {
        records: 0,
        rejected: 0,
        hist: [0; 32],
    };
    let mut i = 0usize;
    while i + 5 <= flat.len() {
        let tag = flat[i];
        let word = u32::from_be_bytes([flat[i + 1], flat[i + 2], flat[i + 3], flat[i + 4]]);
        if tag < 4 {
            stats.records += 1;
            let (_, dist) = naive_min(word);
            stats.hist[dist as usize] += 1;
        } else {
            stats.rejected += 1;
        }
        i += 5;
    }
    stats
}

fn words(count: usize, seed: u64) -> Vec<u32> {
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
fn min_rotation_matches_naive() {
    let mut checked = 0usize;
    for word in words(4096, 0x9e37_79b9_7f4a_7c15) {
        assert_eq!(min_rotation(word), naive_min(word), "word={:#x}", word);
        checked += 1;
    }
    assert!(checked > 0);
    for word in [0u32, 1, 0x8000_0000, 0xFFFF_FFFF, 0x0000_FFFF, 0x0101_0101, 0x5555_5555] {
        assert_eq!(min_rotation(word), naive_min(word), "word={:#x}", word);
    }
}

#[test]
fn canonical_value_is_rotation_invariant() {
    for word in words(512, 0x0123_4567_89ab_cdef) {
        let (value, _) = min_rotation(word);
        let (again, _) = min_rotation(word.rotate_left(17));
        assert_eq!(value, again, "word={:#x}", word);
        assert!(value <= word.rotate_left(5));
        assert_eq!(value, naive_min(word).0);
    }
}

fn stream(words_in: &[u32], bad_mask: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(words_in.len() * 5);
    let mut mask = bad_mask | 1;
    for (i, word) in words_in.iter().enumerate() {
        mask = mask
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let tag = if (mask >> 33) % 16 == 0 { 4 + (i as u8 % 5) } else { (i as u8) % 4 };
        out.push(tag);
        out.extend_from_slice(&word.to_be_bytes());
    }
    out
}

#[test]
fn fold_matches_naive_under_any_split() {
    let words_in = words(5000, 0xdead_beef_cafe_f00d);
    let raw = stream(&words_in, 0);
    let whole: [&[u8]; 1] = [&raw[..]];
    let want = naive_fold(&whole);
    assert_eq!(fold_bits(&whole), want);
    assert!(want.records > 4000);
    assert!(want.rejected > 0);

    // 逐字节送入
    let ones: Vec<&[u8]> = raw.chunks(1).collect();
    assert_eq!(fold_bits(&ones), want);

    // 不规则分块
    let mut pieces: Vec<&[u8]> = Vec::new();
    let mut i = 0usize;
    let mut step = 1usize;
    while i < raw.len() {
        let end = (i + step).min(raw.len());
        pieces.push(&raw[i..end]);
        i = end;
        step = step * 3 % 17 + 1;
    }
    assert_eq!(fold_bits(&pieces), want);

    // 空块与尾部残字节
    let tail: [&[u8]; 4] = [&raw[..7], &[], &raw[7..raw.len() - 2], &raw[raw.len() - 2..]];
    assert_eq!(fold_bits(&tail), naive_fold(&tail));
}

#[test]
fn rejects_do_not_disturb_following_records() {
    let words_in = words(300, 0x1111_2222_3333_4444);
    let mut bad = Vec::new();
    for (i, word) in words_in.iter().enumerate() {
        bad.push(if i % 7 == 3 { 200u8 } else { (i as u8) % 4 });
        bad.extend_from_slice(&word.to_be_bytes());
    }
    let chunks: Vec<&[u8]> = bad.chunks(9).collect();
    let got = fold_bits(&chunks);
    let want = naive_fold(&chunks);
    assert_eq!(got.records + got.rejected, 300);
    assert_eq!(got.rejected, 43);
    assert_eq!(got, want);
}

#[test]
fn empty_and_degenerate_inputs() {
    let none: [&[u8]; 0] = [];
    assert_eq!(
        fold_bits(&none),
        RotStats {
            records: 0,
            rejected: 0,
            hist: [0; 32]
        }
    );
    let short: [&[u8]; 2] = [&[0u8, 1, 2], &[3]];
    assert_eq!(fold_bits(&short).records, 0);
    let zero_word: [&[u8]; 1] = [&[0u8, 0, 0, 0, 0]];
    let stats = fold_bits(&zero_word);
    assert_eq!(stats.records, 1);
    assert_eq!(stats.hist[0], 1);
    assert_eq!(min_rotation(0), (0, 0));
}
