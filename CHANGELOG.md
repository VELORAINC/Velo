# CHANGELOG

> [!NOTE]
> This is in reverse chronological order, so newer entries are added to the top.
> Entries are written only when a major, minor, or patch version is closed.

## Velo 0.4.1

- Fixed
  - Use the same explicit LLVM target for Clang in project and test builds.
    This avoids an override warning when Clang uses a different default triple.
  - Keep the Velo 0.4 compiled-library contract compatible across this patch.

- Added
  - Register compiler acceptance, regression and stress coverage in CTest.
  - Add a runnable Diagnostics example with protocol-constrained generic code
    and two test blocks written in Velo.

## Velo 0.4

- Added
  - Static protocols with explicit structural conformances and protocol
    requirements resolved through existing specialization.
  - Protocol constraints on generic functions, including compiled-library
    consumption without source files.

- Fixed
  - Diagnostics E0401–E0409 for protocol visibility, conformance, signatures,
    generic constraints, private methods, and incompatible compiled modules.

- Changed
  - Native module format 5 serializes protocol requirements, conformances, and
    generic constraints.

## Velo 0.3.1

- Fixed
  - Order global initializers by binding dependencies across files, using path and declaration order to break ties.
  - Initialize globals before indirect reads and report cycles instead of returning zero-initialized storage.

- Changed
  - Compiled module format 4 supports individually guarded global initializers. Rebuild and distribute both library artifacts together.

- Added
  - Regression coverage for file renaming, inferred globals, interleaved initialization, and direct and indirect cycles.

## Velo 0.3

- Added
  - Recursive source discovery and deterministic dependency ordering for projects with multiple modules.
  - Per-file imports, package-scoped library internals, and validation of types exposed in public library interfaces.
  - C01–C10 acceptance coverage with the complete 0.1 and 0.2 regression matrices.

- Changed
  - Test modules and development dependencies are isolated from production, including when the configured test directory is under `Sources/`.
  - Native module format 3 separates internal library symbols by package.

- Fixed
  - Report missing imports, the complete chain of a module cycle, and both candidates in a module name conflict.
  - `Run` returns status 2 for library projects and does not execute a previous build after an error.

- Removed
  - `Component` as a reserved Velo project type; it belongs to Kodiak.

## Velo 0.2.1

- Added
  - Regression tests for mismatched library artifacts and stress fixtures for generic specialization and nested pattern coverage.

- Changed
  - Compiled module format 2 records the SHA-256 digest of the matching static archive. Rebuild and distribute the `.a` and `.vlm` together when upgrading from format 1. Library builds and consumers use the system `sha256sum`.

- Fixed
  - Reject mixed `.a` and `.vlm` files before linking, with a diagnostic that names both files.
  - Report `E0354` when branching generic specialization grows excessively instead of aborting on memory exhaustion.

## Velo 0.2

- Added
  - Generic functions and structures, explicit and inferred type arguments, and compile-time specialization.
  - Value-receiver methods, enumerations, tuples, and exhaustive `match` with nested patterns.
  - `Core.ToFloatExact`, `CoreCollections.Get`, and `CoreCollections.Concat`.
  - Compiled `.vlm` modules alongside static libraries, allowing consumers to generate new specializations without library source files.
  - Acceptance coverage for B01–B15, including the full A01–A17 regression suite.

- Changed
  - Native executables initialize library modules after initializing the runtime.
  - `Check` validates reachable specializations without writing build artifacts.

- Fixed
  - Accept map literals `[]` when a return type supplies the map type.
  - Report cyclic module initializers with a source location during `Check` and `Build`.

## Velo 0.1.4

- Added
  - Automated acceptance coverage and reproducible evidence for A01–A17.
  - A command-line arguments example and build/install documentation.

- Changed
  - `Check` validates without writing artifacts; native builds record dependency resolution.
  - The installed CLI includes the runtime sources required to build and test projects.

- Fixed
  - Library initializer IR, console entry-point selection, empty control-flow blocks, and UTF-8 and interpolation diagnostics.
  - Manifest syntax validation, recursive local dependency paths, and access to internal library modules.
  - CLI usage statuses, literal argument forwarding, paths with spaces, and rejection of XoraOS native builds and tests.
  - Formatting and syntax checks for `Package.vl`, and lint diagnostics for unused `Core` imports and `if let` bindings.
  - Runtime argument validation, recoverable console and filesystem errors, and numeric parsing range checks.

## Velo 0.1.3

- Changed
  - Formatter now preserves line and block comments and refuses to rewrite lexically or syntactically invalid source.
  - Linter now checks local bindings, including declarations nested in conditionals and loops.

- Fixed
  - Comments were previously discarded during formatting.

## Velo 0.1.2

- Added
  - Native `test` runner: test blocks are compiled as functions and executed through a runtime setjmp-based harness that reports `RUN`, `PASS`, or `FAIL` for each test.
  - Support for continuing with subsequent tests after a failed assertion while returning exit code 1 when any test fails.

- Changed
  - Replaced the temporary text-transform test runner with direct AST/LLVM code generation (`isTestRunner` mode).
  - `Velo Test` now honors `Tests.Enabled` and the configured `Tests.Directory`.

- Fixed
  - Assertion failures inside tests abort only the current test and include source location in the failure report.
  - Assertion failures outside the test runner remain fatal runtime errors with exit code 1.

## Velo 0.1.1

- Added
  - Hidden managed-object header with type tags and per-struct clone/equality hooks in the C runtime, plus deep clone and structural equality helpers for strings, lists, maps, `Option`, `Result`, errors, and structs.
  - Internal ABI documentation in `docs/ABI.md`, including value semantics, variant payload representation, allocation lifetime, and global initializer ordering.
  - Support for typed empty collection literals (`List[T]` and `Map[K, V]`), generic map keys (`String`, `Int`, `Float`, `Bool`, `Char`), and list index assignment (`List[T][i] = ...`) on mutable destinations.
  - Dependency-aware topological ordering of module global initializers, with cycle diagnostics.

- Changed
  - Enforced value semantics across bindings, assignments, function arguments, returns, container insertion, and `if let` extraction so copies remain independent.
  - Made function parameters mutable copy bindings while preserving caller values.
  - Enforced explicit imports for `Core` namespaces (`Console`, `Process`), standard modules, and user modules; added private-declaration diagnostics and package-level module conflict detection.
  - Generalized `Option`/`Result`/`List`/`Map` type compatibility for context-typed `None`, `Err`, `Ok`, and empty collection literals.
  - Strengthened semantic validation for unknown types, built-in type arity, map key types, map index assignment, const paths, and return-on-all-paths checking.
  - Updated string interpolation to decode escapes per literal part, preserve embedded NUL bytes, and reject non-scalar interpolated values.
  - Stopped writing `.Velo/ResolvedDependencies.vl` for invalid projects.

- Fixed
  - Fixed composite `Option`/`Result` payload cloning and extraction so nested structs and lists preserve independent values.
  - Fixed `if let` on `Result[Void, E]` values produced by `CoreFileSystem.WriteText` and `CreateDirectory`.
  - Fixed integer overflow/underflow diagnostics with source locations for arithmetic, negation, division, remainder, and compound assignments.
  - Fixed empty-map literals represented as `[]` failing semantic validation when a contextual `Map` type is declared.
  - Fixed duplicate module/declaration handling across files of the same module and entry-point `Main` validation.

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
