# Changelog

> [!NOTE]
> This is in reverse chronological order, so newer entries are added to the top.

## Velo 0.2

## Velo 0.1

### 08-12-2026

- Added
  - Automatic Reference Counting for classes: objects carry a
    `{ meta, strong, weak }` header, `deinit` runs when the last strong
    reference is released, and owned fields/locals/arguments/returns are
    retained and released.
  - `weak` and `unowned` storage for fields and locals, including weak
    optional loads through `velo_weak_load` and retain-cycle breaking.
  - Value semantics for structs/enums vs reference semantics for classes,
    covered by the phase 6 test suite.
  - Printing for structs and classes in `show`, completing printing for all
    Velo value types.
  - String APIs: `uppercase`, `lowercase`, `trim`, `has_prefix`,
    `has_suffix`, `contains`, and `index_of`.
  - List APIs `remove_at`, `insert_at`, `index_of`, and `contains`; Map APIs
    `remove_key` and `contains_key`.
  - Overflow traps for plain `+`, `-`, `*`, and unary `-`; `+%`/`-%`/`*%`
    keep wrapping.
  - `velo repl`, a persistent interactive REPL with `:help`, `:reset`, and
    `:quit`.
- Changed
  - Reorganized the compiler into `compiler/` with one crate per phase:
    `velo_span`, `velo_diag`, `velo_lexer`, `velo_parser`, `velo_ast`,
    `velo_resolve`, `velo_sema`, `velo_hir`, `velo_mir`, `velo_codegen_llvm`,
    `velo_driver`, and `velo_cli`.
  - Split the C runtime into `runtime/include/velo_rt.h` and
    `runtime/src/{alloc,string,panic,entry}.c` with shared runtime tests.
  - Added a Velo standard library under `stdlib/` (`core`, `alloc`, `io`,
    and an automatically imported `prelude.vl`).
  - Moved tooling and behavioral tests into `tests/{lexer,parser,sema,run,fail,fuzz}`.
  - Added `examples/hello`, `examples/wordcount`, and `examples/calc`, each with
    a `velo.toml` manifest.
  - Renamed the CLI binary from `veloc` to `velo` and added `velo test`.
  - Project manifests now use `velo.toml` (`[package] name/version/entry`);
    `Package.vl` remains as a compatibility fallback.
  - Moved packaging to `tools/` and updated the installer to ship the runtime
    and standard library directories.

### 07-12-2026

- Added
  - `match` statements with `when`, `default`, and explicit `fallthrough`.
  - Patterns for literals, ranges (`1...5`, `0..<10`), tuples, `nil`, and the `_` wildcard.
  - Exhaustiveness checks for `match` on `Bool` values (`true` and `false` arms) and catch-alls.
  - `repeat { } while cond;` loops.
  - Labels on `while`, `repeat`, `for-in`, and `match`, with labeled `break` and `continue`.
  - `for-in` over `Map` values, binding `(key, value)` or a single `(K, V)` tuple, and over `String` values as UTF-8 `Char` scalars.
  - Semantic checks for unknown labels, `continue` to a non-loop label, non-exhaustive matches, wrong map/string binding counts, and `fallthrough` in the last arm.
  - Function argument labels (`fn saludar(a nombre: String)`), default parameter values, variadic parameters (`Int...`), and `inout` parameters.
  - Function types such as `(Int) => Int`, references to named functions as values, and calling function-typed values.
  - Nested functions, closure literals (`{ (x: Int) => ... }`), capture lists, trailing closures, and automatic capture of enclosing variables.
  - Locals are stored in heap cells so closures share mutations with the enclosing scope, and closure environments survive returns.
  - Semantic checks for missing/duplicate labels, variadic placement, `inout` on constants, function values called with labels, and unknown capture names.
  - Local imports with `import "archivo.vl";`, resolved relative to the importing file, with cycle detection.
  - Short-circuiting logical operators `&&` and `||`.
  - Optional comparisons against `nil` now check presence only, so payload types such as `List` do not need comparison support.
  - Structs with fields, memberwise and custom `init`, methods, `self`, implicit field access, and `mutating fn`.
  - Struct values use value semantics, can be nested, stored in `List`/`Map`, passed to functions, and captured by closures.
  - Semantic checks for duplicate fields/methods, unknown fields, assigning to const fields, and mutating fields from non-mutating methods.
  - More end-to-end tests for arithmetic precedence, conversions, recursion, chars, interpolation, and structs.
  - Enums with associated values, enum methods, value bindings in `when` patterns, and exhaustive enum matching.
  - Classes with heap reference semantics, stored properties, methods, initializers, inherited initializers, `deinit` syntax, inheritance, `override`, `super.method`, and `super.init`.
  - Dynamic dispatch through per-class metadata and method slots.
  - Class casting with `is`, `as`, `as?`, and `as!`, including optional class values.
  - Optional chaining with `?.` for fields and methods.
  - User-defined subscripts with `get` / `set`.
  - Nested structs, enums, and classes, including qualified names such as `Outer.Inner`.
  - Tests for enums, inheritance, dynamic dispatch, casting, optional chaining, subscripts, nested types, missing `override`, and non-exhaustive enum matches.
  - Protocol declarations with method/property requirements, associated types, inheritance, conformance checks, and exhaustiveness-style diagnostics.
  - Protocol existentials with boxing, witness tables, and dynamic dispatch.
  - Extensions adding methods, associated type aliases, and protocol conformance.
  - Generic functions, structs, enums, and classes with monomorphization, type inference, and `<T: P>` constraints.
  - Generic enum construction and pattern matching (`Maybe.some(n)`).
  - Tests for generics, protocols, associated types, constraints, extensions, existential dispatch, and conformance errors.
  - C FFI with `extern fn`, `@c_export`, opaque `Ptr`, and `velo build --lib` static archives.
  - Lexer trivia mode for comments and whitespace.
  - `check/build --json` structured diagnostics and parser recovery at declaration boundaries.
  - `Package.vl` project builds with `velo build`.
  - Token-based `velo fmt`, `--check`, and stdin mode.
  - `velo symbols` JSON output with signatures, docs, and ranges.

