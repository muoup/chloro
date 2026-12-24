---
title: Build system
description: Project layout, chl.lua API, profiles, targets, dependency substitutions, and freestanding flags.
---

# Build system

Chloro supports single-file compilation and project builds configured by `chl.lua`.

## Commands

```bash
chloro <file.chl|file.c>... [options]
chloro init <project-name>
chloro build [targets...] [-p|--profile <name>] [options]
chloro run [target] [-p|--profile <name>] [options] [-- args...]
chloro doc [path] [-o <file>]
```

- **Single-file mode** compiles `.chl` or `.c` inputs directly (`-c`, `-o`, `-I`, `-D`). Imports in single-file mode are limited to compiler-owned libraries.
- **Project mode** walks upward from the working directory to find `chl.lua`. Artifacts are written under `.internal/<profile>/`: executables as `<target>`, and FFI libraries as `<target>.o` with headers under `include/<target>/`.
- **`chloro doc`** extracts public API and doc comments from `.chl` files as JSON.

## Package configuration (`chl.lua`)

Every package script must call `package("name"[, "prefix"])` once. Package names must be unique among the selected packages.

```lua title="chl.lua"
package("my_project")
source_root("src")
stdlib()

dep("deps/mathlib", "math")
include("deps/c_inc", "clib")
define("ENABLE_TRACE", 1)
```

- `package(name[, prefix])` — declares the unique package identifier and optional local self-import prefix (defaults to `name`; `"_"` is rejected for both). Inside a package with `package("foo", "bar")`, its own modules are imported as `bar::...` (not `foo::...`).
- `source_root(path)` — sets the module root relative to `chl.lua` (defaults to the directory containing `chl.lua`).
- `dep(path[, prefix[, replacement]])` declares a library dependency. Omit `prefix` or pass `nil` to mount under the declared dependency's prefix (its `package` alias or `name`). Pass `"_"` to depend on the library without mounting an import prefix. Pass any other identifier to mount under `prefix::`. Self-dependencies (including `dep(".", ...)`) are errors; use `package(name, prefix)` to configure a package's own prefix.
- `builtin(name)` returns the path of a library bundled with the compiler.
- `stdlib([prefix])` is shorthand for `dep(builtin("std"), prefix)`. Calling `stdlib()` mounts the standard library as `std::`.
- `core([prefix[, replacement]])` is shorthand for `dep(hosted(), prefix, replacement)`. Both arguments are optional; calling `core()` mounts the core as `core::`, and `core("_", bare())` selects `bare` without mounting it.
- `include(source[, alias])` — exposes a C header directory or glob pattern (`*`, `?`, `[`) to `#include`. With `alias`, headers are included as `<alias/...>`.
- `define(name[, value])` — defines a package-wide preprocessor macro (`nil` or `true` defines `1`; `false` omits it; strings and numbers are formatted directly).

## Profiles

Every package starts with a built-in `debug` profile. Modify it with `debug_profile()`, or declare additional profiles with `profile(name[, base])`, optionally inheriting settings from another profile in the same package.

```lua
local debug = debug_profile()
debug:backend("cranelift")

local release = profile("release")
    :backend("llvm")
    :optimize("O2")
    :define("NDEBUG", 1)

local fast = profile("fast", release)
    :no_assert(true)
    :no_analysis(true)
```

Profile methods return the handle and can be chained:

- `:backend("cranelift" | "llvm")` — selects the code generator.
- `:optimize("O0" | "O1" | "O2" | "O3" | "Osize" | "Ofast")` — sets the optimization level.
- `:no_assert([bool])` — disables runtime assertions (default `true` when argument is omitted).
- `:no_analysis([bool])` — disables compile-time MIR analysis.
- `:strict(name[, enabled])` enables a strict rule. Pass `false` to disable an inherited rule.
- `:define(name[, value])` — adds a profile-specific preprocessor macro.

CLI flags (`--backend-*`, `-O*`, `--unsafe`, `--unsafe-no-assert`, `--unsafe-no-analysis`, `-W*`) override profile settings for that invocation.

Cranelift uses `none` for `-O0`, `speed_and_size` for `-Osize`, and `speed` for all other optimization levels. Its `-Ofast` setting keeps ordinary floating-point semantics.

### Strict flags

Strict rules default to off for both C and Chloro. Violations are errors. The command line accepts `-W<name>` and `-Wno-<name>`.

