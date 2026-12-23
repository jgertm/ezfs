# Rust rules

Load `rust_binary`, `rust_test`, `rust_shared_library`, and `rust_library` from `//tools/rust:defs.bzl`.
Do not load them from `@rules_rust//rust:defs.bzl`.
A variable, an import, a `mut`, or a dependency that a target does not use stops the build. Delete the dependency from `deps`.
If no other target of the crate uses it, delete it from `Cargo.toml` too.
Add each new package to [packages.bzl](packages.bzl). The [dead code check](../dead_code/README.md) reads its sources.

## Hermetic maths

The host C library supplies `sin`, `exp`, `pow`, and other maths functions to a Rust program.
Different C library versions can give different last bits for the same input.
A build tool such as the trim search can then give a different result on a different host.

The wrappers link `hermetic_math` into each program, test, and shared library.
`hermetic_math` defines each C maths function with the pure Rust `libm` crate.
A definition in the program replaces the definition in the shared C library.
Thus each host gets the same bits.

The WebAssembly build has no C library and does not use the override.

## Test

1. Run `bazelisk test //tools/rust:hermetic_math_test`.

The test runs `math_probe`, a linked program, on 4000 inputs per function.
It compares each result bit for bit with the `libm` crate.

## Limits

- Python tools use the host C library.
- The Rust compiler can calculate a maths call with constant arguments during compilation. It then uses its own C library.
- Cargo build scripts do not use the override.
