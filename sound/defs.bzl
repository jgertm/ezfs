"""The synthesiser as a wasm module of its own for the page's AudioWorklet."""

def _wasm32_impl(_settings, _attr):
    return {"//command_line_option:platforms": str(Label("@rules_rust//rust/platform:wasm32"))}

_wasm32 = transition(
    implementation = _wasm32_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _wasm_module_impl(ctx):
    built = [f for f in ctx.attr.library[0][DefaultInfo].files.to_list() if f.extension == "wasm"]
    if len(built) != 1:
        fail("{} should build one .wasm, not {}".format(ctx.attr.library.label, built))
    out = ctx.actions.declare_file(ctx.attr.out)
    ctx.actions.symlink(output = out, target_file = built[0])
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles(files = [out]))]

wasm_module = rule(
    implementation = _wasm_module_impl,
    doc = "A rust_shared_library built for wasm32, at `out`: a module with no JavaScript glue.",
    attrs = {
        "library": attr.label(mandatory = True, cfg = _wasm32),
        "out": attr.string(mandatory = True),
        "_allowlist_function_transition": attr.label(default = "@bazel_tools//tools/allowlists/function_transition_allowlist"),
    },
)
