"""The Steam Deck bundle: what goes where in it, and the tar of it.

README, "Steam Deck"; the layout is in deck/src/launcher.rs.
"""

TOP = "ezfs-deck"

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
    put("ezfs", launcher)
    put("README.txt", ctx.file.readme)

    # The server, and its runfiles as `bazel run` lays them out, the
    # server's root at site/_main.
    server = ctx.attr.server[DefaultInfo]
    executable = server.files_to_run.executable
    put("server/ezfs-server", executable)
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
    doc = "The bundle as one plain tar, everything in ezfs-deck/.",
    attrs = {
        "layout": attr.label(mandatory = True, providers = [DeckLayoutInfo]),
        "_pack": attr.label(default = "//deck:pack", executable = True, cfg = "exec"),
    },
)

def _deck_download_impl(ctx):
    layout = ctx.attr.layout[DeckLayoutInfo]
    out = ctx.actions.declare_directory(ctx.label.name)
    args = ctx.actions.args()
    args.add("--layout", layout.manifest)
    inputs = [layout.manifest]
    for target, directory in ctx.attr.adds.items():
        for file in target.files.to_list():
            args.add("--add", "%s%s=%s" % (directory, file.basename, file.path))
            inputs.append(file)
    for file in ctx.files.site:
        args.add("--site", "%s=%s" % (file.basename, file.path))
        inputs.append(file)
    args.add("--installer", ctx.file.installer.basename)
    args.add("--data-origin", ctx.attr.data_origin)
    args.add_all(ctx.attr.exclude, before_each = "--exclude")
    for flag, value in [("--chunk-bytes", ctx.attr.chunk_bytes), ("--big-bytes", ctx.attr.big_bytes), ("--group-bytes", ctx.attr.group_bytes)]:
        if value:
            args.add(flag, str(value))
    args.add("--out", out.path)
    ctx.actions.run(
        executable = ctx.executable._parts,
        arguments = [args],
        inputs = depset(inputs, transitive = [layout.files]),
        outputs = [out],
        mnemonic = "DeckDownload",
        progress_message = "Packing the Steam Deck download %{output}",
        # Gigabytes, as the tar's: kept in this output base only.
        execution_requirements = {"no-remote": "1", "no-remote-cache": "1"},
        # On every core (laps::parallel).
        resource_set = _cores,
    )
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles(files = [out]))]

def _cores(_os, _inputs):
    return {"cpu": 8}

deck_download = rule(
    implementation = _deck_download_impl,
    doc = """The Deck's download (deck/src/parts.rs): `<name>/site/`, the
    page, the installer and manifest.json, served at the site's `deck/`;
    `<name>/objects/deck/`, the chunks, objects of the data bucket by
    digest.""",
    attrs = {
        "layout": attr.label(mandatory = True, providers = [DeckLayoutInfo], doc = "The native program's archive: native_layout."),
        "adds": attr.label_keyed_string_dict(allow_files = True, doc = "More files for the archive: each file of the label in the directory named, as `steam/`."),
        "site": attr.label_list(allow_files = True, mandatory = True, doc = "The site's files of the download: the page, the installer and what downloads it."),
        "installer": attr.label(allow_single_file = True, mandatory = True, doc = "The installer, one of `site`."),
        "data_origin": attr.string(mandatory = True),
        "exclude": attr.string_list(doc = "Paths under the archive's top left out of the download."),
        "chunk_bytes": attr.int(doc = "parts.rs's --chunk-bytes; its default without"),
        "big_bytes": attr.int(),
        "group_bytes": attr.int(),
        "_parts": attr.label(default = "//deck:parts", executable = True, cfg = "exec"),
    },
)
