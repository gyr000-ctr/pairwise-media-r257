# -*- coding: utf-8 -*-
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import cases
from core import Folder


def main():
    data, _ = cases.stream(11, 300000, bad=0.01)
    chunks = cases.split(data, "block", 0, 512)
    f = Folder()
    t0 = time.perf_counter()
    for ch in chunks:
        f.feed(ch)
    got = f.result()
    dt = time.perf_counter() - t0
    rate = got["records"] / dt if dt else 0.0
    print("records=%d rejected=%d tags=%d wall=%.3fs rate=%.0f/s"
          % (got["records"], got["rejected"], len(got["best"]), dt, rate))


main()
