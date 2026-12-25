"""Comparisons: what a build makes for people to compare with main (README.md)."""

load("@rules_python//python:defs.bzl", "py_test")
load("//deck/worker:defs.bzl", "ON_DECK", "ON_DECK_ALONE", "run_on_deck")
load("//mac/worker:defs.bzl", "ON_MAC", "run_on_mac")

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

def _opt_mac_impl(_settings, _attr):
    return {
        "//command_line_option:compilation_mode": "opt",
        "//command_line_option:platforms": "//platforms:macos_arm64",
    }

_opt_mac = transition(
    implementation = _opt_mac_impl,
    inputs = [],
    outputs = [
        "//command_line_option:compilation_mode",
        "//command_line_option:platforms",
    ],
)

def _optimised_impl(ctx):
    executable = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = executable, target_file = ctx.executable.program, is_executable = True)
    return [DefaultInfo(executable = executable)]

optimised = rule(
    implementation = _optimised_impl,
    executable = True,
    doc = "A program built with -c opt, as a drawer has it.",
    attrs = {"program": attr.label(mandatory = True, executable = True, cfg = _opt)},
)

# The same for the Mac.
optimised_for_mac = rule(
    implementation = _optimised_impl,
    executable = True,
    doc = "A program built with -c opt for the Mac.",
    attrs = {"program": attr.label(mandatory = True, executable = True, cfg = _opt_mac)},
)

DrawerInfo = provider(doc = "What draws pictures.", fields = {
    "tars": "The path of the index of the site's tars, from the site's root.",
    "manifest": "The path of the list of aircraft, from the site's root.",
})

def _drawer_impl(ctx):
    executable = ctx.actions.declare_file(ctx.label.name)
    program = ctx.executable.program or ctx.executable._draw
    ctx.actions.symlink(output = executable, target_file = program, is_executable = True)
    runfiles = ctx.runfiles(files = [program, ctx.file._tars, ctx.file.manifest], transitive_files = depset(transitive = [
        ctx.attr._world[DefaultInfo].files,
        depset(ctx.files.data),
        depset(ctx.files.shaders),
        ctx.attr.aircraft[DefaultInfo].files,
    ]), symlinks = {"credits/credits.json": ctx.file.credits} if ctx.file.credits else {})
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        DrawerInfo(tars = ctx.file._tars.short_path, manifest = ctx.file.manifest.short_path),
    ]

drawer = rule(
    implementation = _drawer_impl,
    executable = True,
    doc = """The program that draws, built with -c opt, with the data of the world and of one aircraft as its runfiles.

    A picture is drawn again when anything here changes. Thus a drawer has one aircraft, and no list of the others.""",
    attrs = {
        "aircraft": attr.label(mandatory = True, allow_files = True, doc = "The files of the aircraft that `manifest` names."),
        "credits": attr.label(allow_single_file = True, doc = "The credits, for a program that reads them: not those of the site, which change with each crate."),
        "data": attr.label_list(allow_files = True, doc = "Other files of the site that the program reads."),
        "manifest": attr.label(mandatory = True, allow_single_file = True, doc = "The list of aircraft, with one (app/src/assets.rs)."),
        "program": attr.label(executable = True, cfg = _opt, doc = "What draws, if not //comparisons:draw."),
        "shaders": attr.label_list(default = ["//render:prepared", "//render:wgsl"], allow_files = True, doc = "What the program draws with. Empty for one that has its own, as the game."),
        "_draw": attr.label(default = "//comparisons:draw", executable = True, cfg = _opt),
        "_tars": attr.label(default = "//web:terrain_tars_index", allow_single_file = True),
        "_world": attr.label(default = "//web:world_data"),
    },
)

