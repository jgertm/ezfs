"""Actions on the Mac (README.md)."""

# What a rule with such an action gives as `exec_compatible_with`: Bazel
# then selects the platform //tools/buildbuddy:mac.
ON_MAC = ["//platforms:m1_pro_mac"]

# Where install.py puts the worker.
_ROOT = "/Users/Shared/ezfs-worker"

def run_on_mac(ctx, executable, arguments, outputs, inputs = [], **kwargs):
    """Declares an action that runs on the Mac while nobody uses it.

    The command is killed when somebody uses the Mac, and starts again from
    the beginning later. Thus it must not read its own outputs. The Mac has
    no other action at the same time.

    Args:
      ctx: the context of a rule with `exec_compatible_with = ON_MAC`.
      executable: the program, a File or a FilesToRunProvider, built for
        //platforms:macos_arm64, or the path of a program of macOS.
      arguments: its arguments, a list of strings.
      outputs: the Files that it writes.
      inputs: the Files that it can read.
      **kwargs: other arguments of `ctx.actions.run`, such as `mnemonic`.
    """
    of_system = type(executable) == "string"
    program = executable if of_system else getattr(executable, "executable", executable).path
    ctx.actions.run(
        executable = _ROOT + "/bin/when_idle.py",
        # The Mac does not go to sleep while the command runs.
        arguments = ["--state=" + _ROOT + "/state/state", "--", "/usr/bin/caffeinate", "-i", program] + arguments,
        inputs = inputs,
        tools = [] if of_system else [executable],
        outputs = outputs,
        **kwargs
    )

def _mac_hello_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    run_on_mac(
        ctx,
        executable = "/bin/bash",
        arguments = ["-c", ctx.attr.command, "hello", out.path],
        outputs = [out],
        mnemonic = "MacHello",
        progress_message = "Asking the Mac for its GPU",
    )
    return [DefaultInfo(files = depset([out]))]

mac_hello = rule(
    implementation = _mac_hello_impl,
    doc = "A small action on the Mac, to see that the worker operates. `command` is a Bash script that writes the file `$1`.",
    attrs = {"command": attr.string(mandatory = True)},
    exec_compatible_with = ON_MAC,
)
