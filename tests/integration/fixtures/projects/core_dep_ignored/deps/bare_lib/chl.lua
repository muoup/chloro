package("bare_lib")
stdlib("std")
core(bare())

local lib = library()
lib:match("*.chl")
