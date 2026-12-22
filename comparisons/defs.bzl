"""Comparisons: what a build makes for people to compare with main (README.md)."""

load("//deck/worker:defs.bzl", "ON_DECK", "run_on_deck")

# The tags of a target whose files are compared. `comparison` is how the
# target is found; `manual` keeps it out of `bazel test //...`.
COMPARISON = ["comparison", "manual"]

# Who must see such a target: its report, in //comparisons/main.
VISIBLE = ["//comparisons:__subpackages__"]

def _opt_impl(_settings, _attr):
    return {"//command_line_option:compilation_mode": "opt"}

_opt = transition(
    implementation = _opt_impl,
    inputs = [],
    outputs = ["//command_line_option:compilation_mode"],
)

def _drawer_impl(ctx):
    executable = ctx.actions.declare_file(ctx.label.name)
    program = ctx.executable.program
    ctx.actions.symlink(output = executable, target_file = program, is_executable = True)
    runfiles = ctx.runfiles(files = [program, ctx.file.tars], transitive_files = depset(transitive = [
        data[DefaultInfo].files
        for data in ctx.attr.site
    ]))
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        DrawerInfo(tars = ctx.file.tars.short_path),
    ]

DrawerInfo = provider(doc = "What draws pictures.", fields = {"tars": "The path of the index of the site's tars, from the site's root."})

drawer = rule(
    implementation = _drawer_impl,
    executable = True,
    doc = "The program that draws, built with -c opt, with the site's data as its runfiles.",
    attrs = {
        "program": attr.label(mandatory = True, executable = True, cfg = _opt),
        "site": attr.label_list(mandatory = True, allow_files = True),
        "tars": attr.label(mandatory = True, allow_single_file = True, doc = "The index of the site's tars."),
    },
)

def _picture_impl(ctx):
    drawer = ctx.attr._drawer[DefaultInfo].files_to_run
    program = drawer.executable
    out = ctx.outputs.out
    action = ctx.actions.args()
    action.add("--query", ctx.attr.query)
    action.add("--width", ctx.attr.width)
    action.add("--height", ctx.attr.height)
    action.add("--out", out)
    run_on_deck(
        ctx,
        executable = drawer,
        arguments = [
            "--site=%s.runfiles/%s" % (program.path, ctx.workspace_name),
            "--tars=" + ctx.attr._drawer[DrawerInfo].tars,
            "--share=" + (ctx.attr.aircraft or "default"),
        ],
        action = action,
        outputs = [out],
        mnemonic = "ComparisonPicture",
        progress_message = "Drawing %{output}",
    )
    return [DefaultInfo(files = depset([out]))]

_picture = rule(
    implementation = _picture_impl,
    doc = "One picture, drawn on the Deck by one action.",
    attrs = {
        "query": attr.string(mandatory = True),
        "aircraft": attr.string(doc = "The simulator draws one aircraft: each has its own server."),
        "width": attr.int(mandatory = True),
        "height": attr.int(mandatory = True),
        "out": attr.output(mandatory = True),
        "_drawer": attr.label(default = "//comparisons:drawer", executable = True, cfg = "target"),
    },
    exec_compatible_with = ON_DECK,
)

def picture(query, width, height, aircraft = None):
    """Describes a picture, for `picture_comparison`.

    Args:
      query: the scene as a page's address has it (app/src/start.rs).
      width: pixels.
      height: pixels.
      aircraft: the aircraft's id if the query has one.
    """
    return struct(query = query, width = width, height = height, aircraft = aircraft)

def picture_comparison(name, pictures, visibility = VISIBLE, **kwargs):
    """A comparison of pictures: `:<name>`, with the files `<name>/<picture>.png`.

    Args:
      name: the comparison's name, the title of its report.
      pictures: {name: picture(...)}. Each is one action.
      visibility: of the targets.
      **kwargs: other arguments of the targets.
    """
    for key, p in pictures.items():
        _picture(
            name = "%s_%s" % (name, key),
            query = p.query,
            width = p.width,
            height = p.height,
            aircraft = p.aircraft,
            out = "%s/%s.png" % (name, key),
            tags = ["manual"],
            visibility = visibility,
            **kwargs
        )
    native.filegroup(
        name = name,
        srcs = ["%s_%s" % (name, key) for key in pictures],
        tags = COMPARISON,
        visibility = visibility,
        **kwargs
    )

def _report_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    of_main = "%s/%s/" % (ctx.label.package, ctx.label.name)
    args = ctx.actions.args()
    for file in ctx.files.before:
        args.add("--before", file, format = file.short_path.removeprefix(of_main).replace("%", "%%") + "=%s")
    for file in ctx.files.after:
        args.add("--after", file, format = file.short_path.replace("%", "%%") + "=%s")
    args.add("--out", out)
    ctx.actions.run(
        executable = ctx.executable._reporter,
        arguments = [args],
        inputs = ctx.files.before + ctx.files.after,
        outputs = [out],
        mnemonic = "ComparisonReport",
        progress_message = "Comparing the files of %{label} with those of main",
    )
    return [DefaultInfo(files = depset([out]))]

report = rule(
    implementation = _report_impl,
    doc = "What changed between two sets of files: the JSON file of src/report.rs.",
    attrs = {
        "before": attr.label_list(allow_files = True, doc = "The files of main, in <name>/ with the paths they have in bazel-bin."),
        "after": attr.label(allow_files = True, doc = "The files of the change."),
        "_reporter": attr.label(default = "//comparisons:reporter", executable = True, cfg = "exec"),
    },
)
