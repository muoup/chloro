package("custom_core_test")
stdlib("std")
core("my_core")

local app = target("app", "executable")
app:match("main.chl")
