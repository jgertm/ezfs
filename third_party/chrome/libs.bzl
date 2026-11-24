"""Unpacks the Debian packages listed in a lock file into one tree."""

_BUILD = """
# An empty file at the root of the tree, so a program can find the tree
# among its runfiles.
exports_files(["ROOT"])

filegroup(
    name = "files",
    srcs = ["ROOT"] + glob([
        "lib/x86_64-linux-gnu/**",
        "usr/lib/x86_64-linux-gnu/**",
        "usr/share/fonts/**",
    ], allow_empty = True),
    visibility = ["//visibility:public"],
)
"""

def _debian_libs_impl(rctx):
    lock = json.decode(rctx.read(rctx.attr.lock))
    for package in lock["packages"]:
        rctx.download_and_extract(
            url = package["url"],
            sha256 = package["sha256"],
            type = "deb",
        )

        # A .deb is an ar archive holding its files as data.tar.*.
        for member in rctx.path(".").readdir():
            if member.basename.startswith("data.tar"):
                rctx.extract(member)
            if not member.is_dir:
                rctx.delete(member)
    rctx.file("ROOT", "")
    rctx.file("BUILD.bazel", _BUILD)

debian_libs = repository_rule(
    implementation = _debian_libs_impl,
    attrs = {"lock": attr.label(mandatory = True, allow_single_file = True)},
    doc = "Downloads and unpacks the packages in a lock file written by resolve.py.",
)
