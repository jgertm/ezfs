"""The Steam Deck bundle: what goes where in it, and the tar of it.

README, "Steam Deck"; the layout is in deck/src/launcher.rs.
"""

TOP = "flightsim-deck"

DeckLayoutInfo = provider(
    doc = "A bundle's manifest, and every file it names.",
    fields = {
        "manifest": "the JSON manifest deck/src/pack.rs reads",
        "files": "a depset of every file the manifest names",
    },
)

def _in_repo(file):
    """A file's path in its repository."""
    short = file.short_path
    if short.startswith("../"):
        return short.split("/", 2)[2]
    return short

def _deck_layout_impl(ctx):
    entries = []
    srcs = []

    def put(path, file):
        entries.append({"path": TOP + "/" + path, "src": file.path, "short": file.short_path})
        srcs.append(file)

    launcher = ctx.attr.launcher[DefaultInfo].files_to_run.executable
    put("flightsim", launcher)
    put("README.txt", ctx.file.readme)

    # The server, and its runfiles as `bazel run` lays them out, the
    # server's root at site/_main.
    server = ctx.attr.server[DefaultInfo]
    executable = server.files_to_run.executable
    put("server/flightsim-server", executable)
    for file in server.default_runfiles.files.to_list():
        if file == executable:
            continue
        short = file.short_path
        put("site/" + (short[3:] if short.startswith("../") else "_main/" + short), file)

    for file in ctx.files.chrome:
        put("chrome/" + _in_repo(file), file)

    # Only the libraries themselves, not what Debian keeps in
    # directories beside them; deck/src/pack.rs names each by its soname.
    libs = [
        file
        for file in ctx.files.libs
        if file.dirname.endswith("/x86_64-linux-gnu") and ".so" in file.basename
    ]
    srcs.extend(libs)

    manifest = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(manifest, json.encode_indent({"files": entries, "libs": [file.path for file in libs]}, indent = " "))
    files = depset(srcs)
    return [
        DefaultInfo(files = depset([manifest]), runfiles = ctx.runfiles(files = [manifest], transitive_files = files)),
        DeckLayoutInfo(manifest = manifest, files = files),
    ]

deck_layout = rule(
    implementation = _deck_layout_impl,
    doc = "Where each file of the bundle goes: a manifest, with the files as runfiles.",
    attrs = {
        "launcher": attr.label(mandatory = True, executable = True, cfg = "target"),
        "server": attr.label(mandatory = True, executable = True, cfg = "target"),
        "readme": attr.label(mandatory = True, allow_single_file = True),
        "chrome": attr.label_list(allow_files = True, doc = "Chrome's files, at chrome/ as in their repository."),
        "libs": attr.label_list(allow_files = True, doc = "Debian's unpacked packages: their shared libraries go to lib/."),
    },
)

def _deck_tar_impl(ctx):
    layout = ctx.attr.layout[DeckLayoutInfo]
    out = ctx.actions.declare_file(ctx.label.name + ".tar")
    ctx.actions.run(
        executable = ctx.executable._pack,
        arguments = ["--manifest", layout.manifest.path, "--out", out.path],
        inputs = depset([layout.manifest], transitive = [layout.files]),
        outputs = [out],
        mnemonic = "DeckTar",
        progress_message = "Packing the Steam Deck bundle %{output}",
        # A tar of the whole site, gigabytes: kept in this output base
        # only: neither sent to a worker nor put in the disk cache.
        execution_requirements = {"no-remote": "1"},
    )
    return [DefaultInfo(files = depset([out]))]

deck_tar = rule(
    implementation = _deck_tar_impl,
    doc = "The bundle as one plain tar, everything in flightsim-deck/.",
    attrs = {
        "layout": attr.label(mandatory = True, providers = [DeckLayoutInfo]),
        "_pack": attr.label(default = "//deck:pack", executable = True, cfg = "exec"),
    },
)
