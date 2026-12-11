# -*- coding: utf-8 -*-
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import cases
from core import VarAcc


def main():
    data, _, _ = cases.stream(11, 400000)
    chunks = cases.split(data, "block", 0, 512)
    acc = VarAcc()
    t0 = time.perf_counter()
    for ch in chunks:
        acc.feed(ch)
    got = acc.result()
    dt = time.perf_counter() - t0
    rate = got["n"] / dt if dt else 0.0
    print("n=%d mean=%.6f var=%.6f m3=%.6f wall=%.3fs rate=%.0f/s"
          % (got["n"], got["mean"], got["var"], got["m3"], dt, rate))


main()
