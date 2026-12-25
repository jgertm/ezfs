"""Blender as a target. What its repository says of itself is here and not
in a file that the rules load: a package that only names an aircraft would
otherwise fetch Blender, 378 MB, and fail on a system that has none."""

BlenderInfo = provider(
    doc = "A Blender release.",
    fields = {
        "executable": "The program, a File.",
        "root": "The directory of its repository, with a slash at its end.",
        "library_dir": "Below `root`, where the system libraries it needs are; empty for none.",
        "files": "All of it, a depset.",
    },
)

def _blender_program_impl(ctx):
    executable = ctx.file.executable
    return [
        DefaultInfo(files = depset(ctx.files.files)),
        BlenderInfo(
            executable = executable,
            root = executable.path[:-len(ctx.attr.executable.label.name)],
            library_dir = ctx.attr.library_dir,
            files = depset(ctx.files.files),
        ),
    ]

blender_program = rule(
    implementation = _blender_program_impl,
    doc = "The Blender of one repository: `repo.bzl`.",
    attrs = {
        "executable": attr.label(mandatory = True, allow_single_file = True),
        "files": attr.label_list(allow_files = True),
        "library_dir": attr.string(),
    },
)
