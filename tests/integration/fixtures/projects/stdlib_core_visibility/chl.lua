package("stdlib_core_visibility")
stdlib("std")
core()

local app = target("app", "executable")
app:match("main.chl")
