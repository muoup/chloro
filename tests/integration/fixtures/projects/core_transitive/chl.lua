package("core_transitive_test")
stdlib("std")
core("sys")
dep("deps/bare_lib", "bare_lib")

local app = target("app", "executable")
app:match("main.chl")
