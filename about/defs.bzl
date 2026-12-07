"""Where the project's source and issues are: the one place that names
the repository. The About page says it (about/BUILD.bazel)."""

REPOSITORY = "https://github.com/jgertm/ezfs"

def _page_impl(ctx):
    out = ctx.actions.declare_file("index.html")
    ctx.actions.expand_template(template = ctx.file.src, output = out, substitutions = {"{{REPOSITORY}}": REPOSITORY})
    return [DefaultInfo(files = depset([out]))]

page = rule(
    implementation = _page_impl,
    doc = "The About page, the repository's address filled in: index.html.",
    attrs = {"src": attr.label(mandatory = True, allow_single_file = True)},
)
