package("app")
stdlib("std")
dep("deps/mathlib", "_")

target("app", "executable"):match("main.chl")
