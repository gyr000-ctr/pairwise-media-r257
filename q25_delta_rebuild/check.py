# -*- coding: utf-8 -*-
# 行为验收：补丁生效结果与只读参照逐项一致、非法补丁被拒且不影响后续、峰值常驻与吞吐。
import marshal
import os
import sys
import time
import tracemalloc

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import cases
from core import DeltaIndex

MEM_LIMIT = 4 * 1024 * 1024
SPEEDUP = 5.0


def golden():
    with open(os.path.join(HERE, "_golden.hex"), encoding="utf-8") as fh:
        blob = bytes.fromhex(fh.read().strip())
    ns = {}
    exec(marshal.loads(blob), ns)
    return ns["run"]


def best_of(fn, rounds=2):
    best = None
    for _ in range(rounds):
        t0 = time.perf_counter()
        fn()
        dt = time.perf_counter() - t0
        if best is None or dt < best:
            best = dt
    return best


def query_keys(keys, ops):
    extra = [k for _, _, k, _ in ops[:600:4]]
    return cases.sample_keys(keys, extra)


def main():
    ref = golden()
    plan = [
        (11, 60000, 40000, 500),
        (21, 40000, 30000, 7000),
        (31, 30000, 30000, 137),
    ]
    seen = 0
    for kseed, nk, nops, size in plan:
        keys, values = cases.baseline(kseed, nk)
        ops = cases.patches(kseed + 1, keys, nops)
        chunks = cases.batched(ops, size)
        want = ref(keys, values, chunks, query_keys(keys, ops))
        idx = DeltaIndex(keys, values)
        applied = 0
        for ch in chunks:
            applied += idx.apply(ch)
        assert applied == want[0], "生效条数与只读参照不一致"
        st = idx.counters()
        assert st["applied"] == want[0] and st["rejected"] == want[1], "补丁计数与只读参照不一致"
        assert idx.items() == want[2], "快照全集与只读参照不一致"
        assert [idx.get(k) for k in query_keys(keys, ops)] == want[3], "取值与只读参照不一致"
        seen += 1

    keys, values = cases.baseline(41, 400000)
    ops = cases.patches(42, keys, 30000)
    chunks = cases.batched(ops, 1500)
    idx = DeltaIndex(keys, values)
    tracemalloc.start()
    base = tracemalloc.get_traced_memory()[0]
    tracemalloc.reset_peak()
    for ch in chunks:
        idx.apply(ch)
    peak = tracemalloc.get_traced_memory()[1] - base
    tracemalloc.stop()
    assert peak <= MEM_LIMIT, "峰值常驻超限: %d" % peak

    def base_run():
        ref(keys, values, chunks, [])

    def cand_run():
        fresh = DeltaIndex(keys, values)
        for ch in chunks:
            fresh.apply(ch)

    t_ref = best_of(base_run, 1)
    t_got = best_of(cand_run, 2)
    speed = t_ref / t_got if t_got > 0 else 0.0
    assert speed >= SPEEDUP, "吞吐不足: %.2f 倍" % speed
    print("补丁流 %d 组逐项一致，峰值常驻 %d B，吞吐 %.2f 倍" % (seen, peak, speed))


main()