```lua
local checked = profile("checked")
checked:strict("explicit-return")
local relaxed = profile("relaxed", checked)
relaxed:strict("explicit-return", false)
```

`-Wexplicit-return` rejects reachable fallthrough in a non-void runtime function. Integer `main` still returns zero on fallthrough. Disabling the check with `-Wno-explicit-return` leaves fallthrough unreachable and supplies no return value. Comptime evaluation still requires a result.

## Targets

Create targets with `target(name, kind)` where `kind` is `"executable"` or `"ffi-lib"`.

```lua
local app = target("app", "executable")
    :match("main.chl", "c_src/*.c")
    :exclude("c_src/legacy.c")

local api = target("api", "ffi-lib")
    :headers("api.chl")
```

Target methods return the handle and can be chained:

- `:match(...)` / `:exclude(...)` — adds or excludes root source files or glob patterns. Chloro modules imported by matched files are compiled automatically.
- `:headers(...)` (`ffi-lib` only) — selects `.chl` files whose public `extern "C"` declarations are emitted into generated `.h` headers alongside `<target>.o`.
- `:ffi_lib_c_include(path, name[, alias])` — exposes generated headers from another package's `ffi-lib` target to C/Chloro `#include`s (optionally under `alias`).
- `:object(...)` — adds prebuilt object files to link into this target.
- `:link(...)` — adds linker libraries for this target. Entries may be library name strings (default `kind = "system"`) or tables `{ "name", kind = "system" | "static" | "dynamic" }`, or nested lists thereof.
- `:flags(...)` — applies target-specific compilation flags.

Every target in a package implicitly inherits its package's `library()` (if declared), including its matched C sources, prebuilt objects, and linker libraries.

## Libraries

A package exposes importable Chloro modules, C compilation units, prebuilt objects, and link libraries via `library()`:

```lua
package("mathlib")
stdlib()

library()
    :match("*.chl", "native/*.c")
    :exclude("internal/*.chl")
    :object("prebuilt/helper.o")
    :link("m", { "z", kind = "static" })
```

Library methods return the handle and can be chained (`:match`, `:exclude`, `:object`, `:link`). Dependents reference the package via `dep("path/to/mathlib", "math")` (or `dep("path/to/mathlib")` to mount under `mathlib::`) and import matched modules as `import math::module_name;`. Same-package targets also inherit the package's `library()` automatically.

## Dependency substitutions

A replacement applies to every dependency on the same package in the build graph. Paths are relative to the declaring script and identify packages by the canonical path of their `chl.lua`. The replacement supplies its own name, exports, dependencies and link inputs. Each consumer keeps its local import prefix (when `prefix` is omitted or `nil`, the default comes from the **declared** dependency, not the replacement).

```lua
dep("vendor/graphics", "gfx", "platform/graphics")
```

Substitutions can chain. Repeating the same substitution is allowed. Conflicting replacements, substitution cycles, and self-dependencies (directly or after substitution) are errors. Ordinary package dependencies can be cyclic.

## Selecting a core

Portable libraries usually only need `stdlib()`. The standard library and the compiler's assertion runtime both depend on the selected core. The default hosted core uses libc. The bundled bare core traps on panic and requires an explicit allocator for allocating containers.

```lua
package("kernel")
stdlib()
core("_", bare())
```

Use `core("sys", "./platform")` to select a custom library and import its exported modules under `sys::`. Use `core("sys")` to mount whichever core the graph selects, or `core()` to mount it under `core::`. Calling `core("_")` declares an unmounted dependency. An explicit `core("_", hosted())` requires the hosted implementation. The CLI option `--core=hosted` or `--core=bare` overrides project selections for that invocation.

## Freestanding compilation

Freestanding and low-level codegen flags can be passed via CLI or target `:flags(...)` in `chl.lua`:

- `--freestanding` — sets `__STDC_HOSTED__=0` and disables host builtins.
- `--nostdlib` — omits standard system libraries and startup files when linking.
- `--nostdinc` — disables host system include directories.
- `--no-red-zone` — disables the x86-64 red zone (LLVM backend).
- `--code-model=default|small|kernel|medium|large` — sets the code model.
- `--reloc-model=default|static|pic|dynamic-no-pic` — sets the relocation model.
- `--target-features=+feat,-feat,...` — enables or disables target CPU features.