def drawer_inputs_test(name, drawer, aircraft = None):
    """Tests that a drawer reads no aircraft but its own (inputs_test.py).

    Args:
      name: the test's name.
      drawer: the full label of the drawer, a string.
      aircraft: the id of its aircraft, or None.
    """
    native.genquery(
        name = name + "_labels",
        # But for what a parked shape is made from (landmark/parked): that
        # shape stays the same unless the outside of the aircraft changes, and
        # then every picture with a parked one does.
        expression = "let all = deps(%s) in filter('^//assets/aircraft/', $all except deps(kind('^parked_shape rule', $all)))" % drawer,
        scope = [drawer],
        tags = ["manual"],
    )
    py_test(
        name = name,
        size = "small",
        srcs = [Label("//comparisons:inputs_test.py")],
        main = Label("//comparisons:inputs_test.py"),
        args = ["--labels=$(rootpath :%s_labels)" % name] + (["--aircraft=" + aircraft] if aircraft else []),
        data = [":%s_labels" % name],
        legacy_create_init = 0,
    )

def _picture_impl(ctx):
    drawer = ctx.attr.drawer[DefaultInfo].files_to_run
    info = ctx.attr.drawer[DrawerInfo]
    program = drawer.executable
    out = ctx.outputs.out
    action = ctx.actions.args()
    action.add("--query", "%s&manifest=%s" % (ctx.attr.query, info.manifest))
    action.add("--width", ctx.attr.width)
    action.add("--height", ctx.attr.height)
    action.add("--out", out)
    run_on_deck(
        ctx,
        executable = drawer,
        arguments = [
            "--site=%s.runfiles/%s" % (program.path, ctx.workspace_name),
            "--tars=" + info.tars,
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
        "drawer": attr.label(mandatory = True, executable = True, cfg = "target", doc = "The simulator draws one aircraft: each has its own server."),
        "width": attr.int(mandatory = True),
        "height": attr.int(mandatory = True),
        "out": attr.output(mandatory = True),
    },
    exec_compatible_with = ON_DECK,
)

def picture(query, width, height, aircraft = None):
    """Describes a picture, for `picture_comparison`.

    Args:
      query: the scene as a page's address has it (app/src/start.rs).
      width: pixels.
      height: pixels.
      aircraft: the id of the aircraft that the picture shows, or None:
        a stand-in then has the pilot's eyes and the lights.
    """
    return struct(query = query, width = width, height = height, aircraft = aircraft)

def picture_comparison(name, pictures, files = [], visibility = VISIBLE, **kwargs):
    """A comparison of pictures: `:<name>`, with the files `<name>/<picture>.png`.

    Args:
      name: the comparison's name, the title of its report.
      pictures: {name: picture(...)}. Each is one action.
      files: other files to compare with them.
      visibility: of the targets.
      **kwargs: other arguments of the targets.
    """
    for key, p in pictures.items():
        _picture(
            name = "%s_%s" % (name, key),
            query = p.query,
            width = p.width,
            height = p.height,
            drawer = "//assets/aircraft/{0}:{0}_drawer".format(p.aircraft) if p.aircraft else "//comparisons:drawer",
            out = "%s/%s.png" % (name, key),
            tags = ["manual"],
            visibility = visibility,
            **kwargs
        )
    native.filegroup(
        name = name,
        srcs = ["%s_%s" % (name, key) for key in pictures] + files,
        tags = COMPARISON,
        visibility = visibility,
        **kwargs
    )

def _flight_impl(ctx):
    drawer = ctx.attr.drawer[DefaultInfo].files_to_run
    info = ctx.attr.drawer[DrawerInfo]
    video, times = ctx.outputs.video, ctx.outputs.times
    run_on_deck(
        ctx,
        executable = drawer,
        arguments = [
            "--headless",
            "--site=%s.runfiles/%s" % (drawer.executable.path, ctx.workspace_name),
            "--tars=" + info.tars,
            "--query=%s&manifest=%s" % (ctx.attr.query, info.manifest),
            "--size=%dx%d" % (ctx.attr.width, ctx.attr.height),
            "--seconds=%d" % ctx.attr.seconds,
            "--video=" + video.path,
            "--frame-times=" + times.path,
        ],
        outputs = [video, times],
        mnemonic = "ComparisonFlight",
        progress_message = "Filming %{label}",
    )
    return [DefaultInfo(files = depset([video, times]))]

