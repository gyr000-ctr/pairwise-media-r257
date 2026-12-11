# -*- coding: utf-8 -*-
# 行为验收：任意切分下统计量与只读参照相对偏差、非法记录被拒、峰值常驻。
import marshal
import os
import sys
import tracemalloc

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import cases
from core import VarAcc

MEM_LIMIT = 4 * 1024
TOL = 1e-12


def golden():
    with open(os.path.join(HERE, "_golden.hex"), encoding="utf-8") as fh:
        blob = bytes.fromhex(fh.read().strip())
    ns = {}
    exec(marshal.loads(blob), ns)
    return ns["stats"]


def run(chunks):
    acc = VarAcc()
    for ch in chunks:
        acc.feed(ch)
    return acc.result()


def main():
    ref = golden()
    plan = [
        (301, 6000, "whole", 0),
        (302, 6000, "byte", 0),
        (303, 5000, "rand", 5),
        (304, 5000, "block", 3),
        (305, 4000, "rand", 0),
    ]
    seen = 0
    for seed, n, mode, bad in plan:
        data, truth, rejects = cases.stream(seed, n, bad=bad)
        chunks = cases.split(data, mode, seed)
        want = ref(chunks)
        got = run(chunks)
        assert got["n"] == want["n"] == len(truth), "条数与只读参照不一致"
        assert got["rejected"] == want["rejected"] == rejects, "被拒绝条数与只读参照不一致"
        for key in ("mean", "var", "m3"):
            g = got[key]
            w = want[key]
            assert abs(g - w) <= TOL * max(1.0, abs(w)), "%s 与只读参照偏差过大" % key
        seen += 1

    data, _, _ = cases.stream(306, 400000)
    chunks = cases.split(data, "block", 0, 256)
    acc = VarAcc()
    for ch in chunks:
        acc.feed(ch)
    acc.result()
    tracemalloc.start()
    base = tracemalloc.get_traced_memory()[0]
    tracemalloc.reset_peak()
    for ch in chunks:
        acc.feed(ch)
    peak = tracemalloc.get_traced_memory()[1] - base
    tracemalloc.stop()
    assert peak <= MEM_LIMIT, "峰值常驻超限: %d" % peak
    print("切分 %d 组统计量一致，峰值常驻 %d B" % (seen, peak))


main()
