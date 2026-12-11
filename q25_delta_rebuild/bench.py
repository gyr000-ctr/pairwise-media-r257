# -*- coding: utf-8 -*-
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import cases
from core import DeltaIndex


def main():
    keys, values = cases.baseline(11, 60000)
    ops = cases.patches(12, keys, 60000)
    chunks = cases.batched(ops, 500)
    idx = DeltaIndex(keys, values)
    t0 = time.perf_counter()
    applied = 0
    for ch in chunks:
        applied += idx.apply(ch)
    dt = time.perf_counter() - t0
    rate = applied / dt if dt else 0.0
    print("applied=%d rejected=%d wall=%.3fs rate=%.0f/s" % (applied, idx.counters()["rejected"], dt, rate))


main()
