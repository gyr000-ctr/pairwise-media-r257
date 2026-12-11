# -*- coding: utf-8 -*-
"""单遍在线矩统计。

记录格式：每条 5 字节，1 字节 tag + 4 字节小端无符号整数。
tag 为 0 的记录计入统计；tag 非 0 的整条记录丢弃，且不影响其后的记录。
输入末尾不足一条记录的字节丢弃。

实现要点
--------
不缓存任何样本，状态只有：

- ``n``               合法条数
- ``s1``/``s2``/``s3``  合法值的 1/2/3 次幂和的 **精确整数**
- ``rejected``        被丢弃条数
- ``pending``         跨块残片（至多 4 字节）

方差与三阶中心矩用幂和公式给出精确有理数，再交给 Python 的整数真除法
一次性舍入到 double：

    var = (n*s2 - s1^2) / n^2
    m3  = (n^2*s3 - 3*n*s1*s2 + 2*s1^3) / n^3

因此结果与送入的分块方式、送入顺序完全无关；在大偏移（十亿量级）
小波动的流上，也不会像浮点增量公式那样因相减抵消而失真。
整个累加器为常数大小，与样本条数无关。
"""

import threading


class VarAcc(object):
    __slots__ = ("_lock", "n", "_s1", "_s2", "_s3", "_rejected", "_pending")

    def __init__(self):
        self._lock = threading.Lock()
        self.n = 0
        self._s1 = 0
        self._s2 = 0
        self._s3 = 0
        self._rejected = 0
        self._pending = b""

    # ---- 内部：整条记录的消费 ----------------------------------------
    def _consume(self, tag, v):
        if tag:
            self._rejected += 1
        else:
            self.n += 1
            self._s1 += v
            self._s2 += v * v
            self._s3 += v * v * v

    def feed(self, chunk):
        """送入一块字节；块边界可落在任意位置，返回本次接受的合法条数。"""
        if not chunk:
            return 0
        with self._lock:
            buf = chunk
            size = len(buf)
            pos = 0
            accepted = 0
            rejected = 0

            pend = self._pending
            if pend:
                # 先把上一块留下的残片补齐（残片至多 4 字节）。
                need = 5 - len(pend)
                take = need if need < size else size
                pend += bytes(buf[pos:pos + take])
                pos += take
                if len(pend) < 5:
                    self._pending = pend
                    return 0
                if pend[0]:
                    rejected += 1
                else:
                    accepted += 1
                    v = pend[1] | (pend[2] << 8) | (pend[3] << 16) | (pend[4] << 24)
                    self._s1 += v
                    self._s2 += v * v
                    self._s3 += v * v * v
                pend = b""

            # 直接在大块上逐条扫描，不复制、不切片成整块副本。
            end = pos + ((size - pos) // 5) * 5
            s1 = self._s1
            s2 = self._s2
            s3 = self._s3
            k = pos
            while k < end:
                tag = buf[k]
                v = buf[k + 1] | (buf[k + 2] << 8) | (buf[k + 3] << 16) | (buf[k + 4] << 24)
                k += 5
                if tag:
                    rejected += 1
                else:
                    accepted += 1
                    s1 += v
                    s2 += v * v
                    s3 += v * v * v
            self._s1 = s1
            self._s2 = s2
            self._s3 = s3
            self.n += accepted
            self._rejected += rejected
            self._pending = bytes(buf[end:]) if end < size else b""
            return accepted

    # ---- 结果 ---------------------------------------------------------
    def result(self):
        """返回 ``n``/``mean``/``var``/``m3``/``rejected``。

        方差与三阶中心矩是总体矩（除以 n），与只读参照一致。
        """
        with self._lock:
            n = self.n
            rej = self._rejected
            if n == 0:
                return {"n": 0, "mean": 0.0, "var": 0.0, "m3": 0.0, "rejected": rej}

            s1 = self._s1
            s2 = self._s2
            s3 = self._s3

            # 精确整数分子；最后一次真除法把有理数正确舍入到 double。
            mean = s1 / n
            var = (n * s2 - s1 * s1) / (n * n)
            mn3 = n * n * s3 - 3 * n * s1 * s2 + 2 * s1 * s1 * s1
            m3 = mn3 / (n * n * n)
            return {"n": n, "mean": mean, "var": var, "m3": m3, "rejected": rej}

    # ---- 便于并发分片后合并（可选扩展，不影响单路累加） ----------------
    def merge(self, other):
        """把另一个累加器的状态并入本累加器。

        要求两个累加器都恰好停在记录边界（通常用于每线程独立分片）。
        幂和是精确整数，因此合并顺序不影响结果。
        """
        if not isinstance(other, VarAcc):
            raise TypeError("merge expects a VarAcc")
        if other is self:
            return self
        # 先在对方锁内取一致快照，再在本锁内并入，避免交叉合并时嵌套持锁。
        with other._lock:
            n, s1, s2, s3 = other.n, other._s1, other._s2, other._s3
            rej, pend = other._rejected, other._pending
        if pend:
            raise ValueError("cannot merge an accumulator with a partial record")
        with self._lock:
            if self._pending:
                raise ValueError("cannot merge an accumulator with a partial record")
            self.n += n
            self._s1 += s1
            self._s2 += s2
            self._s3 += s3
            self._rejected += rej
        return self
