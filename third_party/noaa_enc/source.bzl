"""Pin an excerpt of a chart whose publisher replaces its download weekly."""

def _chart_excerpt(ctx):
    path = ctx.path(ctx.attr.source)
    ctx.watch(path)
    ctx.download("file://" + str(path), output = "fenders.json", sha256 = ctx.attr.sha256)
    ctx.file("BUILD.bazel", 'exports_files(["fenders.json"])')

chart_excerpt = repository_rule(
    implementation = _chart_excerpt,
    attrs = {
        "source": attr.label(mandatory = True),
        "sha256": attr.string(mandatory = True),
    },
)
