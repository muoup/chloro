package("custom_core_test")
core("sys", "my_core")

local app = target("app", "executable")
app:match("main.chl")
