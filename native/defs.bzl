"""Rules of the native program (README, "Native")."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//deck:bundle.bzl", "DeckLayoutInfo")

def _pick_impl(ctx):
    picked = [f for f in ctx.files.srcs if f.basename == ctx.attr.basename]
    if len(picked) != 1:
        fail("%s: %d files named %s" % (ctx.label, len(picked), ctx.attr.basename))
    return [DefaultInfo(files = depset(picked))]

pick = rule(
    implementation = _pick_impl,
    doc = "The one file of `srcs` named `basename`: a library of a Debian package's tree.",
    attrs = {
        "srcs": attr.label_list(allow_files = True, mandatory = True),
        "basename": attr.string(mandatory = True),
    },
)

def _macos_sdk_link_impl(ctx):
    frameworks = ctx.files.frameworks

    def root(files, suffix):
        for f in files:
            at = f.path.find(suffix)
            if at >= 0:
                return f.path[:at + len(suffix)]
        fail("%s: no file under %s" % (ctx.label, suffix))

    # As ./external/...: zig takes `-Fexternal/...` for no directory at
    # all ("searched paths: none"), and `-F./external/...` as it is.
    libraries = ctx.files.libraries
    flags = [
        "-F./" + root(frameworks, "/System/Library/Frameworks"),
        "-L./" + root(libraries, "/usr/lib"),
    ]
    linker_input = cc_common.create_linker_input(
        owner = ctx.label,
        user_link_flags = flags,
        additional_inputs = depset(frameworks + libraries),
    )
    return [CcInfo(linking_context = cc_common.create_linking_context(linker_inputs = depset([linker_input])))]

macos_sdk_link = rule(
    implementation = _macos_sdk_link_impl,
    doc = """The macOS SDK's frameworks and libraries, to link against: where
    a crate asks for `-framework Metal` or `-lobjc`, the linker finds
    their stubs here (third_party/macos_sdk). zig has its own libSystem
    and no libobjc.""",
    attrs = {
        "frameworks": attr.label(mandatory = True, allow_files = True),
        "libraries": attr.label(mandatory = True, allow_files = True),
    },
    provides = [CcInfo],
)

def _optimised_impl(_settings, attr):
    settings = {
        "//command_line_option:compilation_mode": "opt",
        "//command_line_option:platforms": "//platforms:macos_arm64" if attr.mac else "@platforms//host",
    }
    return settings

_optimised = transition(
    implementation = _optimised_impl,
    inputs = [],
    outputs = [
        "//command_line_option:compilation_mode",
        "//command_line_option:platforms",
    ],
)

def _program_impl(ctx):
    program = ctx.attr.program[0][DefaultInfo].files_to_run.executable
    return [DefaultInfo(files = depset([program]))]

shipped = rule(
    implementation = _program_impl,
    doc = """A program as an archive ships it: built with -c opt, as
    /bench?opt times the page (README, "Performance"), for this machine
    or, with `mac`, for the user's Mac, Apple silicon
    (//platforms:macos_arm64). Only the program: its data stays in the
    build's own configuration, built once.""",
    attrs = {
        "program": attr.label(mandatory = True, executable = True, cfg = _optimised),
        "mac": attr.bool(default = False),
    },
)

def _native_layout_impl(ctx):
    top = ctx.attr.top
    entries = []
    srcs = []

    def put(path, file):
        entries.append({"path": top + "/" + path, "src": file.path, "short": file.short_path})
        srcs.append(file)

    put("flightsim-native", ctx.file.program)
    put("README.txt", ctx.file.readme)

    # The site, as the program's runfiles lay it out under `bazel run`:
    # its root at site/_main, where the program looks beside itself.
    site = depset(transitive = [
        depset(transitive = [data[DefaultInfo].files, data[DefaultInfo].data_runfiles.files])
        for data in ctx.attr.site
    ])
    for file in site.to_list():
        short = file.short_path
        put("site/" + (short[3:] if short.startswith("../") else "_main/" + short), file)
    manifest = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(manifest, json.encode_indent({"files": entries, "libs": []}, indent = " "))
    files = depset(srcs)
    return [
        DefaultInfo(files = depset([manifest]), runfiles = ctx.runfiles(files = [manifest], transitive_files = files)),
        DeckLayoutInfo(manifest = manifest, files = files),
    ]

native_layout = rule(
    implementation = _native_layout_impl,
    doc = "Where each file of a native program's archive goes: the program, its README and its site, in `top`.",
    attrs = {
        "top": attr.string(mandatory = True),
        "program": attr.label(mandatory = True, allow_single_file = True),
        "site": attr.label_list(mandatory = True, allow_files = True, doc = "What the site is made of: the program's data."),
        "readme": attr.label(mandatory = True, allow_single_file = True),
    },
)

def _with_site_impl(ctx):
    executable = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = executable, target_file = ctx.executable.program, is_executable = True)
    runfiles = ctx.runfiles(files = [executable, ctx.executable.program]).merge(ctx.attr.program[DefaultInfo].default_runfiles)
    for data in ctx.attr.data:
        runfiles = runfiles.merge(ctx.runfiles(transitive_files = data[DefaultInfo].files)).merge(data[DefaultInfo].data_runfiles)
    return [DefaultInfo(executable = executable, runfiles = runfiles)]

with_site = rule(
    implementation = _with_site_impl,
    executable = True,
    doc = """The program with the site as its runfiles: what `bazel run`
    starts, the tests run and the archives lay out. The program itself
    has no data, so that it is built for the Mac alone (`for_mac`).""",
    attrs = {
        "program": attr.label(mandatory = True, executable = True, cfg = "target"),
        "data": attr.label_list(allow_files = True),
    },
)

def _runtime_library_impl(ctx):
    ctx.actions.symlink(output = ctx.outputs.out, target_file = ctx.file.src)
    return [DefaultInfo(files = depset([ctx.outputs.out]))]

runtime_library = rule(
    implementation = _runtime_library_impl,
    attrs = {
        "src": attr.label(allow_single_file = True, mandatory = True),
        "out": attr.output(mandatory = True),
    },
)
