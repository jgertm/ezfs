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
        if name.endswith(".wasm"):
            # Binaryen's wasm-opt at -O2, pinned in
            # third_party/multitool: 26 % less wasm to compile on a phone
            # (6.28 to 4.65 MB as stored, 2 % less on the wire), for 15 s
            # of the build (deploy/README.md, "Compression and caching").
            # The features are those Rust's wasm32 target enables.
            ctx.actions.run(
                executable = ctx.executable._wasm_opt,
                arguments = [
                    "-O2",
                    "--enable-bulk-memory",
                    "--enable-nontrapping-float-to-int",
                    "--enable-sign-ext",
                    "--enable-mutable-globals",
                    "--enable-reference-types",
                    "--enable-multivalue",
                    built[name].path,
                    "-o",
                    out.path,
                ],
                inputs = [built[name]],
                outputs = [out],
                mnemonic = "WasmOpt",
                progress_message = "Optimising the page's wasm with wasm-opt -O2",
            )
        else:
            ctx.actions.symlink(output = out, target_file = built[name])
        outputs.append(out)
    return [DefaultInfo(files = depset(outputs), runfiles = ctx.runfiles(files = outputs))]

optimised = rule(
    implementation = _optimised_impl,
    doc = "The wasm-bindgen output of `page`, built with -c opt, at opt/app.js and opt/app_bg.wasm, the wasm through wasm-opt -O2.",
    attrs = {
        "page": attr.label(mandatory = True, cfg = _opt),
        "_allowlist_function_transition": attr.label(default = "@bazel_tools//tools/allowlists/function_transition_allowlist"),
        "_wasm_opt": attr.label(default = "@multitool//tools/wasm-opt", executable = True, cfg = "exec"),
    },
)
