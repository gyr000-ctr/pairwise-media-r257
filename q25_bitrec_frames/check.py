# -*- coding: utf-8 -*-
# 行为验收：任意切分下记录逐条一致、非法帧被拒且不影响后续、峰值常驻与吞吐。
import marshal
import os
import sys
import time
import tracemalloc

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import cases
from core import RecordDecoder

MEM_LIMIT = 64 * 1024
SPEEDUP = 3.0


def golden():
    with open(os.path.join(HERE, "_golden.hex"), encoding="utf-8") as fh:
        blob = bytes.fromhex(fh.read().strip())
    ns = {}
    exec(marshal.loads(blob), ns)
    return ns["decode"]


def best_of(fn, rounds=2):
    best = None
    for _ in range(rounds):
        t0 = time.perf_counter()
        fn()
        dt = time.perf_counter() - t0
        if best is None or dt < best:
            best = dt
    return best


def play(chunks):
    dec = RecordDecoder()
    out = []
    for ch in chunks:
        out.extend(dec.feed(ch))
    out.extend(dec.finish())
    return out, dec.stats()


def main():
    ref = golden()
    plan = [
        (101, 4000, "whole", 0, 0),
        (102, 2500, "byte", 0, 0),
        (103, 5000, "even", 0, 0),
        (104, 6000, "rand", 0, 0),
        (105, 5000, "rand", 7, 0),
        (106, 4000, "even", 3, 2),
    ]
    seen = 0
    for seed, n, mode, corrupt, trunc in plan:
        chunks, truth = cases.corpus(seed, n, mode, corrupt, trunc)
        want, _ = ref(chunks)
        got, st = play(chunks)
        assert got == want, "切分 %s 下记录与只读参照不一致" % mode
        if not corrupt and not trunc:
            assert got == truth, "切分 %s 下解出的记录与被编码的记录不一致" % mode
        if corrupt:
            assert st["rejected"] >= 1, "非法帧未被拒绝"
        assert st["records"] == len(got), "记录计数与实际产出不一致"
        seen += 1

    chunks, _ = cases.corpus(201, 120000, "block", block=512)
    dec = RecordDecoder()
    for ch in chunks:
        dec.feed(ch)
    tracemalloc.start()
    base = tracemalloc.get_traced_memory()[0]
    tracemalloc.reset_peak()
    for ch in chunks:
        dec.feed(ch)
    peak = tracemalloc.get_traced_memory()[1] - base
    tracemalloc.stop()
    assert peak <= MEM_LIMIT, "峰值常驻超限: %d" % peak

    chunks, _ = cases.corpus(202, 30000, "even")

    def feed_all():
        dec = RecordDecoder()
        for ch in chunks:
            dec.feed(ch)
        dec.finish()

    def base_run():
        ref(chunks)

    t_ref = best_of(base_run, 2)
    t_got = best_of(feed_all, 2)
    speed = t_ref / t_got if t_got > 0 else 0.0
    assert speed >= SPEEDUP, "吞吐不足: %.2f 倍" % speed
    print("切分 %d 组逐条一致，峰值常驻 %d B，吞吐 %.2f 倍" % (seen, peak, speed))


main()
