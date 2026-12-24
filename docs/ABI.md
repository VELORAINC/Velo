# Internal runtime ABI (Velo 0.1)

This document describes the implementation-internal convention between LLVM IR emitted by
`Sources/Compiler/codegen.cpp` and the C runtime in `Sources/Runtime/`. It is **not** a public
binary ABI for the language; 0.1 only fixes language-level semantics.

## Managed heap values

Runtime and generated code pass every dynamic value as an opaque pointer (`i8*` or a typed
pointer to an opaque runtime struct). Every managed allocation created by `velo_alloc_obj`
has a hidden header immediately before the payload:

```c
typedef struct VeloObjHeader {
    int32_t tag;                       // VELO_OBJ_* tag
    int32_t reserved;
    void* (*clone_fn)(void*);          // optional deep clone hook (structs)
    bool (*equal_fn)(void*, void*);    // optional structural equality hook (structs)
} VeloObjHeader;
```

Payloads are aligned to 8 bytes (the header is 24 bytes on Linux x86-64). Tags are:

| Tag | Payload type |
| --- | --- |
| `VELO_OBJ_INT` | boxed `int64_t` |
| `VELO_OBJ_FLOAT` | boxed `double` |
| `VELO_OBJ_BOOL` | boxed `bool` |
| `VELO_OBJ_CHAR` | boxed `int32_t` Unicode scalar |
| `VELO_OBJ_STRING` | `VeloString` (immutable UTF-8 bytes) |
| `VELO_OBJ_LIST` | `VeloList` (boxed/managed element pointers) |
| `VELO_OBJ_MAP` | `VeloMap` (managed key/value pointers) |
| `VELO_OBJ_STRUCT` | generated struct layout |
| `VELO_OBJ_OPTION` | `VeloOption` (`tag` + payload pointer) |
| `VELO_OBJ_RESULT` | `VeloResult` (`tag` + payload pointer) |
| `VELO_OBJ_ERROR` | `VeloError` (`code`, `message` strings) |

## Value semantics

- `String` values are immutable. Copying a string shares the `VeloString` object; no runtime
  operation mutates string bytes.
- `List`, `Map`, `Option`, `Result` and user structs have value semantics. Generated code clones
  composite values (`velo_list_clone`, `velo_map_clone`, `velo_option_clone`,
  `velo_result_clone`, or the generated per-struct `clone$...` function) on binding initialization,
  assignment, function argument passing, returns, and extraction from containers/variants.
- Containers store managed pointers. Primitive elements are boxed (`velo_box_*`); composite
  elements are stored as their managed object pointer (which already carries the header).
- `velo_value_clone` deep-clones any managed value using the header tag and clone hook.
- `velo_value_equal` implements structural equality (used by `==`, `!=` and
  `CoreTesting.AssertEqual`) for strings, primitives, lists, maps, options, results, errors and
  structs. Floating-point equality follows IEEE 754 (`NaN != NaN`).
- `CoreCollections.Append`, `Insert` and `Remove` return new values and never mutate their input.

## Option / Result payloads

`VeloOption` uses `tag = 1` for `Some` and `tag = 0` for `None`; `VeloResult` uses `tag = 0` for
`Ok` and `tag = 1` for `Err`. Payloads are managed pointers:

- primitives are boxed with `velo_box_*`;
- strings, lists, maps, structs and nested variants are stored as their managed object pointer;
- `Result[Void, E]` uses a null payload for `Ok`.

`if let` tests the tag, unwraps the payload, unboxes according to the static type, and clones the
bound value. The bound variable only exists in the corresponding block. Binding a `Void` payload
introduces no usable storage.

## Runtime allocation and release

`velo_alloc` tracks every allocation in a process-lifetime table. `velo_runtime_shutdown` frees
all tracked managed blocks when a program completes; a fatal runtime error terminates the process
immediately. There is no public `free`, pointer type or `unsafe` operation in 0.1.

## Global initialization

Module-level bindings are stored in external LLVM globals named `@g$<module>$<name>` (sanitized).
Each module has a guarded initializer `@init$<module>` which initializes its bindings in source
order. Modules are initialized in dependency/import topological order (dependencies first);
import cycles that affect initialization are reported as `E1008`. Executables call the
initializers after `velo_runtime_init` and before `Main`; libraries register them in
`@llvm.global_ctors` with increasing priorities. References to a later binding in the same file
are rejected during semantic analysis (`E0318`), so initializer dependency order is explicit.
