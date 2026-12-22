---
name: chloro
description: >-
  Write, review, and build Chloro (.chl) source code and chl.lua projects.
  Use when authoring or debugging Chloro code, working with Chloro ownership,
  references, tagged unions, comptime/staging, intrinsics, C interop, or the
  Chloro standard/core libraries.
---

# Chloro

Chloro is a C-family systems language with linear/affine resource traits, borrowed pointers, tagged unions, exhaustive matching, dependent compile-time types, and two-level staging.

## Declarations, types, and attributes

- **Primitives**: C scalar types plus `i8`/`i16`/`i32`/`i64`, `u8`/`u16`/`u32`/`u64`, `isize`/`usize`, `f32`/`f64`, `bool`, `void`. (`i64`/`u64`/`f64` require targets with ≥ 8-byte pointers.)
- **Variables**: `int x = 1;`, `auto y : int = 2;`, `auto z = x;`, `auto arr : int[2] = { 1, 2 };`. In locals and globals, `auto` strips references and top-level `const`.
- **Aggregates & aliases**: positional or designated initializers (`Point p = { .x = 1, .y = 2 };`). `typedef @strong int Id;` creates a distinct type requiring explicit casts across the boundary.
- **Scoped enums**: `enum Color : @strong int { Red, Green };` accessed as `Color::Red` (underlying base must be `int`).
- **Qualifiers**: `const`, `volatile`, and `restrict` (on pointers; lowers to LLVM `noalias`).
- **Layout & sections**: `alignas(64)` / `_Alignas(...)` (power-of-two, cannot weaken natural alignment), `struct Header : @packed { ... };` (cannot take address/reference of under-aligned packed fields), `@section(".rodata.tag")`.

```chl
alignas(64) u32 cache_line = 42;
struct Header : @packed { u8 magic; u32 len; };
typedef @strong int BlockId;
enum Color : @strong int { Red, Green };
```

## References, pointers, and strings

- **References (`T&`)**: bind to an object; assignment writes through to the referent. Valid in parameters, returns, and `is`/`match` bindings. Local variables and struct fields of type `T&` are rejected — store a `T ref*` instead.
- **Borrowed & non-null pointers**: `&obj` yields `T ref*` (borrowed, safe to dereference in `safe` code; weakens to `T*`; pointer arithmetic produces raw `T*`). `T nonnull*` expresses a non-null pointer.
- **Strings**: string literals have sized `const str ref*` type (including trailing NUL, retaining embedded NULs); unsized `const str ref*` erases the extent and converts to `const char*`.

```chl
int update(State ref* s) safe {
    s->value = 9;
    return (*s).value;
}
const str ref* greeting = "hello";
const char* cstr = greeting;
```

## Ownership, cleanup, safety, and contracts

- **Ownership traits** (after `:` on `struct` / `enum union`):
  - `@nocopy`: forbids implicit copies.
  - `@nodrop`: requires explicit consumption on every exit path (implies `@nocopy`).
  - `@unsafe_move`: moving requires an `@unsafe` context.
  - `@copy_traits(T1, T2, ...)`: propagates traits from component types (at most one per declaration).
  - `@comptime`: comptime-only aggregate (e.g. `std::allocator`).
- **Moves & consumption**: `move x` transfers ownership. Consume `@nodrop` values via their `drop` function, `@ownership.leak(x)` (unsafe), or destructure with `@unpack(move x) { field: binding };`.
- **Adoption**: `auto alias = @ownership.adopt(@unsafe(source));` binds an owned local directly to `source`'s storage (unsafe; `source` must stay live).
- **`defer`**: `defer cleanup(move res);` runs in LIFO order on every scope exit (`return`, `break`, `continue`), after computing a `return` value.
- **Safety**: `safe` functions restrict raw pointer dereference/member access, calling non-`safe` functions, ptr↔int casts, raw-to-`ref*` conversions, `@ownership.leak`, `@ownership.adopt`, and moving `@unsafe_move` values to `@unsafe(expr)` or `@unsafe { ... };`.
- **Contracts**: `pre: (cond), post(res): (cond)` (or `post: (cond)`). Predicates must be pure unless wrapped in `@unsafe`.

```chl
struct Handle : @nodrop { int fd; };
void Handle::drop(Handle h) { @ownership.leak(h); }

void use_handle(Handle h) {
    defer Handle::drop(move h);
}
```

## Expressions, pipes, tagged unions, and matching

