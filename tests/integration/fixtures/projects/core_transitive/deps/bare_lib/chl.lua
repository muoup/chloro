package("bare_lib")
stdlib("std")
core("_", bare())

local lib = library()
lib:match("*.chl")
