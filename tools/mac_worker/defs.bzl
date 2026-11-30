"""What runs on the Mac worker, built here (README, "The Mac worker").

A test for the `mac` pool runs on the Mac, an Apple silicon machine with
macOS, so its program is built for `//platforms:macos_arm64` (rules_rust's
aarch64-apple-darwin toolchain, linked by zig) by a transition on that
program alone. What it reads (the page, its tiles) stays in this
machine's configuration: built for the Mac it would be built a second
time, the same bytes in another output directory.
"""

def _to_mac_impl(_settings, _attr):
    return {"//command_line_option:platforms": "//platforms:macos_arm64"}

to_mac = transition(
    implementation = _to_mac_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _mac_test_impl(ctx):
    test = ctx.attr.test[0]
    program = test[DefaultInfo].files_to_run.executable
    executable = ctx.actions.declare_file(ctx.label.name)
    if ctx.attr.apart_script:
        ctx.actions.write(output = executable, content = ctx.attr.apart_script.format(test = program.short_path), is_executable = True)
    else:
        ctx.actions.symlink(output = executable, target_file = program, is_executable = True)
    runfiles = ctx.runfiles(files = [executable, program]).merge(test[DefaultInfo].default_runfiles)
    for data in ctx.attr.programs + ctx.attr.data:
        runfiles = runfiles.merge(ctx.runfiles(transitive_files = data[DefaultInfo].files))
        runfiles = runfiles.merge(data[DefaultInfo].default_runfiles)
    env = dict(test[RunEnvironmentInfo].environment) if RunEnvironmentInfo in test else {}
    env.update({key: ctx.expand_location(value, ctx.attr.programs + ctx.attr.data) for key, value in ctx.attr.env.items()})
    env["FLIGHTSIM_POOL_WANTED"] = "mac"
    # What a Mac test prints (its GPU, the Mac's conditions) is what it is
    # for, passing or not; Rust's harness would hide it.
    env["RUST_TEST_NOCAPTURE"] = "1"
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        # Not sandboxed here, so that .bazelrc's gpu_worker strategies
        # send it to the remote executor; with --config=mac, the Mac.
        testing.ExecutionInfo({"requires-network": "", "no-sandbox": "1"}),
        RunEnvironmentInfo(environment = env),
    ]

mac_test = rule(
    implementation = _mac_test_impl,
    test = True,
    doc = """A test whose program, `test`, is built for the Mac and runs there.

`programs` are built for the Mac too, and `data` for this machine; both go
with it, and `env` may name them with $(rootpath)s. With `apart_script`,
the test is run through it (gallery/renderer.bzl, `apart`). Only with `--config=mac`, which sends the build's remote
work to the Mac: on any other worker it fails at once
(`browser::check_pool`, `FLIGHTSIM_POOL_WANTED`).""",
    attrs = {
        "test": attr.label(mandatory = True, executable = True, cfg = to_mac),
        "programs": attr.label_list(cfg = to_mac),
        "data": attr.label_list(allow_files = True),
        "apart_script": attr.string(doc = "A script to run the test through, `{test}` its program's runfiles path."),
        "env": attr.string_dict(),
        "_allowlist_function_transition": attr.label(default = "@bazel_tools//tools/allowlists/function_transition_allowlist"),
    },
)
