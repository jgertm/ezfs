"""The Rust rules of this repository: rules_rust's, and every program,
test and shared library linked with `:math`. README.md."""

load(
    "@rules_rust//rust:defs.bzl",
    _rust_binary = "rust_binary",
    _rust_library = "rust_library",
    _rust_shared_library = "rust_shared_library",
    _rust_test = "rust_test",
)

# WebAssembly has no C library to replace.
_MATH = select({
    "@platforms//cpu:wasm32": [],
    "//conditions:default": [Label("//tools/rust:math")],
})

def _hermetic(kwargs):
    kwargs["link_deps"] = kwargs.get("link_deps", []) + _MATH
    return kwargs

def rust_binary(**kwargs):
    _rust_binary(**_hermetic(kwargs))

def rust_test(**kwargs):
    _rust_test(**_hermetic(kwargs))

def rust_shared_library(**kwargs):
    _rust_shared_library(**_hermetic(kwargs))

rust_library = _rust_library
