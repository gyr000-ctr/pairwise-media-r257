# -*- coding: utf-8 -*-
# 位级记录流解码入口。
#
# 帧按位拼接、高位在前：
#   2 位 kind：0/1/2 表示载荷为 1/2/4 字节，3 表示转义帧；
#   载荷为大端整数；
#   kind < 3 时帧尾 4 位校验 = (载荷各字节之和 + kind) & 0xF；
#   kind == 3 时先 5 位给出载荷字节数 n（0..31），
#       帧尾 4 位校验 = (载荷各字节之和 + n) & 0xF。
# 校验不通过的整帧丢弃后从下一帧继续；输入末尾不足一帧的位丢弃。
#
# 设计：
#   - 位缓冲只保存一个右对齐整数 acc 与有效位数 nbits，块边界落在任意位上
#     都不丢位；重放与首次喂入走同一段状态机，结果天然一致。
#   - 入块按 cap 字节限长合入，给大整数位宽设上界，使常驻与输入总长度无关。
#     注意大整数算术成本随位宽超线性增长，cap 越小缓冲越窄、单帧算术越省，
#     因此本架构里“常驻↔吞吐”的有效交换方向是收窄缓冲；不存在“多占常驻
#     就能换吞吐”的纯 Python 杠杆——预计算查表在解释器里与算术同价，实测
#     无净收益（见 README“指标与权衡”）。
#   - 每个实例只持有自身状态，线程间不共享任何可变对象。


def _byte_sum(p):
    s = 0
    while p:
        s += p & 0xFF
        p >>= 8
    return s


class RecordDecoder(object):
    __slots__ = ("_acc", "_nbits", "_records", "_rejected", "_cap")

    def __init__(self, cap=512):
        # cap：单次合入累加器的最大字节数，给大整数位宽设上界；取小则缓冲
        # 更窄、单帧算术更省，是本架构里常驻/吞吐的实际调节方向。
        self._acc = 0
        self._nbits = 0
        self._records = 0
        self._rejected = 0
        self._cap = cap

    def feed(self, chunk):
        if not chunk:
            return []
        acc = self._acc
        nbits = self._nbits
        out = []
        view = memoryview(chunk)
        cap = self._cap
        i = 0
        m = len(view)
        while i < m:
            j = i + cap
            block = view[i:j]
            acc = (acc << (len(block) << 3)) | int.from_bytes(block, "big")
            nbits += len(block) << 3
            i = j
            acc, nbits = self._drain(acc, nbits, out)
        self._acc = acc
        self._nbits = nbits
        return out

    def finish(self):
        # 末尾不足一帧的残位直接丢弃；可重复调用。
        self._acc = 0
        self._nbits = 0
        return []

    def stats(self):
        return {"records": self._records, "rejected": self._rejected}

    def _drain(self, acc, nbits, out):
        records = self._records
        rejected = self._rejected
        append = out.append
        while nbits >= 2:
            kind = (acc >> (nbits - 2)) & 3
            if kind == 3:
                # 转义帧：至少要能读到 2 位 kind + 5 位长度
                if nbits < 7:
                    break
                nb = (acc >> (nbits - 7)) & 0x1F
                need = 11 + (nb << 3)
                if nbits < need:
                    break
                base = nbits - need
                payload = (acc >> (base + 4)) & ((1 << (nb << 3)) - 1)
                chk = (acc >> base) & 0xF
                if chk == (_byte_sum(payload) + nb) & 0xF:
                    append(payload)
                    records += 1
                else:
                    rejected += 1
            else:
                w = 8 << kind
                need = 6 + w
                if nbits < need:
                    break
                base = nbits - need
                payload = (acc >> (base + 4)) & ((1 << w) - 1)
                chk = (acc >> base) & 0xF
                if chk == (_byte_sum(payload) + kind) & 0xF:
                    append(payload)
                    records += 1
                else:
                    rejected += 1
            acc &= (1 << base) - 1
            nbits = base
        self._records = records
        self._rejected = rejected
        return acc, nbits
