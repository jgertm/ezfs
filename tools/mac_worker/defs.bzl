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

# Runs the test and writes its XML itself: Bazel otherwise makes the XML
# in an action of its own, which went to the Mac too and waited there
# behind other checkouts' timings, seconds to minutes, to write a file
# (2026-11-30). Bazel 9 has no flag to keep it in the test's action; a
# test that writes $XML_OUTPUT_FILE has none made. Plain sh, which every
# Mac has.
_WITH_XML = """#!/bin/sh
./{inner} "$@"
code=$?
if [ -n "${{XML_OUTPUT_FILE:-}}" ]; then
  failures=0
  [ "$code" -eq 0 ] || failures=1
  printf '<?xml version="1.0" encoding="UTF-8"?>\\n<testsuites><testsuite name="%s" tests="1" failures="%s"><testcase name="%s"/></testsuite></testsuites>\\n' \\
    "$TEST_TARGET" "$failures" "$TEST_TARGET" > "$XML_OUTPUT_FILE"
fi
exit "$code"
"""

def _mac_test_impl(ctx):
    test = ctx.attr.test[0]
    program = test[DefaultInfo].files_to_run.executable
    executable = ctx.actions.declare_file(ctx.label.name)
    inner = ctx.actions.declare_file(ctx.label.name + ".inner")
    if ctx.attr.apart_script:
        ctx.actions.write(output = inner, content = ctx.attr.apart_script.format(test = program.short_path), is_executable = True)
    else:
        ctx.actions.symlink(output = inner, target_file = program, is_executable = True)
    ctx.actions.write(output = executable, content = _WITH_XML.format(inner = inner.short_path), is_executable = True)
    runfiles = ctx.runfiles(files = [executable, inner, program]).merge(test[DefaultInfo].default_runfiles)
    for program in ctx.attr.programs:
        runfiles = runfiles.merge(ctx.runfiles(transitive_files = program[DefaultInfo].files))
        runfiles = runfiles.merge(program[DefaultInfo].default_runfiles)
    # Data as a native rule takes it: its `data_runfiles`, not its default
    # runfiles. A filegroup that picks the index out of the terrain's
    # shipped tiles has every tile in its default runfiles: taken so, the
    # Mac was sent 56,127 tiles beside the tars that hold them, 72,185
    # files and 3.9 GB to materialise for each action (2026-11-30).
    for data in ctx.attr.data:
        runfiles = runfiles.merge(ctx.runfiles(transitive_files = data[DefaultInfo].files))
        runfiles = runfiles.merge(data[DefaultInfo].data_runfiles)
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