_flight = rule(
    implementation = _flight_impl,
    doc = "One flight, flown on the Deck by one action that has the Deck to itself: it times the frames.",
    attrs = {
        "query": attr.string(mandatory = True),
        "drawer": attr.label(mandatory = True, executable = True, cfg = "target"),
        "width": attr.int(mandatory = True),
        "height": attr.int(mandatory = True),
        "seconds": attr.int(mandatory = True),
        "video": attr.output(mandatory = True),
        "times": attr.output(mandatory = True),
    },
    exec_compatible_with = ON_DECK_ALONE,
)

def flight(query, drawer, width = 1280, height = 800, seconds = 10):
    """Describes a flight, for `flight_comparison`.

    Args:
      query: the flight as a page's address has it (app/src/start.rs). Its
        `scale=` holds the level: the frame rate must not change it.
      drawer: the `drawer` of the flight's aircraft with the game,
        //native:program.
      width: pixels.
      height: pixels. The default is the Deck's display.
      seconds: how long the video is.
    """
    return struct(query = query, drawer = drawer, width = width, height = height, seconds = seconds)

def flight_comparison(name, flights, visibility = VISIBLE, **kwargs):
    """A comparison of flights: `:<name>`, with `<name>/<flight>.mp4` and the times of its frames, `<name>/<flight>.frames.json`.

    Args:
      name: the comparison's name, the title of its report.
      flights: {name: flight(...)}. Each is one action, of a minute.
      visibility: of the targets.
      **kwargs: other arguments of the targets.
    """
    for key, f in flights.items():
        _flight(
            name = "%s_%s" % (name, key),
            query = f.query,
            drawer = f.drawer,
            width = f.width,
            height = f.height,
            seconds = f.seconds,
            video = "%s/%s.mp4" % (name, key),
            times = "%s/%s.frames.json" % (name, key),
            tags = ["manual"],
            visibility = visibility,
            **kwargs
        )
    native.filegroup(
        name = name,
        srcs = ["%s_%s" % (name, key) for key in flights],
        tags = COMPARISON,
        visibility = visibility,
        **kwargs
    )

def _views_impl(ctx):
    return ViewsInfo(views = ctx.build_setting_value)

ViewsInfo = provider(doc = "Views to time.", fields = {"views": "a list, as `--only` or `--view` of src/time_cells.rs takes one"})

views_flag = rule(
    implementation = _views_impl,
    doc = "A flag with views to time in place of a heat map, for work on one of them (README.md). Without it, all.",
    build_setting = config.string_list(flag = True, repeatable = True),
)

def _number_impl(ctx):
    return NumberInfo(number = ctx.build_setting_value)

NumberInfo = provider(doc = "How a change is timed.", fields = {"number": "the value of the flag"})

number_flag = rule(
    implementation = _number_impl,
    doc = "A flag with a number that says how a change is timed (BUILD.bazel).",
    build_setting = config.int(flag = True),
)

def _choice(ctx):
    """The arguments and the inputs that the flags add: none without a flag."""
    if not ctx.attr.only:
        return [], []
    arguments = ["--only=" + name for name in ctx.attr.only[ViewsInfo].views] + ["--view=" + view for view in ctx.attr.view[ViewsInfo].views]
    turns = ctx.attr.turns[NumberInfo].number
    if not arguments and ctx.files.main:
        # At the top of the directory (differing.py).
        program = sorted([file.path for file in ctx.files.main if file.basename == "time_cells"], key = len)[0]
        return ["--main=" + program.rpartition("/")[0], "--every=%d" % ctx.attr.every[NumberInfo].number], ctx.files.main
    if not turns:
        return arguments, []
    if not arguments:
        fail("--//comparisons:turns needs the views to time: --//comparisons:only or --//comparisons:view")
    program = [file for file in ctx.files.kept if file.basename == "time_cells"]
    if not program:
        fail("nothing is kept to time this against: run `bazelisk run --config=rbe //comparisons:%s` before the change" % ("keep_mac" if ctx.attr.on_mac else "keep"))
    return arguments + ["--turns=%d" % turns, "--kept=" + program[0].dirname], ctx.files.kept

