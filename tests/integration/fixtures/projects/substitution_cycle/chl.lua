package("cycle")
dep(builtin("std"), nil, builtin("core"))
dep(builtin("core"), nil, builtin("std"))

target("app", "executable"):match("main.chl")
