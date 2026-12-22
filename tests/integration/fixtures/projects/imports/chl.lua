package("app")
stdlib("std")
include("deps/clib", "clib")
dep("deps/mathlib", "math")
dep("deps/shared", "base")
dep("deps/clib", "_")

target("app", "executable"):match("main.chl")
