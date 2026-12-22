package("app")
dep("original", "api")
dep("chooser", "_")
dep("middle", "_", "selected")
dep("./selected", "direct")

target("app", "executable"):match("main.chl")
