# Dead code

`//tools/dead_code:repository_test` finds the items that no code uses.
It reads all Rust and WGSL sources of the repository together. It takes less than one second.

| Term | Meaning |
|---|---|
| Item | A function, type, trait, constant, static, or macro. In WGSL, also a module variable. |
| Live | A test, `main`, an export, or a shader entry point uses the item, directly or through other live items. |
| Dead | Not live. |

The compiler reports dead code for one crate at a time. It does not report an unused `pub` item of a library.
Many files are in more than one crate here, and one crate does not use all of each file.
A `dead_code` warning of the compiler can thus be about an item that a different crate uses. This check examines all crates together.

## Correct a failure

1. Run `bazelisk test //tools/dead_code:repository_test`.
2. Delete each item that the test reports. The test also reports a Rust file that no `mod` and no Bazel file names.
3. If code outside Rust and WGSL uses the item, add `#[allow(dead_code)]` to it. Give the reason in a comment.
   Put the attribute on the item itself. The check ignores it on an `impl` block.

## Add a package

The rules in [tools/rust](../rust/README.md) give the sources of each package to the check.
The build stops if a package is not in [packages.bzl](../rust/packages.bzl). Add the package there.
A package that only exports sources does not stop the build. Add it too.
A symbolic macro cannot declare the sources. Call `rust_sources()` in the `BUILD.bazel` file of such a package.

## Limits

- The check compares names, not types. A dead item with the same name as a live item is not reported.
- A use of a local variable also counts as a use of an item with its name. In WGSL, a field or a parameter also counts.
- A word in a live Rust string counts as a use of a WGSL item with that name.
- An item is live if its name starts with `_`.
- An import does not count as a use.
- Code that only tests use is live.
- The check does not report struct fields, enum variants, or Bazel targets.
- The check does not read Python or JavaScript.
