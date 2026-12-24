package("zlib")

include("upstream")

debug_profile()
    :backend("llvm")

target("roundtrip", "executable")
    :match("upstream/*.c", "roundtrip.c")
    :exclude("upstream/gz*.c")
