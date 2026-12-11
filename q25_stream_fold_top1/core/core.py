# -*- coding: utf-8 -*-
# 记录流折叠入口（桩）。


class Folder(object):
    def __init__(self):
        raise NotImplementedError("record stream folder is not implemented")

    def feed(self, chunk):
        raise NotImplementedError

    def result(self):
        raise NotImplementedError
