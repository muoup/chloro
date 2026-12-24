package("raylib_test")
stdlib("std")

include("../artifacts/raylib/include")

dep("../raylib.lua", "_")

target("raylib-test", "executable")
    :match("main.chl")
