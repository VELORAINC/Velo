# CHANGELOG

> [!NOTE]
> This is in reverse chronological order, so newer entries are added to the top.
> Entries are written only when a major, minor, or patch version is closed.

## Velo 0.1

- Added
  - C++23 compiler pipeline under `Sources/Compiler`: lexer, parser, AST, semantic analysis, diagnostic engine, and LLVM IR code generation for Linux x86-64.
  - C runtime under `Sources/Runtime`: managed heap strings, lists, maps, value copying, `Option`/`Result` helpers, console I/O, file/directory operations, math helpers, UTF-8 handling, and fatal runtime diagnostics.
  - Official CLI (`Sources/CLI/main.cpp`) implementing `New`, `Check`, `Build`, `Run`, `Test`, `Format`, `Lint`, `Clean`, `Info`, `Doctor`, `Version`, and `Help`.
  - `PackageTool` (`Sources/PackageTool`): `Package.vl` parser, manifest validation, SDK/local dependency resolution, and `.Velo/ResolvedDependencies.vl` generation.
  - `Sources/Formatter`, `Sources/Linter`, and `Sources/Testing` providing source formatting, PascalCase/unused-import linting, and test discovery/execution scaffolding.
  - Top-level `CMakeLists.txt` building the `velo` CLI and the `velo_runtime` static library, plus Apache-2.0 `LICENSE`.

- Changed
  - Replaced the legacy prototype layout (`compiler/`, `tools/velo/`, `test/`, `utils/`) with the `Sources/` layout driven by CMake.
  - Migrated the runtime `String` ABI to heap-allocated `%VeloString*` values so generated LLVM IR and C runtime calls agree on argument and return types.
  - Added source locations to binding AST nodes so diagnostics and lint rules can report file, line, and column.
  - Wired automatic discovery of the development runtime source via `VELO_RUNTIME_C` and executable-relative paths.

- Removed
  - Legacy C++ prototype compiler, its unit-test harness, sample `.vl` fixtures, and the Python test runner from the previous repository contents.

- Fixed
  - Repaired the broken duplicated tail of `Sources/Compiler/lexer.cpp` and the missing `<functional>` include in `Sources/Compiler/sema.cpp`.
  - Fixed the LLVM/C struct-by-value ABI mismatch that caused generated executables to segfault when creating strings.
  - Corrected hardcoded GEP array sizes for panic/assert string constants in emitted IR.
