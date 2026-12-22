package("conflict")
core("_", hosted())
dep("other", "_")

target("app", "executable"):match("main.chl")
