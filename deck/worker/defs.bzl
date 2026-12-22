"""Actions on the Steam Deck (README.md)."""

# What a rule with such an action gives as `exec_compatible_with`: Bazel
# then selects the platform //tools/buildbuddy:deck.
ON_DECK = ["//platforms:steam_deck"]

# In the worker's sandbox (worker.py).
_WHEN_IDLE = "/home/worker/bin/when_idle.py"

def run_on_deck(ctx, executable, arguments, outputs, inputs = [], env = {}, **kwargs):
    """Declares an action that runs on the Deck while nobody uses it.

    The command is killed when somebody uses the Deck, and starts again
    from the beginning later. Thus it must not read its own outputs.

    Args:
      ctx: the context of a rule with `exec_compatible_with = ON_DECK`.
      executable: the program, a File, or the path of a program of SteamOS.
      arguments: its arguments, a list of strings.
      outputs: the Files that it writes.
      inputs: the Files that it can read. A file is downloaded when the
        program first reads it.
      env: its environment.
      **kwargs: other arguments of `ctx.actions.run`, such as `mnemonic`.
    """
    program = executable if type(executable) == "string" else executable.path
    ctx.actions.run(
        executable = _WHEN_IDLE,
        arguments = ["--", program] + arguments,
        inputs = inputs,
        tools = [] if type(executable) == "string" else [executable],
        outputs = outputs,
        # The driver keeps its compiled shaders between actions.
        env = {"MESA_SHADER_CACHE_DIR": "/home/worker/shaders"} | env,
        **kwargs
    )

def _deck_hello_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    run_on_deck(
        ctx,
        executable = "/usr/bin/bash",
        arguments = ["-c", ctx.attr.command, "hello", out.path],
        outputs = [out],
        mnemonic = "DeckHello",
        progress_message = "Asking the Steam Deck for its GPU",
    )
    return [DefaultInfo(files = depset([out]))]

deck_hello = rule(
    implementation = _deck_hello_impl,
    doc = "A small action on the Deck, to see that the worker operates. `command` is a Bash script that writes the file `$1`.",
    attrs = {"command": attr.string(mandatory = True)},
    exec_compatible_with = ON_DECK,
)
