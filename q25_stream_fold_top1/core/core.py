# -*- coding: utf-8 -*-
# 记录流折叠：每条记录只过一遍，按标签折叠出权重最高的单条记录。
#
# 记录为 12 字节小端三元组 (tag, key, weight)，均为 32 位无符号整数。
# 合法记录要求 tag <= 15、weight != 0、key <= 2**31 - 1，否则整条拒绝。
# 流尾不足 12 字节的残块丢弃。任意切块、乱序重放结果一致。

_REC = 12          # 单条记录字节数
_WORDS = 3         # 单条记录 32 位字数
_MAX_TAG = 15
_MAX_KEY = (1 << 31) - 1


class Folder(object):
    """流式折叠器：feed 任意字节块，result 给出折叠结果。

    每条输入字节只被扫描一遍；状态仅为不足一条记录的残块（<= 11 字节）
    加上 16 个标签的定长汇总槽位，常驻内存与输入规模无关。
    """

    __slots__ = ("_pending", "_records", "_rejected",
                 "_totals", "_best_key", "_best_w")

    def __init__(self):
        self._pending = b""        # 不足一条记录的残块
        self._records = 0          # 合法条数
        self._rejected = 0         # 被拒条数
        self._totals = [0] * 16    # 各标签权重合计
        self._best_key = [0] * 16  # 各标签当前胜出记录的键
        self._best_w = [-1] * 16   # 各标签当前胜出权重，-1 表示尚无合法记录

    def feed(self, chunk):
        if not chunk:
            return
        pending = self._pending
        if pending:
            buf = pending + (chunk if isinstance(chunk, (bytes, bytearray))
                             else bytes(chunk))
        elif isinstance(chunk, bytes):
            buf = chunk
        else:
            buf = bytes(chunk)
        end = len(buf) - (len(buf) % _REC)
        # 流尾残块留待下次拼接；流结束时自然丢弃
        self._pending = buf[end:] if end < len(buf) else b""
        if end == 0:
            return
        words = memoryview(buf)[:end].cast("I")
        totals = self._totals
        best_key = self._best_key
        best_w = self._best_w
        records = self._records
        rejected = self._rejected
        for i in range(0, len(words), _WORDS):
            tag = words[i]
            key = words[i + 1]
            weight = words[i + 2]
            if tag > _MAX_TAG or weight == 0 or key > _MAX_KEY:
                rejected += 1
                continue
            records += 1
            totals[tag] += weight
            cur = best_w[tag]
            if weight > cur or (weight == cur and key < best_key[tag]):
                best_w[tag] = weight
                best_key[tag] = key
        self._records = records
        self._rejected = rejected

    def result(self):
        best = {}
        totals = {}
        best_key = self._best_key
        best_w = self._best_w
        for tag in range(16):
            w = best_w[tag]
            if w >= 0:
                best[tag] = (best_key[tag], w)
                totals[tag] = self._totals[tag]
        return {
            "records": self._records,
            "rejected": self._rejected,
            "best": best,
            "totals": totals,
        }
