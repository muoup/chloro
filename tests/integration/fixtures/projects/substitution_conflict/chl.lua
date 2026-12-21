package("conflict")
core(nil, hosted())
dep("other")

target("app", "executable"):match("main.chl")
