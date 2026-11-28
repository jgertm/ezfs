"""The page built with -c opt, beside the build's own: see //app:opt_page."""

def _opt_impl(_settings, _attr):
    return {"//command_line_option:compilation_mode": "opt"}

_opt = transition(
    implementation = _opt_impl,
    inputs = [],
    outputs = ["//command_line_option:compilation_mode"],
)

# The files of wasm-bindgen's output that the page loads. Its snippets
# directory is empty: the page has no JavaScript snippets.
_LOADED = ["app.js", "app_bg.wasm"]

def _optimised_impl(ctx):
    built = {f.basename: f for f in ctx.attr.page[0][DefaultInfo].files.to_list()}
    outputs = []
    for name in _LOADED:
        out = ctx.actions.declare_file("opt/" + name)
        ctx.actions.symlink(output = out, target_file = built[name])
        outputs.append(out)
    return [DefaultInfo(files = depset(outputs), runfiles = ctx.runfiles(files = outputs))]

optimised = rule(
    implementation = _optimised_impl,
    doc = "The wasm-bindgen output of `page`, built with -c opt, at opt/app.js and opt/app_bg.wasm.",
    attrs = {
        "page": attr.label(mandatory = True, cfg = _opt),
        "_allowlist_function_transition": attr.label(default = "@bazel_tools//tools/allowlists/function_transition_allowlist"),
    },
)
