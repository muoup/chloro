package("lto_test")
stdlib("std")

local lib = library()
lib:match("math.chl")

local release = profile("release")
release:optimize("O2"):lto("full")

local inherited = profile("inherited", release)

local disabled = profile("disabled", inherited)
disabled:lto("off")

local osize = profile("osize")
osize:optimize("Osize"):lto("full")

local o0_lto = profile("o0_lto")
o0_lto:optimize("O0"):lto("full")

local api = target("api", "ffi-lib")
api:headers("math.chl")

local app = target("app", "executable")
app:match("main.chl")

local c_app = target("c_app", "executable")
c_app:match("c_consumer.c")
c_app:ffi_lib_c_include(".", "api")
