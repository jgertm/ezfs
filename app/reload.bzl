"""Whether the page is built with hot reload, and a server that is.

The page is built two ways. As it is shipped, and as the gallery and
the browser tests load it (`//server:packed`): its shaders compiled in,
with what the build prepared of them, and no naga. And with hot reload,
for the dev server: shaders, flight models and shapes fetched and
swapped in as they change, and naga to say what is wrong with a shader
just edited. `--//app:hot_reload` chooses; `hot_reloading` builds what
it is given with it on, whatever the command line says, so that
`//server` is the dev server by itself.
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

def _hot_reloading_impl(ctx):
    binary = ctx.attr.binary[0]
    executable = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = executable, target_file = ctx.executable.binary, is_executable = True)
    runfiles = ctx.runfiles(files = [executable]).merge(binary[DefaultInfo].default_runfiles)
    return [DefaultInfo(executable = executable, runfiles = runfiles)]

hot_reloading = rule(
    implementation = _hot_reloading_impl,
    doc = "A binary and everything it runs with, built with `--//app:hot_reload`.",
    attrs = {
        "binary": attr.label(mandatory = True, executable = True, cfg = _on),
        "_allowlist_function_transition": attr.label(default = "@bazel_tools//tools/allowlists/function_transition_allowlist"),
    },
    executable = True,
)
