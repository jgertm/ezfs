"""The playable aircraft as they stand parked: README.md."""

ParkedShapeInfo = provider(
    doc = "A parked shape.",
    fields = {"levels": "The directory of its meshes, which the page is served.", "size": "What a stand needs to know of it."},
)

def shape_args(args, shapes):
    """Gives a tool its `--shape` flags, and returns the files that they name."""
    files = []
    for shape in shapes:
        info = shape[ParkedShapeInfo]
        args.add("--shape", "%s=%s" % (info.levels.short_path, info.levels.path))
        files += [info.levels, info.size]
    return files

def _impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    size = ctx.actions.declare_file(ctx.label.name + ".size.json")
    args = ctx.actions.args()
    args.add("--model", ctx.file.model)
    args.add("--out", out.path)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = [ctx.file.model],
        outputs = [out, size],
        mnemonic = "ParkedShape",
        progress_message = "Shaping the parked %{label}",
    )
    return [DefaultInfo(files = depset([out])), ParkedShapeInfo(levels = out, size = size)]

parked_shape = rule(
    implementation = _impl,
    doc = "A playable aircraft's shape for a stand, at each level of detail: a directory called as the aircraft.",
    attrs = {
        "model": attr.label(mandatory = True, allow_single_file = [".glb"], doc = "The playable model."),
        "_tool": attr.label(default = "//landmark/parked:shape", executable = True, cfg = "exec"),
    },
)