def _cells_impl(ctx):
    choice, inputs = _choice(ctx)
    if not choice and ctx.attr.every and ctx.attr.every[NumberInfo].number == 0:
        ctx.actions.write(ctx.outputs.out, "{}\n")
        return [DefaultInfo(files = depset([ctx.outputs.out]))]
    outputs = [ctx.outputs.out]
    if choice and not choice[0].startswith("--main="):
        pictures = ctx.actions.declare_directory(ctx.label.name + ".pictures")
        outputs.append(pictures)
        choice = choice + ["--pictures=" + pictures.path]
    drawer = ctx.attr.drawer[DefaultInfo].files_to_run
    info = ctx.attr.drawer[DrawerInfo]
    (run_on_mac if ctx.attr.on_mac else run_on_deck)(
        ctx,
        executable = drawer,
        arguments = [
            "time",
            "--site=%s.runfiles/%s" % (drawer.executable.path, ctx.workspace_name),
            "--tars=" + info.tars,
            "--query=%s&manifest=%s" % (ctx.attr.query, info.manifest),
            "--size=%dx%d" % (ctx.attr.width, ctx.attr.height),
            "--frames=%d" % ctx.attr.frames,
            "--out=" + ctx.outputs.out.path,
        ] + ctx.attr.views + choice,
        inputs = inputs,
        outputs = outputs,
        mnemonic = "ComparisonCells",
        progress_message = "Timing the frames of %{label}",
    )
    return [DefaultInfo(files = depset(outputs))]

_CELLS_ATTRS = {
    "query": attr.string(mandatory = True),
    "drawer": attr.label(mandatory = True, executable = True, cfg = "target"),
    "width": attr.int(mandatory = True),
    "height": attr.int(mandatory = True),
    "frames": attr.int(mandatory = True),
    "views": attr.string_list(mandatory = True, doc = "The arguments of the program that say what is timed: the region, or an aircraft."),
    "only": attr.label(providers = [ViewsInfo], doc = "For a region, the flag that names some of its views."),
    "view": attr.label(providers = [ViewsInfo], doc = "With it, the flag that has other views by their addresses."),
    "turns": attr.label(providers = [NumberInfo], doc = "With it, the flag that times a change."),
    "kept": attr.label(allow_files = True, doc = "What the change is timed against."),
    "main": attr.label(allow_files = True, doc = "The timer of main, to time the views in turn with it: the flag that names it (ci.py)."),
    "every": attr.label(providers = [NumberInfo], doc = "With it, the flag that says of how many cells one is timed."),
    "out": attr.output(mandatory = True),
}

_cells = rule(
    implementation = _cells_impl,
    doc = "The frame times of the region or of an aircraft, by one action that has the Deck to itself.",
    attrs = _CELLS_ATTRS | {"on_mac": attr.bool(default = False)},
    exec_compatible_with = ON_DECK_ALONE,
)

mac_cells = rule(
    implementation = _cells_impl,
    doc = "The frame times of some views on the Mac, whose GPU is of another kind (README.md). Its `drawer` has the timer for the Mac.",
    attrs = _CELLS_ATTRS | {"on_mac": attr.bool(default = True)},
    exec_compatible_with = ON_MAC,
)

