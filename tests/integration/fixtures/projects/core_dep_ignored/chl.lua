package("core_dep_override_test")
stdlib("std", "core")
dep("deps/bare_lib", "bare_lib")

local app = target("app", "executable")
app:match("main.chl")
