package("own_lib")
stdlib()
include(".")

library()
    :match("helper.c")
    :link("m")

target("app", "executable")
    :match("main.chl")
