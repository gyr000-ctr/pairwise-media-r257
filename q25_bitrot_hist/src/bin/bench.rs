use std::time::Instant;

use q25_bitrot_hist::fold_bits;

fn main() {
    let records = 8_000_000usize;
    let mut buf: Vec<u8> = Vec::with_capacity(records * 5);
    let mut state: u64 = 0x1234_5678_9abc_def0;
    for _ in 0..records {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let word = (state >> 32) as u32;
        buf.push(((state >> 62) & 3) as u8);
        buf.extend_from_slice(&word.to_be_bytes());
    }
    let size = buf.len();
    let t0 = Instant::now();
    let stats = fold_bits(&[&buf]);
    let dt = t0.elapsed().as_secs_f64();
    let gbs = (size as f64) / 1e9 / dt;
    println!(
        "records={} rejected={} bytes={} wall={:.3}s throughput={:.2}GB/s",
        stats.records, stats.rejected, size, dt, gbs
    );
}
