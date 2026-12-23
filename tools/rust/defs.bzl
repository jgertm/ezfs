"""The Rust rules of this repository: rules_rust's, and every program,
test and shared library linked with `:math`. README.md."""

load(
    "@rules_rust//rust:defs.bzl",
    _rust_binary = "rust_binary",
    _rust_library = "rust_library",
    _rust_shared_library = "rust_shared_library",
    _rust_test = "rust_test",
)
load(":packages.bzl", "RUST_PACKAGES")

# WebAssembly has no C library to replace.
_MATH = select({
    "@platforms//cpu:wasm32": [],
    "//conditions:default": [Label("//tools/rust:math")],
})

def rust_sources():
    """Declares `:rust_sources`, which //tools/dead_code reads."""
    native.filegroup(
        name = "rust_sources",
        srcs = native.glob(
            ["**/*.rs", "**/*.wgsl", "*.bzl", "BUILD.bazel"],
            allow_empty = True,
            # Copies of the shaders that Git ignores (comparisons/README.md).
            exclude = ["kept/**", "kept_mac/**"],
        ),
        visibility = ["//tools/dead_code:__pkg__"],
    )

def _declare(symbolic = False):
    # A symbolic macro can neither glob nor see the other rules: it passes
    # `symbolic = True`, and its package calls `rust_sources` itself.
    package = native.package_name()
    if package not in RUST_PACKAGES:
        fail("add \"{}\" to RUST_PACKAGES in //tools/rust:packages.bzl".format(package))
    if not symbolic and not native.existing_rule("rust_sources"):
        rust_sources()

# Errors in every target. Not dead_code: a file is in several crates here,
# and //tools/dead_code reads them together.
_LINTS = ["-D" + lint for lint in [
    "unreachable_patterns",
    "unused_assignments",
    "unused_crate_dependencies",
    "unused_imports",
    "unused_must_use",
    "unused_mut",
    "unused_variables",
]]

def _common(kwargs):
    _declare(kwargs.pop("symbolic", False))
    kwargs["rustc_flags"] = _LINTS + kwargs.get("rustc_flags", [])
    return kwargs

def _hermetic(kwargs):
    kwargs = _common(kwargs)
    kwargs["link_deps"] = kwargs.get("link_deps", []) + _MATH
    return kwargs

def rust_binary(**kwargs):
    _rust_binary(**_hermetic(kwargs))

def rust_test(**kwargs):
    _rust_test(**_hermetic(kwargs))

def rust_shared_library(**kwargs):
    _rust_shared_library(**_hermetic(kwargs))

def rust_library(**kwargs):
    _rust_library(**_common(kwargs))