### 06-12-2026

- Added
  - `Char` type with `'a'` literals, UTF-8 printing, comparisons, and `Int`/`Char`/`String` conversions.
  - Sized integer types (`Int8`…`Int64`, `UInt`…`UInt64`) with arithmetic, comparisons, printing, and literal-fit checks.
  - Numeric conversions expressed as constructors, for example `Int(x)`, `Double(x)`, `UInt8(x)`, and `Char(65)`.
  - String interpolation with `{expr}` and `{{` for a literal brace.
  - Tuples with `.0`/`.1` access, `(a, b)` destructuring, tuple returns, printing, and equality.
  - `List[T]`, `Map[K, V]`, type aliases via `alias Nombre = Tipo;`, `count`, `append`, subscript reads/writes, and list `for-in`.
  - Wrapping arithmetic operators `+%`, `-%`, and `*%`.
  - String concatenation with `+`.
  - File-based example tests under `tests/run/` with expected output.

### 03-12-2026

- Added
  - Typed HIR produced by semantic analysis; codegen now consumes typed nodes.
  - Local type inference for `var` and `const` declarations.
  - Optionals with `?`, `!`, `nil`, `??`, and `if const` / `if var` binding.
  - `Double` and `Float` types, literals, arithmetic, comparisons, and printing.
  - Integer ranges (`..<`, `...`) and `for-in` loops.
  - `break` and `continue` with semantic checks for use outside loops.

- Changed
  - `show` now prints `nil`, optional payloads, and floating-point values.

### 02-12-2026

- Changed
  - Renamed the language and toolchain from Velora to Velo across crates, compiler binaries, runtime symbols, and examples.
  - Renamed the compiler CLI to `velo`.
  - Statements now end with `;`, and return types use `=>` instead of `->`.

- Added
  - Source-aware diagnostics with file, line, column, caret, and stable error codes.
  - Semantic checks for missing returns, out-of-scope variables, shadowing, and duplicate declarations.
  - Friendly compiler errors when `clang` or the Velo runtime is missing.
  - End-to-end tests for exit codes, division by zero, string equality/escapes, UTF-8 text, function calls in expressions, `else if`, precedence, comments, and integer overflow.
  - Linux `curl` installer, release packaging script, and tag-based release workflow.

- Fixed
  - Native `main` functions returning `Int` now use the C `i32` entry-point ABI correctly.
  - Runtime and crate lookups now use the `Velo`/`VELO_RUNTIME` names.
  - UTF-8 text literals are preserved byte-for-byte.
  - The compiler now reports a clear error when the old `->` return syntax is used.
  - Temporary build files use the platform temp directory instead of a hard-coded path.

### 01-12-2026

- Added
  - Bootstrapped Rust workspace for Velo compiler crates.
  - Implemented lexer, parser, semantic analysis, and LLVM IR codegen for the v0.1 language subset.
  - Added `velo` CLI with `check`, `emit-ir`, `build`, and `run` commands.
  - Added minimal C runtime for `show`, string equality, and division-by-zero abort.
  - Added `examples/hello.vl` for the initial MVP flow.
  - Added runtime discovery via `VELO_RUNTIME` and standard install locations.
  - Added CLI end-to-end tests for running programs and semantic errors.
