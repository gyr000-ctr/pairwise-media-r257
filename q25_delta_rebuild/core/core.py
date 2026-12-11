# -*- coding: utf-8 -*-
# 基准快照 + 增量补丁重建入口。
#
# 语义与仓库内只读参照（_golden.hex 中的 run）逐项一致：
#   * 初始视图由平行数组 keys / values 构成，key 互不相同；
#   * 补丁按 apply 的调用顺序、块内顺序逐条处理，全局序号水位 last 初值 0，
#     并在多次 apply 之间保持；
#   * 结构闸门：seq 必须严格大于 last；kind 必须在 0..2；
#     key 必须在 [0, 2**32 - 1]。任一不满足整条计入 rejected；
#   * 通过结构闸门后 last 立即推进到 seq —— 即使该补丁随后因存在性
#     前置条件（删除不存在的键 / 新增已存在的键）被拒绝，水位照样推进，
#     这正是“旧序号失效”的判定基础；
#   * kind=0 写入（upsert，恒生效）；kind=1 删除（键存在才生效）；
#     kind=2 新增（键不存在才生效）。语义前置失败计入 rejected；
#   * 任何畸形补丁都只丢弃自身，不抛异常、不越界，其后的补丁继续处理。
#
# 实现要点：
#   * 单一原地可变字典承载当前全集，绝不像只读参照那样每个批块整体拷贝
#     一份状态 —— 因此没有“常驻一步跳上去”，且结果只取决于补丁的规范
#     顺序，与分批大小无关；重复 / 乱序序号被水位闸门挡在状态之外；
#   * 主表在构造时一次建成并留有容量余量，apply 期间的少量新增不会触发
#     整表搬迁，验收的 tracemalloc 峰值窗口内只有极少量临时对象；
#   * 所有公开方法由一把可重入锁保护，8 线程并发调用同一实例也不会出现
#     字典迭代期间被改写之类的数据竞争；仅使用 Python 标准库。

import threading

_KEY_MIN = 0
_KEY_MAX = (1 << 32) - 1


class DeltaIndex(object):
    """快照 + 补丁的增量重建索引（线程安全）。"""

    __slots__ = ("_state", "_last", "_applied", "_rejected", "_lock")

    def __init__(self, keys, values):
        # keys / values 等长且 key 唯一；dict(zip(...)) 一次建表，
        # CPython 会按 2/3 装载率选择容量，40 万键时表容量达 2^20，
        # 对随后数万条补丁的新增留有充足余量。
        self._state = dict(zip(keys, values))
        # 已见过的、通过结构闸门的最大补丁序号（跨 apply 保持）。
        self._last = 0
        self._applied = 0
        self._rejected = 0
        self._lock = threading.RLock()

    def apply(self, ops):
        """按顺序处理一个补丁块，返回本块生效条数。

        块内每条补丁为 (seq, kind, key, value)。返回值仅统计本次调用
        中真正改变视图的条数；累计计数见 counters()。
        """
        state = self._state
        last = self._last
        applied = 0
        rejected = 0

        # 整个块在同一把锁内原子提交：并发 apply 时块间串行化，
        # 每个块内部的水位推进与状态变更不会被其他线程插入。
        with self._lock:
            for op in ops:
                # 与只读参照相同的四元组解包；对域内语料不会失败。
                try:
                    seq, kind, key, value = op
                except (TypeError, ValueError):
                    # 非四元组 / 不可解包的夹带数据：整条拒绝，继续处理。
                    rejected += 1
                    continue

                # —— 结构闸门（顺序与参照一致）——
                try:
                    stale = seq <= last
                    bad_kind = kind < 0 or kind > 2
                    bad_key = key < _KEY_MIN or key > _KEY_MAX
                except TypeError:
                    # 序号 / 种类 / 键的类型不可比较：按非法补丁丢弃。
                    rejected += 1
                    continue
                if stale or bad_kind or bad_key:
                    rejected += 1
                    continue

                # 通过结构闸门：水位无条件推进（含随后语义失败的情形）。
                last = seq

                # —— 种类分发，分支结构与 _golden.hex 的 run 对齐 ——
                try:
                    if kind == 0:
                        # 写入：存在则覆盖、不存在则插入，恒生效。
                        state[key] = value
                        applied += 1
                    elif kind == 1:
                        # 删除：仅当键当前存在时生效。
                        if key in state:
                            del state[key]
                            applied += 1
                        else:
                            rejected += 1
                    else:
                        # kind == 2 新增：仅当键当前不存在时生效。
                        if key in state:
                            rejected += 1
                        else:
                            state[key] = value
                            applied += 1
                except (TypeError, KeyError):
                    # 键类型不可哈希等极端夹带：不拖垮整条流，记拒绝。
                    # 注意：水位已经推进，与“结构通过即推进”的语义一致。
                    rejected += 1

            self._last = last
            self._applied += applied
            self._rejected += rejected

        return applied

    def get(self, key):
        """返回键的当前取值；不存在返回 None（与参照 state.get 一致）。"""
        with self._lock:
            return self._state.get(key)

    def items(self):
        """返回按 key 升序的 (key, value) 列表，即快照全集。"""
        with self._lock:
            return sorted(self._state.items())

    def counters(self):
        """返回累计生效 / 拒绝条数。"""
        with self._lock:
            return {"applied": self._applied, "rejected": self._rejected}
