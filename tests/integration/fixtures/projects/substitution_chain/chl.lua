package("app")
dep("original", "api")
dep("chooser")
dep("middle", nil, "selected")
dep("./selected", "direct")

target("app", "executable"):match("main.chl")
