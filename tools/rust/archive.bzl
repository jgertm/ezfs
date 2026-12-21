"""A Rust library under the name of a C archive, `lib<name>.a`."""

def _archive_impl(ctx):
    out = ctx.actions.declare_file("lib{}.a".format(ctx.label.name))
    ctx.actions.symlink(output = out, target_file = ctx.file.library)
    return [DefaultInfo(files = depset([out]))]

archive = rule(
    implementation = _archive_impl,
    attrs = {"library": attr.label(allow_single_file = True, mandatory = True)},
)
