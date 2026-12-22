package("cycle")
dep(builtin("std"), "_", hosted())
dep(hosted(), "_", builtin("std"))

target("app", "executable"):match("main.chl")
