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
    let chunks = [buf.as_slice()];

    // 预热：让指令缓存、分支预测与 CPU 频率进入稳态；结果必须与正式轮一致。
    let warm = fold_bits(&chunks);

    // 多轮测量取最佳（单核峰值吞吐），抵消共享机器上的调度/频率抖动。
    let rounds = 7usize;
    let mut best_dt = f64::INFINITY;
    let mut stats = warm.clone();
    for _ in 0..rounds {
        let t0 = Instant::now();
        let cur = fold_bits(&chunks);
        let dt = t0.elapsed().as_secs_f64();
        assert_eq!(cur, warm);
        if dt < best_dt {
            best_dt = dt;
            stats = cur;
        }
    }
    let gbs = (size as f64) / 1e9 / best_dt;
    println!(
        "records={} rejected={} bytes={} wall={:.3}s throughput={:.2}GB/s",
        stats.records, stats.rejected, size, best_dt, gbs
    );
}
