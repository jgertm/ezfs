"""Rules of the native program (README, "Native")."""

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
