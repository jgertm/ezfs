"""Downloads the pinned Blender for the host machine.

The repository holds the unpacked Blender under `blender/` and, where the
platform needs them, the system libraries under `sysroot/`. Its target
`:blender` tells the rules in defs.bzl where they are (program.bzl).
"""

load(":pins.bzl", "BLENDER_ARCHIVES", "BLENDER_VERSION", "SYSTEM_LIBRARIES")

def _host_key(rctx):
    os = rctx.os.name.lower()
    arch = {"amd64": "x86_64", "x86_64": "x86_64", "aarch64": "aarch64", "arm64": "aarch64"}.get(rctx.os.arch, rctx.os.arch)
    name = "linux" if os.startswith("linux") else "macos" if os.startswith("mac") else "windows" if os.startswith("windows") else os
    return "{}-{}".format(name, arch)

_BUILD = """\
load("{rule}", "blender_program")

package(default_visibility = ["//visibility:public"])

blender_program(
    name = "blender",
    executable = "{executable}",
    files = glob({files}),
    library_dir = "{library_dir}",
)
"""

def _copy_from_disk_image(rctx, archive):
    """Copies the application out of the archive, with macOS's own tools."""
    image = "blender.dmg"
    rctx.download(url = archive["urls"], sha256 = archive["sha256"], output = image)
    mounted = rctx.path("mounted")

    def run(what, arguments, always = None):
        result = rctx.execute(arguments)
        if result.return_code != 0:
            if always:
                rctx.execute(always)
            fail("{}: {}".format(what, result.stderr or result.stdout))

    detach = ["/usr/bin/hdiutil", "detach", "-force", mounted]
    run("cannot open Blender's disk image", ["/usr/bin/hdiutil", "attach", "-readonly", "-nobrowse", "-noautoopen", "-mountpoint", mounted, rctx.path(image)])
    run("cannot make a directory for Blender", ["/bin/mkdir", "-p", rctx.path("blender")], always = detach)
    run("cannot copy Blender from its disk image", ["/bin/cp", "-R", mounted.get_child(archive["disk_image"]), rctx.path("blender")], always = detach)
    run("cannot close Blender's disk image", detach)
    rctx.delete(image)

def _blender_repository_impl(rctx):
    key = _host_key(rctx)
    archive = BLENDER_ARCHIVES.get(key)
    if archive == None:
        fail("No Blender {} is pinned for {}. Add one to tools/blender/pins.bzl; pinned: {}. Only the shapes of the aircraft need it.".format(
            BLENDER_VERSION,
            key,
            ", ".join(BLENDER_ARCHIVES.keys()),
        ))
    if "disk_image" in archive:
        _copy_from_disk_image(rctx, archive)
    else:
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
    rctx.file("BUILD.bazel", _BUILD.format(
        rule = Label("//tools/blender:program.bzl"),
        executable = executable,
        files = json.encode(["blender/**"] + (["sysroot/**"] if library_dir else [])).replace(",", ", "),
        library_dir = library_dir,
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
