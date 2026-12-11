# -*- coding: utf-8 -*-
# 基准增量重建入口（桩）。


class DeltaIndex(object):
    def __init__(self, keys, values):
        raise NotImplementedError("delta index is not implemented")

    def apply(self, ops):
        raise NotImplementedError

    def get(self, key):
        raise NotImplementedError

    def items(self):
        raise NotImplementedError

    def counters(self):
        raise NotImplementedError