def aircraft_views(name, aircraft, query, level = 11, frames = 16, width = 1280, height = 800):
    """The frame times of the views that the flag `view` names, with an aircraft drawn (README.md). Not a comparison.

    Args:
      name: the target's name.
      aircraft: the id of the aircraft.
      query: the address that a view has beside its own.
      level: the level of the cells that a view can start with, as for `heatmap_comparison`.
      frames: how many are timed in each view.
      width: pixels.
      height: pixels. The default is the Deck's display.
    """
    _cells(
        name = name,
        query = query,
        drawer = "//assets/aircraft/{0}:{0}_timer".format(aircraft),
        width = width,
        height = height,
        frames = frames,
        views = ["--level=%d" % level],
        only = "//comparisons:only",
        view = "//comparisons:view",
        turns = "//comparisons:turns",
        kept = "//comparisons:kept",
        out = name + ".json",
        tags = ["manual"],
    )

def heatmap_comparison(name, maps, timer, aircraft = [], aircraft_query = "", spots = {}, level = 11, frames = 16, width = 1280, height = 800, visibility = VISIBLE, **kwargs):
    """A comparison of the frame rates over the built region: `:<name>`, with the files `<name>/<map>.heatmap.json`.

    Args:
      name: the comparison's name, the title of its report.
      maps: {name: query}. Each is one action: there is one Deck, so more would
        only start the simulator more often. A query has all of a view's address but its place
        and heading. Its `scale=` holds the level.
      timer: the `drawer` with the program :time_cells.
      aircraft: the ids of the aircraft that each map has beside the region,
        from the chase camera and from the cockpit. Each is one action, which
        reads only the files of that aircraft.
      aircraft_query: the address of an aircraft's view but its camera.
      spots: {name: address}, the views that each map has beside its cells.
        An address has `lat=`, `lon=` and `heading=`, and what else differs
        from the map's query. A name has 18 letters or less, to fit its box.
      level: the level of the terrain's quadtree of which a cell has two
        tiles, side by side: 11 is 10 km from north to south.
      frames: how many are timed at each cell.
      width: pixels.
      height: pixels. The default is the Deck's display.
      visibility: of the targets.
      **kwargs: other arguments of the targets.
    """
    for one in aircraft:
        _cells(
            name = "%s_aircraft_%s" % (name, one),
            query = aircraft_query,
            drawer = "//assets/aircraft/{0}:{0}_timer".format(one),
            width = width,
            height = height,
            frames = frames,
            views = ["--aircraft=" + one, "--cameras=chase,cockpit"],
            out = "%s_aircraft_%s.json" % (name, one),
            tags = ["manual"],
            **kwargs
        )
    for key, query in maps.items():
        cells = "%s_%s_cells" % (name, key)
        _cells(
            name = cells,
            query = query,
            drawer = timer,
            width = width,
            height = height,
            frames = frames,
            views = ["--level=%d" % level] + ["--spot=%s=%s" % spot for spot in spots.items()],
            only = "//comparisons:only",
            view = "//comparisons:view",
            turns = "//comparisons:turns",
            kept = "//comparisons:kept",
            main = "//comparisons:main_timer",
            every = "//comparisons:every",
            out = cells + ".json",
            tags = ["manual"],
            **kwargs
        )
        timed = [cells] + ["%s_aircraft_%s" % (name, one) for one in aircraft]
        native.genrule(
            name = "%s_%s" % (name, key),
            srcs = timed + ["//web:game_data"],
            outs = ["%s/%s.heatmap.json" % (name, key)],
            cmd = "$(execpath //comparisons:join_cells) %s $$(printf -- '--chart %%s ' $(execpaths //web:game_data)) --out $@" % " ".join(["--part $(execpath %s)" % t for t in timed]),
            tools = ["//comparisons:join_cells"],
            tags = ["manual"],
            visibility = visibility,
            **kwargs
        )
    native.filegroup(
        name = name,
        srcs = ["%s_%s" % (name, key) for key in maps],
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