- **Casts**: C-style `(T) x` or postfix `x as T`.
- **Precedence caveat**: bitwise `&` and `^` bind tighter than `==`/`!=`, and `|` has the same precedence as `==`/`!=` (unlike C — parenthesize bitwise ops in comparisons).
- **Pipes**: `a |> f(b)` passes `a` as arg 0; `b |>(1) f(a, c)` inserts at 0-based index 1; `f(a) <| b` appends as the last arg.
- **Value blocks**: `.{ int x = 2; yield x + 1; }` produces a value via `yield`.
- **Tagged unions**: `enum union Shape { circle :: int, empty };`, constructed with `Shape::circle(7)` / `Shape::empty()`, or `_::circle(7)` when the type is known.
- **Testing & matching**: `if (s is circle(auto& r) && r > 0) { r = 9; }`. `match` is exhaustive on tagged unions, enums, and integers (plain C enums still require `_ => ...`). Dereference pointer subjects before matching. Mix `=> expr,` arms, `=> { ... }` void statement blocks, and `=> .{ ... yield v; }` value blocks. Use `match (move val)` to consume an owning union.

```chl
int area(Shape s) => match (s) {
    circle(auto r) => r * r,
    empty() => 0,
};
```

## Functions, closures, and arguments

- **Signatures**: `int add(int a, int b) => a + b;` or trailing `auto add(int a, int b) -> int => a + b;`. Function type `fn(int) -> int`, pointer type `fn*(int) -> int` (named functions coerce to pointers).
- **Associated functions**: `Point Point::new(int x, int y) => { x, y };` — called via `Point::new(1, 2)` or `p |> Point::sum()` (no implicit `this`).
- **Closures & partial application**: `auto dbl = |int x| => x * 2;`; `|auto x| => ...` infers parameter types from expected callback signatures. Supplying leading comptime args partially applies a function.
- **Named comptime arguments**: `holder(int, .count = 3)` overrides defaults.

## Comptime and staging

- **Evaluation**: `comptime` functions run at compile time; `constexpr` functions work at compile time or runtime; `comptime expr` forces compile-time evaluation. `comptime match (...)` branches at compile time.
- **Dependent types & deduction**: `comptime type Box(type T) => struct { T value; };` (or `= struct { ... };`). Use `_` as a deduction hole (`comptime type T = _`), and `_: T` to capture deduced components (`usize len(const Box(_: T)& b) => sizeof(T);`). Types compare with `==` and `!=`.
- **Quotation (`^T`)**: `^T` is staged code producing `T`. Quote expressions with `emit expr` (binds tighter than infix ops), across infix ops with `emit $ a + b`, piped calls with `|> emit f()`, and blocks with `emit .{ ... }`.
- **Contextuality**: `-^T` / `-type` / `-emit` mark independent code (cannot capture caller runtime context; can be forced at comptime when evaluable). `+^T` / `+type` / `+emit` mark contextual code. Independent weakens to contextual, never the reverse.
- **Control escape & reification**: postfix `!` allows staged code to splice `return`/`break`/`continue` into the caller (e.g., `opt::try` / `opt::unwrap_or`). `then` passes the following statements as a callback body (`with_x(emit v)! <| |^auto x| then ...`). `@reify(fn(...) -> T, cb)` materializes a runtime function pointer from staged/capture-free code.

```chl
comptime ^void each(type T = _, ^T a, ^T b, fn cb(^T) -> ^void)
    => emit .{ cb(a); cb(b); };

fn* diff(int, int) -> int =
    @reify(fn(int, int) -> int, |auto a, auto b| => a - b);
```

## Intrinsics

- **`@builtin.*`**:
  - Binary `(T, lhs, rhs)` (pass `_` for `T` to deduce): `add`, `sub`, `mul`, `div`, `mod`, `eq`, `neq`, `lt`, `le`, `gt`, `ge`, `b_and`, `b_or`, `b_xor`, `l_shift`, `r_shift`.
  - Unary `(T, x)`: `neg`, `b_not`, `pre_inc`, `pre_dec`, `post_inc`, `post_dec`.
  - Logical: `l_and(a, b)`, `l_or(a, b)`, `l_not(a)`.
  - Layout: `size_of(x)`, `align_of(x)`, `offset_of(T, field)`.
  - Casts (`@builtin.cast.*`, taking `(Target, val)`): `c`, `as`, `int`, `int_to_float`, `float_to_int`, `float`, `int_to_ptr`, `ptr_to_int`, `bitcast`.
