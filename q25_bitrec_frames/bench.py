# -*- coding: utf-8 -*-
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import cases
from core import RecordDecoder


def main():
    chunks, _ = cases.corpus(11, 200000, "even")
    dec = RecordDecoder()
    t0 = time.perf_counter()
    n = 0
    for ch in chunks:
        n += len(dec.feed(ch))
    n += len(dec.finish())
    dt = time.perf_counter() - t0
    rate = n / dt if dt else 0.0
    print("records=%d chunks=%d wall=%.3fs rate=%.0f/s" % (n, len(chunks), dt, rate))


main()
