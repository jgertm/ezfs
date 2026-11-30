"""Whether the page is built with hot reload, and a server that is.

The page is built two ways. As it is shipped, and as the gallery and
the browser tests load it (`//server:packed`): its shaders compiled in,
with what the build prepared of them, and no naga. And with hot reload,
for the dev server: shaders, flight models and shapes fetched and
swapped in as they change, and naga to say what is wrong with a shader
just edited. `--//app:hot_reload` chooses; `hot` builds the files it is given with
it on, whatever the command line says, so that `//server` is the dev
server by itself; `as_shipped` builds what it is given with it off, so
that the site's data is made once for both.
"""

def _flag_impl(_ctx):
    return []

hot_reload_flag = rule(
    implementation = _flag_impl,
    build_setting = config.bool(flag = True),
    doc = "Whether the page is built with hot reload.",
)

def _on_impl(_settings, _attr):
    return {"//app:hot_reload": True}

_on = transition(
    implementation = _on_impl,
    inputs = [],
    outputs = ["//app:hot_reload"],
)

def _hot_impl(ctx):
    files = depset(transitive = [src[DefaultInfo].files for src in ctx.attr.srcs])
    runfiles = ctx.runfiles(transitive_files = files)
    for src in ctx.attr.srcs:
        runfiles = runfiles.merge(src[DefaultInfo].default_runfiles)
    return [DefaultInfo(files = files, runfiles = runfiles)]

hot = rule(
    implementation = _hot_impl,
    doc = """The files it is given, built with `--//app:hot_reload`.

For the site the dev server serves. The server itself is not built
under the flag, nor is the site's data (`as_shipped`): a flag set on a
binary reaches every crate it links and every tool that makes its data,
and all of it would be built a second time.""",
    attrs = {
        "srcs": attr.label_list(mandatory = True, cfg = _on),
        "_allowlist_function_transition": attr.label(default = "@bazel_tools//tools/allowlists/function_transition_allowlist"),
    },
)

def _off_impl(_settings, _attr):
    return {"//app:hot_reload": False}

_off = transition(
    implementation = _off_impl,
    inputs = [],
    outputs = ["//app:hot_reload"],
)

def _as_shipped_impl(ctx):
    src = ctx.attr.src[0]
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

as_shipped = rule(
    implementation = _as_shipped_impl,
    doc = """What it is given, built without `--//app:hot_reload` whoever asks.

Only the page reads that flag, but a flag set on the dev server reaches
everything the server is given, and what is built under another flag is
built again: the terrain, the roads, the bridges and the buildings were
each made twice, once for `//server` and once for `//server:packed`,
tools and all. The site's data goes through this, so that it is made
once and the two servers differ in the page alone.""",
    attrs = {
        "src": attr.label(mandatory = True, cfg = _off),
        "_allowlist_function_transition": attr.label(default = "@bazel_tools//tools/allowlists/function_transition_allowlist"),
    },
)
