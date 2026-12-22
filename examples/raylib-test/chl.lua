package("raylib_test")
stdlib("std")
include("../artifacts/raylib/include")
dep("../raylib.lua", "_")

local main = target("raylib-test", "executable")
main:match("main.chl")
