package("bare_alloc_test")
stdlib("std")
core(nil, bare())

local ok_app = target("ok_app", "executable")
ok_app:match("ok.chl")

local bad_app = target("bad_app", "executable")
bad_app:match("bad.chl")
