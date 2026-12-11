# -*- coding: utf-8 -*-
# 记录流语料（按种子生成）。
#
# 每条记录 12 字节，小端三元组：tag（32 位）、key（32 位）、weight（32 位）。
# tag 大于等于 16、weight 为 0、key 大于等于 2**31 的记录整条丢弃且不影响其后的记录；
# 末尾不足一条记录的字节丢弃。
import random


def stream(seed, n, tags=16, hot=2048, bad=0.0):
    rnd = random.Random(seed)
    raw = bytearray()
    hot_keys = [rnd.getrandbits(31) for _ in range(hot)]
    rejects = 0
    for _ in range(n):
        if bad and rnd.random() < bad:
            kind = rnd.randrange(3)
            if kind == 0:
                tag = rnd.randrange(16, 40)
                key = rnd.getrandbits(31)
                weight = rnd.randint(1, 99)
            elif kind == 1:
                tag = rnd.randrange(tags)
                key = rnd.getrandbits(31)
                weight = 0
            else:
                tag = rnd.randrange(tags)
                key = (1 << 31) + rnd.getrandbits(20)
                weight = rnd.randint(1, 99)
            rejects += 1
        else:
            tag = rnd.randrange(tags)
            if rnd.random() < 0.7:
                key = hot_keys[rnd.randrange(hot)]
            else:
                key = rnd.getrandbits(31)
            weight = rnd.randint(1, 64)
        raw += tag.to_bytes(4, "little")
        raw += key.to_bytes(4, "little")
        raw += weight.to_bytes(4, "little")
    return bytes(raw), rejects


def split(data, mode, seed=0, block=512):
    if mode == "whole":
        return [data]
    if mode == "block":
        return [data[i:i + block] for i in range(0, len(data), block)]
    if mode == "even":
        return [data[i:i + 7] for i in range(0, len(data), 7)]
    rnd = random.Random(seed)
    out = []
    i = 0
    n = len(data)
    while i < n:
        k = rnd.randint(1, 89)
        out.append(data[i:i + k])
        i += k
    return out
