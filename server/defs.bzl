"""Packs of site files: see server/src/pack.rs."""

def _line(file):
    return file.short_path + "\t" + file.path

def _site_pack_impl(ctx):
    packs = [ctx.actions.declare_file("%s.%d.pack" % (ctx.label.name, n)) for n in range(ctx.attr.parts)]
    indexes = [ctx.actions.declare_file("%s.%d.pack.json" % (ctx.label.name, n)) for n in range(ctx.attr.parts)]
    files = ctx.actions.args()
    files.set_param_file_format("multiline")
    files.add_all(ctx.files.srcs, map_each = _line)
    listed = ctx.actions.declare_file(ctx.label.name + ".files")
    ctx.actions.write(listed, files)
    args = ctx.actions.args()
    args.add("--files", listed)
    args.add_all(packs, before_each = "--pack")
    args.add_all(indexes, before_each = "--index")
    ctx.actions.run(
        executable = ctx.executable._pack,
        arguments = [args],
        inputs = [listed] + ctx.files.srcs,
        outputs = packs + indexes,
        mnemonic = "SitePack",
        progress_message = "Packing %{label}",
    )
    return [
        DefaultInfo(files = depset(packs + indexes)),
        OutputGroupInfo(indexes = depset(indexes)),
    ]

site_pack = rule(
    implementation = _site_pack_impl,
    doc = """Packs `srcs` into `parts` packs, each with its index, which
    the server serves the files from at their workspace paths. The
    output group `indexes` is the indexes alone.""",
    attrs = {
        "srcs": attr.label_list(allow_files = True, mandatory = True),
        "parts": attr.int(default = 8),
        "_pack": attr.label(default = "//server:pack", executable = True, cfg = "exec"),
    },
)
