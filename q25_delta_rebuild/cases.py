# -*- coding: utf-8 -*-
# 基准快照 + 增量补丁流语料（按种子生成）。
#
# 基准：按 key 升序的两个平行数组 keys / values，key 互不相同。
# 补丁：(seq, kind, key, value)，kind 0 = 写入、1 = 删除、2 = 新增。
# 生效条件：seq 严格大于已生效的最大 seq、kind 在 0..2、key 落在 [0, 2**32)；
# 删除要求 key 当前存在，新增要求 key 当前不存在。不满足的整条丢弃且不影响其后的补丁。
import random


def baseline(seed, n):
    rnd = random.Random(seed)
    keys = sorted(rnd.sample(range(1 << 32), n))
    values = [rnd.getrandbits(20) for _ in range(n)]
    return keys, values


def patches(seed, keys, m):
    rnd = random.Random(seed)
    nk = len(keys)
    out = []
    seq = 0
    for _ in range(m):
        seq += rnd.randint(1, 3)
        r = rnd.random()
        if r < 0.45:
            out.append((seq, 0, keys[rnd.randrange(nk)], rnd.getrandbits(24)))
        elif r < 0.60:
            out.append((seq, 0, rnd.getrandbits(32), rnd.getrandbits(24)))
        elif r < 0.74:
            out.append((seq, 1, keys[rnd.randrange(nk)], 0))
        elif r < 0.84:
            out.append((seq, 2, rnd.getrandbits(32), rnd.getrandbits(24)))
        elif r < 0.90:
            out.append((seq - rnd.randint(1, 5), 0, keys[rnd.randrange(nk)], 1))
        elif r < 0.94:
            out.append((seq, 7, keys[rnd.randrange(nk)], 1))
        elif r < 0.97:
            out.append((seq, 0, 1 << 32, 1))
        else:
            out.append((seq, 1, rnd.getrandbits(32), 0))
    return out


def batched(ops, size):
    return [ops[i:i + size] for i in range(0, len(ops), size)]


def sample_keys(keys, extra):
    out = list(keys[::3119])
    out.extend(extra)
    return out
