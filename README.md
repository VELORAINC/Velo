# Velo 0.4

Velo is a statically typed language for Linux x86-64 console programs and static libraries.
The compiler emits LLVM IR and builds native artifacts with Clang and the C toolchain.
XoraOS declarations are accepted in manifests; native builds target Linux.

## Build and install

Requires CMake 3.20+, a C++23 compiler, Clang, `cc`, `ar`, and GNU coreutils'
`sha256sum` for compiled libraries.

```sh
cmake -S . -B build
cmake --build build -j 4
cmake --install build --prefix "$HOME/.local"
```

Use `build/velo` from the checkout or `velo` from the installed `bin` directory. For example:

```sh
velo New Demo -Console
cd Demo
velo Check
velo Run -- "hello from Velo"
```

The [Arguments example](examples/Arguments) shows how to access command-line arguments.
Projects can use `velo Test`, `velo Format --check`, and `velo Lint` independently.
`Build` writes native artifacts to `Build/` and LLVM IR to `Build/Intermediate/` by default.

See [acceptance evidence](docs/Acceptance-0.1.md) for the supported 0.1 behaviors and
reproduction commands, and [the internal ABI](docs/ABI.md) for the compiler/runtime interface.

Velo 0.2 adds generics, value methods, enums, tuples, exhaustive pattern matching,
exact integer-to-float conversion and safe list operations.
[Acceptance and distribution](docs/Acceptance-0.2.md) shows how to validate 0.2
and use compiled libraries without their source files.

Velo 0.3 groups source files by their `module` declarations, validates imports
in dependency order, and keeps test modules and development dependencies out
of production builds. See [project acceptance](docs/Acceptance-0.3.md) for
the project workflow, regression coverage, and compiled-library compatibility.

Velo 0.4 adds explicit protocol conformance and generic constraints resolved at
compile time. See [protocol acceptance](docs/Acceptance-0.4.md) for diagnostics,
compiled-library examples, and regression commands.
