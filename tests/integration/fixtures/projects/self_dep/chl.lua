package("self_dep")
dep(".", "self")

target("app", "executable"):match("main.chl")