- **`@type.*` & `@type(...)`**: `type_of`, `decay`, `unqualify`, `pointer_inner`, `reference_inner`, `is_int`, `is_float`, `is_pointer`, `is_signed`, `is_reference`, `is_const`, `is_nodrop`, `is_nocopy`, `is_unsafe_move`. `@type(expr)` lifts a comptime type expression into type position.
- **`@ownership.*` & `@unpack`**: `copy`, `move`, `adopt`, `leak`; `@unpack(move agg) { f: bind };`.
- **`@control.*`**: `break()`, `continue()`, `unreachable()`.
- **`@internal.*`**: `assert(cond[, msg])`, `assume(cond)`, `trap()`.

## Modules, C interop, `chl.lua`, and CLI

- **Imports & visibility**: declarations are `private:` by default; use `public:` / `private:` sections. Imports are always absolute with a mounted prefix (no relative imports): `import std::optional as opt;`, grouped `import std::{collections::vector, optional} as std;`, or `as _` to import into root. In single-file mode, only `std::` imports are allowed.
- **C interop**: `extern "C":` sets C linkage (private by default; `public extern "C":` exports bindings and marks declarations for `ffi-lib` header generation). `#include <...>` uses C linkage and inherits current visibility.
- **`chl.lua` project config**:
  - `package("name"[, "prefix"])` (rejects `"_"`; `prefix` sets the package's sole self-import prefix, defaulting to `name`), `source_root("src")`, `stdlib([prefix])`, `core([prefix[, replacement]])` (`hosted()` default, `bare()` for no-libc), `dep(path[, prefix[, replacement]])` (omitted/`nil` mounts using the declared dependency's prefix, `"_"` is unmounted, replacement substitutes that package graph-wide; self-dependencies including `dep(".", ...)` are rejected), `builtin("std"|"core")`.
  - `include(path[, alias])`, `define(name[, val])`, `link(...)`, `object(...)`, `flags(...)`.
  - Profiles (chainable methods): `debug_profile()` or `profile("release"[, base])` with `:backend("cranelift"|"llvm")`, `:optimize("O0"|"O1"|"O2"|"O3"|"Osize"|"Ofast")`, `:no_assert([bool])`, `:no_analysis([bool])`, `:strict("explicit-return"[, bool])`, `:define(...)`.
  - Targets & libraries (chainable methods): `target("app", "executable"):match("main.chl"):exclude(...)`; `target("api", "ffi-lib"):headers("api.chl"):ffi_lib_c_include(path, name[, alias])`; `library():match("**/*.chl")`.
- **CLI**: `chloro <files...> [-c] [-o out] [-I dir] [-D k=v]`, `chloro init <name>`, `chloro build [targets...] [-p profile]`, `chloro run [target] [-p profile] [-- args...]`, `chloro doc [path] [-o out]`.
  - Overrides & freestanding flags: `--backend-cranelift`/`--backend-llvm`, `-O0`..`-O3`/`-Os`/`-Ofast`, `--core=hosted|bare`, `-Wexplicit-return`/`-Wno-explicit-return`, `--unsafe`, `--unsafe-no-assert`, `--unsafe-no-analysis`, `--freestanding`, `--nostdlib`, `--nostdinc`, `--no-red-zone`, `--code-model=...`, `--reloc-model=...`, `--target-features=...`.

## Standard and core libraries (`references/lib/`)

Inspect [references/lib/](references/lib/) directly for exact module APIs and signatures (note: ignore `references/lib/wip/`, which is experimental/unstable). Search tools often skip symlinks unless passed `-L`, so open known files directly:

- **Core** (`references/lib/core/`): `hosted/src/{memory,panic}.chl` (default libc-backed) and `bare/src/{memory,panic}.chl` (traps on panic; requires explicit allocators).
- **Collections** (`references/lib/std/collections/`): `vector.chl` (`@nodrop`, allocator-parameterized, `drop` / `drop_with`), `string.chl` (`@nodrop`), `span.chl`, `array.chl`.
- **Memory & cells** (`references/lib/std/memory/` & `cell/`): `allocator.chl`, `allocation.chl`, `box.chl`, `../memory.chl`, `cell/rcell.chl`.
- **Core std types & utilities** (`references/lib/std/`): `optional.chl` (`opt(T)`, `opt::try`, `opt::unwrap_or`, `opt::expect`), `result.chl`, `functional.chl`, `math.chl`, `panic.chl`, `thread.chl`.
- **Streams, I/O, networking, platform** (`references/lib/std/`): `stream.chl`, `stream/{pull,push}.chl`, `io/{stdio,file}.chl`, `net/{address,error,tcp,udp}.chl`, `platform/posix.chl`.
- **C headers & compiler runtime**: `references/lib/libc/*.h`, `references/lib/intrinsic/assertion.chl`.
