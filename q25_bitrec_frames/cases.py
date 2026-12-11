# -*- coding: utf-8 -*-
# 位级记录流语料的种子生成器。
#
# 帧按位拼接、高位在前：
#   2 位 kind：0/1/2 表示载荷为 1/2/4 字节，3 表示转义帧；
#   载荷为大端整数；
#   kind < 3 时帧尾 4 位校验 = (载荷各字节之和 + kind) & 0xF；
#   kind == 3 时先 5 位给出载荷字节数 n（1..31），帧尾 4 位校验 = (载荷各字节之和 + n) & 0xF。
# 校验不通过的整帧丢弃后从下一帧继续；输入末尾不足一帧的位丢弃。
import random


class _Writer(object):
    __slots__ = ("buf", "acc", "n")

    def __init__(self):
        self.buf = bytearray()
        self.acc = 0
        self.n = 0

    def put(self, v, k):
        self.acc = (self.acc << k) | (v & ((1 << k) - 1))
        self.n += k
        while self.n >= 8:
            self.n -= 8
            self.buf.append((self.acc >> self.n) & 0xFF)
        self.acc &= (1 << self.n) - 1

    def put_bytes(self, raw):
        for x in raw:
            self.put(x, 8)

    def done(self):
        if self.n:
            self.buf.append((self.acc << (8 - self.n)) & 0xFF)
            self.acc = 0
            self.n = 0
        return bytes(self.buf)


def shape(value):
    # 返回 (kind, 载荷字节数)
    if value < 0x100:
        return 0, 1
    if value < 0x10000:
        return 1, 2
    if value < 0x100000000:
        return 2, 4
    return 3, (value.bit_length() + 7) // 8


def frame_bits(value):
    kind, nb = shape(value)
    if kind == 3:
        return 11 + (nb << 3)
    return 6 + (8 << kind)


def encode(values, corrupt=(), trunc=0):
    w = _Writer()
    for i, value in enumerate(values):
        kind, nb = shape(value)
        raw = value.to_bytes(nb, "big")
        payload = bytearray(raw)
        # 校验按未损坏的载荷计算，损坏后的帧必须被判为非法
        chk = (sum(raw) + (nb if kind == 3 else kind)) & 0xF
        if i in corrupt:
            payload[-1] ^= 1
        if kind == 3:
            w.put(3, 2)
            w.put(nb, 5)
        else:
            w.put(kind, 2)
        w.put_bytes(payload)
        w.put(chk, 4)
    data = w.done()
    if trunc:
        data = data[:len(data) - trunc]
    return data


def split(data, mode, seed=0, block=512):
    if mode == "whole":
        return [data]
    if mode == "byte":
        return [data[i:i + 1] for i in range(len(data))]
    if mode == "even":
        return [data[i:i + 7] for i in range(0, len(data), 7)]
    if mode == "block":
        return [data[i:i + block] for i in range(0, len(data), block)]
    rnd = random.Random(seed)
    out = []
    i = 0
    n = len(data)
    while i < n:
        k = rnd.randint(1, 97)
        out.append(data[i:i + k])
        i += k
    return out


def values_for(seed, n):
    rnd = random.Random(seed)
    out = []
    for _ in range(n):
        r = rnd.random()
        if r < 0.34:
            out.append(rnd.getrandbits(8))
        elif r < 0.64:
            out.append(rnd.getrandbits(16))
        elif r < 0.9:
            out.append(rnd.getrandbits(32))
        else:
            out.append(rnd.getrandbits(rnd.randint(33, 40)))
    return out


def corpus(seed, n, mode, corrupt=0, trunc=0, block=512):
    recs = values_for(seed, n)
    bad = set()
    if corrupt:
        rnd = random.Random(seed ^ 0x9E3779B9)
        bad = set(rnd.sample(range(n), min(corrupt, n)))
    data = encode(recs, bad, trunc)
    total = len(data) << 3
    used = 0
    kept = 0
    for v in recs:
        used += frame_bits(v)
        if used > total:
            break
        kept += 1
    truth = [v for i, v in enumerate(recs[:kept]) if i not in bad]
    return split(data, mode, seed ^ 0x5EED, block), truth
