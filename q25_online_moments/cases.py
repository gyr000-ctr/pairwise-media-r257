# -*- coding: utf-8 -*-
# 在线统计语料（按种子生成）。
#
# 每条记录 5 字节：1 字节 tag + 4 字节小端无符号值。
# tag 为 0 的记录计入统计，其余 tag 的整条记录丢弃且不影响其后的记录；
# 输入末尾不足一条记录的字节丢弃。
import random


def stream(seed, n, base=1000000000, spread=256, bad=0):
    rnd = random.Random(seed)
    vals = [base + rnd.randrange(spread) for _ in range(n)]
    tags = [0] * n
    if bad:
        rnd2 = random.Random(seed ^ 0xBEEF)
        for i in rnd2.sample(range(n), min(bad, n)):
            tags[i] = rnd2.randint(1, 255)
    raw = bytearray()
    for i, v in enumerate(vals):
        raw.append(tags[i])
        raw += v.to_bytes(4, "little")
    truth = [vals[i] for i in range(n) if tags[i] == 0]
    return bytes(raw), truth, n - len(truth)


def split(data, mode, seed=0, block=256):
    if mode == "whole":
        return [data]
    if mode == "byte":
        return [data[i:i + 1] for i in range(len(data))]
    if mode == "block":
        return [data[i:i + block] for i in range(0, len(data), block)]
    rnd = random.Random(seed)
    out = []
    i = 0
    n = len(data)
    while i < n:
        k = rnd.randint(1, 67)
        out.append(data[i:i + k])
        i += k
    return out
