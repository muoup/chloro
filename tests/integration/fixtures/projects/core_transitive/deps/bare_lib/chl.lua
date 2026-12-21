package("bare_lib")
stdlib("std")
core(nil, bare())

local lib = library()
lib:match("*.chl")
