# -*- coding: utf-8 -*-
# 在线统计入口（桩）。


class VarAcc(object):
    def __init__(self):
        raise NotImplementedError("online moments are not implemented")

    def feed(self, chunk):
        raise NotImplementedError

    def result(self):
        raise NotImplementedError
