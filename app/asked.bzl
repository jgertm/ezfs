"""The addresses the simulator asks its site for (headless/asked.rs)."""

def _asked_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    program = ctx.executable.program

    # In the program's runfiles, as a headless test runs in its own: the
    # site is there, and the sound's library beside it.
    ctx.actions.run_shell(
        outputs = [out],
        tools = [ctx.attr.program[DefaultInfo].files_to_run],
        command = "out=$PWD/{out} && cd {program}.runfiles/_main && LD_LIBRARY_PATH={libraries} ./{short} --out $out".format(
            out = out.path,
            program = program.path,
            short = program.short_path,
            libraries = "../chrome++debian_libs+chrome_libs/usr/lib/x86_64-linux-gnu",
        ),
        mnemonic = "Asked",
        progress_message = "Flying %{label} to list what the page asks for",
        execution_requirements = {"cpu:4": ""},
    )
    return [DefaultInfo(files = depset([out]))]

asked = rule(
    implementation = _asked_impl,
    attrs = {
        # Built as the site's tests are, not as a tool: a tool's site
        # would be every file of data made a second time.
        "program": attr.label(mandatory = True, executable = True, cfg = "target"),
    },
    doc = "Writes <name>.txt: every address `program` asks its site for, a line each.",
)
