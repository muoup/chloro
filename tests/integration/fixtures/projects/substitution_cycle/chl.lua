package("cycle")
dep(builtin("std"), nil, hosted())
dep(hosted(), nil, builtin("std"))

target("app", "executable"):match("main.chl")
