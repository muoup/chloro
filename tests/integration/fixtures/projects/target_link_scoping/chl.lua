package("target_scoping")

target("with_math", "executable")
    :match("math_app.c")
    :link("m")

target("without_math", "executable")
    :match("math_app.c")
