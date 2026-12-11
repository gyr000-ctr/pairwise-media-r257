# -*- coding: utf-8 -*-
# 位级记录流解码入口（桩）。


class RecordDecoder(object):
    def __init__(self):
        raise NotImplementedError("bit record decoder is not implemented")

    def feed(self, chunk):
        raise NotImplementedError

    def finish(self):
        raise NotImplementedError

    def stats(self):
        raise NotImplementedError
