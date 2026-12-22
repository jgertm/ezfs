"""Actions on the Steam Deck (README.md)."""

# What a rule with such an action gives as `exec_compatible_with`: Bazel
# then selects the platform //tools/buildbuddy:deck.
ON_DECK = ["//platforms:steam_deck"]

# The same for an action that measures time: no other action runs on the
# Deck at the same time (//tools/buildbuddy:deck_alone).
ON_DECK_ALONE = ["//platforms:steam_deck_alone"]

# In the worker's sandbox (worker.py).
_WHEN_IDLE = "/home/worker/bin/when_idle.py"

def run_on_deck(ctx, executable, arguments, outputs, action = None, inputs = [], env = {}, **kwargs):
    """Declares an action that runs on the Deck while nobody uses it.

    The command is killed when somebody uses the Deck, and starts again
    from the beginning later. Thus it must not read its own outputs.

    Args:
      ctx: the context of a rule with `exec_compatible_with = ON_DECK` or
        `ON_DECK_ALONE`.
      executable: the program, a File or a FilesToRunProvider, or the path
        of a program of SteamOS.
      arguments: its arguments, a list of strings.
      outputs: the Files that it writes.
      action: for a program that is a server, the `ctx.actions.args()` of
        this action. Actions with the same `arguments` then share one
        server, which gets these as a line of JSON (when_idle.py). It
        has no `inputs`: what the server reads is in its runfiles.
      inputs: the Files that it can read. A file is downloaded when the
        program first reads it.
      env: its environment.
      **kwargs: other arguments of `ctx.actions.run`, such as `mnemonic`.
    """
    of_system = type(executable) == "string"
    program = executable if of_system else getattr(executable, "executable", executable).path
    arguments = ["--", program] + arguments
    if action:
        if inputs:
            fail("the inputs of a server come with its executable: a new input then gets a new server")

        # A persistent worker gets the arguments in a file. Bazel gives it
        # a key made of the executable's content, runfiles and `arguments`
        # (`--experimental_remote_mark_tool_inputs`, .bazelrc). Without the
        # key BuildBuddy starts no worker, and the action fails.
        action.use_param_file("@%s", use_always = True)
        action.set_param_file_format("multiline")
        arguments = arguments + [action]
    ctx.actions.run(
        executable = _WHEN_IDLE,
        arguments = arguments,
        inputs = inputs,
        tools = [] if of_system else [executable],
        outputs = outputs,
        execution_requirements = {"supports-workers": "1", "requires-worker-protocol": "json"} if action else {},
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
