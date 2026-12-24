package("lua")

link("m")

debug_profile()
    :backend("llvm")

target("lua", "executable")
    :match("upstream/*.c")
    :exclude("upstream/onelua.c")
