"""The files of a target of the site's data, without its runfiles."""

def _files_impl(ctx):
    src = ctx.attr.src
    providers = [DefaultInfo(
        files = src[DefaultInfo].files,
        # No runfiles of its own: whoever takes it as data has its files,
        # and a filegroup that picks one of its output groups (the
        # terrain's or the roads' index, //web:packed_site) has that group
        # alone. With its files as runfiles too, every block of tiles
        # went into every action that served the packed site, 56,127
        # files beside the tars that serve them, on the GPU workers and
        # the Mac (2026-11-30).
        runfiles = ctx.runfiles(),
    )]
    if OutputGroupInfo in src:
        providers.append(src[OutputGroupInfo])
    return providers

files = rule(
    implementation = _files_impl,
    doc = "The files and output groups of `src`, without its runfiles.",
    attrs = {"src": attr.label(mandatory = True)},
)
