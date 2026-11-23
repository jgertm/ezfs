"""Downloads the pinned Blender for the host machine.

The repository holds the unpacked Blender under `blender/` and, where the
platform needs them, the system libraries under `sysroot/`. `info.bzl`
tells the rules in defs.bzl where the executable and those libraries are.
"""

load(":pins.bzl", "BLENDER_ARCHIVES", "BLENDER_VERSION", "SYSTEM_LIBRARIES")

def _host_key(rctx):
    os = rctx.os.name.lower()
    arch = {"amd64": "x86_64", "x86_64": "x86_64", "aarch64": "aarch64", "arm64": "aarch64"}.get(rctx.os.arch, rctx.os.arch)
    name = "linux" if os.startswith("linux") else "macos" if os.startswith("mac") else "windows" if os.startswith("windows") else os
    return "{}-{}".format(name, arch)

_BUILD = """\
package(default_visibility = ["//visibility:public"])

exports_files(["{executable}"])

filegroup(
    name = "files",
    srcs = glob(["blender/**", "sysroot/**"]),
)
"""

_INFO = """\
BLENDER_VERSION = {version}
BLENDER_EXECUTABLE = {executable}
BLENDER_LIBRARY_DIR = {library_dir}
"""

def _blender_repository_impl(rctx):
    key = _host_key(rctx)
    archive = BLENDER_ARCHIVES.get(key)
    if archive == None:
        fail("No Blender {} is pinned for {}. Add one to tools/blender/pins.bzl; pinned: {}".format(
            BLENDER_VERSION,
            key,
            ", ".join(BLENDER_ARCHIVES.keys()),
        ))
    rctx.download_and_extract(
        url = archive["urls"],
        sha256 = archive["sha256"],
        stripPrefix = archive["strip_prefix"],
        output = "blender",
    )

    libraries = SYSTEM_LIBRARIES.get(archive.get("system_libraries", ""))
    library_dir = ""
    if libraries != None:
        for index, package in enumerate(libraries["packages"]):
            unpacked = "debs/{}".format(index)
            rctx.download_and_extract(
                url = package["url"],
                sha256 = package["sha256"],
                type = "deb",
                output = unpacked,
            )
            data = [f for f in rctx.path(unpacked).readdir() if f.basename.startswith("data.tar")]
            if len(data) != 1:
                fail("Expected one data.tar.* in {}".format(package["url"]))
            rctx.extract(data[0], output = "sysroot")
        rctx.delete("debs")
        library_dir = "sysroot/" + libraries["library_dir"]

    executable = "blender/" + archive["executable"]
    rctx.file("BUILD.bazel", _BUILD.format(executable = executable))
    rctx.file("info.bzl", _INFO.format(
        version = repr(BLENDER_VERSION),
        executable = repr(executable),
        library_dir = repr(library_dir),
    ))

blender_repository = repository_rule(
    implementation = _blender_repository_impl,
    doc = "The pinned Blender release for the host machine, with the system libraries it needs.",
)

def _blender_impl(mctx):
    blender_repository(name = "blender")
    return mctx.extension_metadata(reproducible = True)

blender = module_extension(
    implementation = _blender_impl,
    doc = "Provides the `@blender` repository.",
)
