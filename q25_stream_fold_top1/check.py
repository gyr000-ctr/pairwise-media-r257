# -*- coding: utf-8 -*-
# 行为验收：任意分块下折叠结果与只读参照逐项一致、非法记录被拒、峰值常驻与吞吐。
import marshal
import os
import sys
import time
import tracemalloc

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import cases
from core import Folder

MEM_LIMIT = 16 * 1024
SPEEDUP = 2.0


def golden():
    with open(os.path.join(HERE, "_golden.hex"), encoding="utf-8") as fh:
        blob = bytes.fromhex(fh.read().strip())
    ns = {}
    exec(marshal.loads(blob), ns)
    return ns["fold"]


def best_of(fn, rounds=2):
    best = None
    for _ in range(rounds):
        t0 = time.perf_counter()
        fn()
        dt = time.perf_counter() - t0
        if best is None or dt < best:
            best = dt
    return best


def run(chunks):
    f = Folder()
    for ch in chunks:
        f.feed(ch)
    return f.result()


def main():
    ref = golden()
    plan = [
        (401, 20000, "whole", 0.0),
        (402, 20000, "block", 0.0),
        (403, 20000, "rand", 0.01),
        (404, 15000, "rand", 0.05),
        (405, 20000, "even", 0.0),
    ]
    seen = 0
    for seed, n, mode, bad in plan:
        data, rejects = cases.stream(seed, n, bad=bad)
        chunks = cases.split(data, mode, seed)
        want = ref(chunks)
        got = run(chunks)
        assert got["rejected"] == want["rejected"] == rejects, "被拒绝条数与只读参照不一致"
        assert got["records"] == want["records"], "合法条数与只读参照不一致"
        assert got["best"] == want["best"], "胜出记录与只读参照不一致"
        assert got["totals"] == want["totals"], "总权重与只读参照不一致"
        seen += 1

    data, _ = cases.stream(406, 300000, bad=0.01)
    chunks = cases.split(data, "block", 0, 512)
    f = Folder()
    tracemalloc.start()
    base = tracemalloc.get_traced_memory()[0]
    tracemalloc.reset_peak()
    for ch in chunks:
        f.feed(ch)
    peak = tracemalloc.get_traced_memory()[1] - base
    tracemalloc.stop()
    assert peak <= MEM_LIMIT, "峰值常驻超限: %d" % peak

    def base_run():
        ref(chunks)

    def feed_all():
        f = Folder()
        for ch in chunks:
            f.feed(ch)

    t_ref = best_of(base_run, 2)
    t_got = best_of(feed_all, 2)
    speed = t_ref / t_got if t_got > 0 else 0.0
    assert speed >= SPEEDUP, "吞吐不足: %.2f 倍" % speed
    print("分块 %d 组折叠一致，峰值常驻 %d B，吞吐 %.2f 倍" % (seen, peak, speed))


main()
