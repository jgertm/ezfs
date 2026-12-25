"""The macros that build one aircraft, and the rule that lists them all.

    aircraft_model(
        name = "c172sp",
        airframe = "airframe.toml",
        model = "model.py",
        flight = ":flight",
        reference = ":reference",
    )

gives `:c172sp`, the aircraft: its file is `c172sp.glb`, and it carries
`AircraftInfo` for `aircraft_fleet`. It also gives `:c172sp_model_test`,
and `:c172sp_speeds_test`, which holds its speeds for the pilot to its
flight model (speeds_test.rs).
`bazelisk run :c172sp_sound -- --out <dir>` compares its sound with the
recordings that `recordings` names (sound/README.md), and
`:c172sp_sound_comparison` with the sound on main in a pull request.
`:c172sp_comparison` gives pictures of the aircraft in the simulator, which
a pull request compares with main (comparisons/README.md). For what those
do not show, `:c172sp_preview_deflected` is a rendering with the controls
moved, and `:c172sp_preview_<pose>` one for each entry of `extra_poses`.
Each entry of `details`, a name and the nodes to look at, adds
`:c172sp_detail_<name>`: close views of those nodes.

    aircraft_reference(
        name = "reference",
        documents = "reference/documents.toml",
        srcs = glob(["reference/*.toml"], exclude = ["reference/documents.toml"]),
    )

gives `:reference` (the data files, for tests that fly the flight model
against them) and `:reference_test`.

    aircraft_flight(
        name = "flight",
        airframe = "airframe.toml",
        flight = "flight.toml",
        model = ":c172sp",
        test_srcs = ["flight_test.rs"],
    )

gives `:flight` (the file `flight.json`: the flight model the simulation
loads, built from both files), `:flight_consistency_test` (the flight
data states the same airplane as the airframe data) and a test for each
of `test_srcs` (the simulation flies it, with the built model and the
reference data at hand to compare against). With `rigging = "rigging.rs"`
it also gives `:flight_rig`, the tool that rigs the trim tabs. See assets/aircraft/README.md for what each aircraft directory holds.

    aircraft_fleet(
        name = "aircraft",
        srcs = ["//assets/aircraft/c172sp", "//assets/aircraft/pc21"],
    )

gives the aircraft the build offers, in that order; the first is the
default. Its files are `aircraft.json` (tools/aircraft/manifest.py) and
what the page fetches for each aircraft. Its output groups are those
files by use:

    manifest   aircraft.json alone
    flight     aircraft.json, each model and each flight model
    menu       aircraft.json and each picture for the chooser
    reference  aircraft.json, each flight model and its reference data

A consumer that takes `:aircraft` needs no change when `srcs` grows.
"""

load("@rules_python//python:defs.bzl", "py_test")
load("//tools/rust:defs.bzl", "rust_binary", "rust_test")
load("//sound:defs.bzl", audio = "recordings")
load("//comparisons:defs.bzl", "COMPARISON", "drawer", "drawer_inputs_test")
load("//gallery:defs.bzl", "aircraft_comparison")
load("//tools/blender:defs.bzl", "blender_model", "blender_render")

# Renders for looking at a model while working on it. Nothing is built
# from them, and each takes a minute of eight cores, so they are built
# only when asked for by name: `bazelisk build //assets/aircraft/pc21:pc21_preview_deflected`.
PICTURES_FOR_PEOPLE = ["manual"]

AircraftInfo = provider(
    doc = "One aircraft, as `aircraft_fleet` lists it.",
    fields = {
        "data": "Its `AircraftDataInfo`.",
        "model": "The built glTF model, a File.",
        "thumbnail": "The picture the chooser shows, a File.",
        "reference": "The reference data files, a depset.",
    },
)

AircraftDataInfo = provider(
    doc = "What the list of aircraft says of one, without Blender: its shape and its picture by their paths alone.",
    fields = {
        "id": "The aircraft's id.",
        "airframe": "The airframe TOML, a File.",
        "flight": "The built flight model, a File.",
        "speeds": "The speeds the flight model gives, a File.",
        "model_path": "Where the glTF model is served.",
        "thumbnail_path": "Where the picture is served.",
    },
)

def _aircraft_data_impl(ctx):
    return [
        DefaultInfo(files = depset([ctx.file.flight])),
        AircraftDataInfo(
            id = ctx.attr.id,
            airframe = ctx.file.airframe,
            flight = ctx.file.flight,
            speeds = ctx.file.speeds,
            model_path = "{}/{}.glb".format(ctx.label.package, ctx.attr.id),
            thumbnail_path = "{}/{}_thumbnail_quarter.webp".format(ctx.label.package, ctx.attr.id),
        ),
    ]

_aircraft_data = rule(
    implementation = _aircraft_data_impl,
    doc = "One aircraft without its shape: its flight model as its file, and `AircraftDataInfo`.",
    attrs = {
        "id": attr.string(mandatory = True),
        "airframe": attr.label(mandatory = True, allow_single_file = True),
        "flight": attr.label(mandatory = True, allow_single_file = True),
        "speeds": attr.label(mandatory = True, allow_single_file = True),
    },
)

def _aircraft_impl(ctx):
    data = ctx.attr.data[AircraftDataInfo]
    if (data.model_path, data.thumbnail_path) != (ctx.file.model.short_path, ctx.file.thumbnail.short_path):
        fail("the list of aircraft names {} and {}, not {} and {}".format(data.model_path, data.thumbnail_path, ctx.file.model.short_path, ctx.file.thumbnail.short_path))
    return [
        # The model alone, so that `$(rootpath :c172sp)` is the `.glb`.
        DefaultInfo(files = depset([ctx.file.model])),
        AircraftInfo(
            data = data,
            model = ctx.file.model,
            thumbnail = ctx.file.thumbnail,
            reference = ctx.attr.reference[DefaultInfo].files if ctx.attr.reference else depset(),
        ),
    ]

_aircraft = rule(
    implementation = _aircraft_impl,
    doc = "One aircraft: its model as its file, and `AircraftInfo`.",
    attrs = {
        "data": attr.label(mandatory = True, providers = [AircraftDataInfo]),
        "model": attr.label(mandatory = True, allow_single_file = True),
        "thumbnail": attr.label(mandatory = True, allow_single_file = True),
        "reference": attr.label(),
    },
)

def _aircraft_model_impl(name, visibility, airframe, model, srcs, flight, reference, recordings, videos, deflected_pose, extra_poses, details, max_triangles):
    glb = name + ".glb"
    blender_model(
        name = name + "_glb",
        model = model,
        airframe = airframe,
        srcs = srcs,
        out = glb,
        visibility = visibility,
    )
    _aircraft_data(
        name = name + "_data",
        id = name,
        airframe = airframe,
        flight = flight,
        speeds = flight.same_package_label(flight.name + "_speeds"),
        visibility = visibility,
    )
    _aircraft(
        name = name,
        data = name + "_data",
        model = glb,
        thumbnail = name + "_thumbnail",
        reference = reference,
        visibility = visibility,
    )
    # The picture the aircraft chooser shows (app/src/menus.rs): the
    # quarter view at the size it is shown, 120 by 72 CSS pixels, at
    # twice that for a high-density screen, as WebP. Rendered small with
    # more samples, so that there is little noise left to encode, and
    # held to a budget by //assets/aircraft:pictures_test.
    blender_render(
        name = name + "_thumbnail",
        model = glb,
        views = ["quarter"],
        width = 240,
        height = 144,
        samples = 64,
        format = "webp",
        quality = 90,
        visibility = visibility,
    )
    blender_render(
        name = name + "_preview_deflected",
        model = glb,
        views = ["quarter", "rear_quarter"],
        pose = deflected_pose,
        visibility = visibility,
        tags = PICTURES_FOR_PEOPLE,
    )
    for pose_name, controls in extra_poses.items():
        blender_render(
            name = name + "_preview_" + pose_name,
            model = glb,
            views = ["quarter", "rear_quarter", "side", "front", "below"],
            pose = dict([control.split("=", 1) for control in controls]),
            sheet = True,
            visibility = visibility,
            tags = PICTURES_FOR_PEOPLE,
        )
    for detail, nodes in details.items():
        blender_render(
            name = "{}_detail_{}".format(name, detail),
            model = glb,
            focus = nodes,
            views = ["quarter", "side", "top", "front"],
            visibility = visibility,
            tags = PICTURES_FOR_PEOPLE,
        )
    # What a pull request compares with main: //comparisons. Its pictures
    # and its speeds test read a list with this aircraft alone, so that a
    # change to another draws and flies nothing again.
    aircraft_fleet(
        name = name + "_alone",
        srcs = [name],
    )
    for group in ["manifest", "flight", "reference"]:
        native.filegroup(
            name = "{}_alone_{}".format(name, group),
            srcs = [name + "_alone"],
            output_group = group,
            visibility = ["//comparisons:__pkg__"],
        )
    drawer(
        name = name + "_drawer",
        aircraft = name + "_alone_flight",
        manifest = name + "_alone_manifest",
        tags = ["manual"],
        visibility = visibility,
    )
    # What times the aircraft for the heat map of //comparisons.
    for timer, program in [("timer", "time_cells"), ("timer_mac", "time_cells_mac")]:
        drawer(
            name = "{}_{}".format(name, timer),
            aircraft = name + "_alone_flight",
            manifest = name + "_alone_manifest",
            program = "//comparisons:" + program,
            tags = ["manual"],
            visibility = ["//comparisons:__pkg__"],
        )
    drawer_inputs_test(
        name = name + "_drawer_inputs_test",
        aircraft = name,
        drawer = "//assets/aircraft/{0}:{0}_drawer".format(name),
    )
    aircraft_comparison(
        name = name + "_comparison",
        aircraft = name,
        model = glb,
        visibility = visibility,
    )
    py_test(
        name = name + "_model_test",
        size = "small",
        srcs = ["//tools/aircraft:check_model.py"],
        main = "//tools/aircraft:check_model.py",
        args = [
            "--model",
            "$(rootpath :{})".format(glb),
            "--airframe",
            "$(rootpath {})".format(airframe),
            "--max-triangles",
            str(max_triangles),
        ],
        data = [glb, airframe],
        legacy_create_init = 0,
        deps = ["//tools/aircraft:lib"],
    )
    # The list with this aircraft alone, as for the pictures above.
    rust_test(
        symbolic = True,
        name = name + "_speeds_test",
        size = "medium",
        srcs = ["//assets/aircraft:speeds_test.rs"],
        crate_root = "//assets/aircraft:speeds_test.rs",
        data = [name + "_alone_reference"],
        edition = "2024",
        # measure::best_climb trims on as many threads as the tag gives
        # (laps::parallel).
        env = {
            "EZFS_THREADS": "4",
            "MANIFEST": native.package_name() + "/aircraft.json",
        },
        tags = ["cpu:4"],
        deps = [
            "//flightlab",
            "//sim",
            "@crates//:serde_json",
        ],
    )
    if recordings:
        audio(name = name + "_recordings", videos = videos)
        beside = [recordings, name + "_recordings", "@multitool//tools/ffmpeg"]
        beside_args = "--list $({0}path {1}) --recordings $({0}paths {2}) --ffmpeg $({0}path {3})"
    else:
        beside, beside_args = [], ""
    rust_binary(
        symbolic = True,
        name = name + "_sound",
        srcs = ["//sound:tools/audio.rs", "//sound:tools/cases.rs", "//sound:tools/compare.rs", "//sound:tools/flights.rs", "//sound:tools/looks.rs", "//sound:tools/turns.rs"],
        crate_root = "//sound:tools/compare.rs",
        args = [
            "--name",
            name,
            "--flight",
            "$(rootpath {})".format(flight),
            "--model",
            "$(rootpath :{})".format(glb),
            "--glyphs",
            "$(rootpath //render:font/glyphs.bin)",
            beside_args.format("root", *beside),
        ],
        data = [flight, glb, "//render:font/glyphs.bin"] + beside,
        edition = "2024",
        tags = ["manual"],
        visibility = visibility,
        deps = [
            "//flightlab",
            "//laps",
            "//model",
            "//session",
            "//sim",
            "//sound",
            "//sound:page",
            "@crates//:base64",
            "@crates//:clap",
            "@crates//:glam",
            "@crates//:png",
            "@crates//:serde",
            "@crates//:serde_json",
            "@crates//:toml",
        ],
    )
    native.genrule(
        name = name + "_sound_comparison",
        srcs = [flight, glb, "//render:font/glyphs.bin"] + beside,
        outs = [name + ".sound.json"],
        cmd = "$(execpath :{0}_sound) --name {0} --flight $(execpath {1}) --model $(execpath {2}) --glyphs $(execpath //render:font/glyphs.bin) --data $@ ".format(name, flight, glb) +
              beside_args.format("exec", *beside),
        # The climb's trims are flown at once (laps::parallel).
        tags = COMPARISON + ["cpu:4"],
        tools = [name + "_sound"],
        visibility = visibility,
    )

aircraft_model = macro(
    doc = "Builds an aircraft's glTF model with Blender, renders previews of it and tests it against its airframe data.",
    implementation = _aircraft_model_impl,
    attrs = {
        "airframe": attr.label(mandatory = True, configurable = False, doc = "The airframe TOML: dimensions, moving parts and limits, with sources."),
        "model": attr.label(mandatory = True, configurable = False, doc = "Python file defining `build(airframe)`."),
        "srcs": attr.label_list(default = [], configurable = False, doc = "Other Python files `model` imports."),
        "flight": attr.label(mandatory = True, configurable = False, doc = "The aircraft_flight target. Its `_speeds` target gives the model speeds."),
        "reference": attr.label(configurable = False, doc = "The aircraft_reference target."),
        "recordings": attr.label(configurable = False, doc = "Where recordings of the aircraft's sound are: a TOML file (sound/README.md)."),
        "videos": attr.string_list(default = [], configurable = False, doc = "The YouTube videos that `recordings` names."),
        "deflected_pose": attr.string_dict(
            default = {
                "aileron": "1",
                "elevator": "-1",
                "rudder": "1",
                "flap": "1",
                "elevator_trim": "1",
                "nose_wheel_steering": "1",
                "propeller": "0.6",
            },
            configurable = False,
            doc = "Control positions for the deflected preview.",
        ),
        "extra_poses": attr.string_list_dict(
            default = {},
            configurable = False,
            doc = "More previews, by name: a list of CONTROL=VALUE positions each (`{\"braked\": [\"airbrake=1\"]}` gives `:<name>_preview_braked`).",
        ),
        "details": attr.string_list_dict(
            default = {},
            configurable = False,
            doc = "Close-up previews: a name for each, and the nodes it frames (with their children).",
        ),
        "max_triangles": attr.int(default = 40000, configurable = False),
    },
)

def _aircraft_reference_impl(name, visibility, documents, srcs):
    native.filegroup(
        name = name,
        srcs = srcs + [documents],
        visibility = visibility,
    )
    py_test(
        name = name + "_test",
        size = "small",
        srcs = ["//tools/aircraft:check_reference.py"],
        main = "//tools/aircraft:check_reference.py",
        args = ["--documents", "$(rootpath {})".format(documents)] + ["$(rootpaths :{})".format(name + "_tables")],
        data = [documents, name + "_tables"],
        legacy_create_init = 0,
    )
    native.filegroup(
        name = name + "_tables",
        srcs = srcs,
    )

aircraft_reference = macro(
    doc = "An aircraft's published reference data (performance tables, weights), with a test that it parses, cites its sources and is consistent with itself.",
    implementation = _aircraft_reference_impl,
    attrs = {
        "documents": attr.label(mandatory = True, configurable = False, doc = "TOML file describing the documents the data cites."),
        "srcs": attr.label_list(mandatory = True, configurable = False, doc = "The data files."),
    },
)

def _aircraft_flight_impl(name, visibility, airframe, flight, model, reference, test_srcs, handbook, fit, rigging):
    native.exports_files([flight.name], visibility = visibility)
    built = name + ".json"
    native.genrule(
        name = name,
        srcs = [airframe, flight],
        outs = [built],
        cmd = "$(execpath //tools/aircraft:build_flight) --airframe $(execpath {}) --flight $(execpath {}) --out $@".format(airframe, flight),
        tools = ["//tools/aircraft:build_flight"],
        visibility = visibility,
    )
    # The speeds the flight model gives, for the pilot where the book
    # gives none (README.md, "Speeds for the pilot").
    native.genrule(
        name = name + "_speeds",
        srcs = [built],
        outs = [name + "_speeds.json"],
        cmd = "$(execpath //tools/aircraft:model_speeds) --flight $(execpath {}) --out $@".format(built),
        # The two stalls at once, then the climbs on eight threads: about
        # three cores on average, the PC-21's in 15 s alone.
        tags = ["cpu:4"],
        tools = ["//tools/aircraft:model_speeds"],
        visibility = visibility,
    )
    py_test(
        name = name + "_consistency_test",
        size = "small",
        srcs = ["//tools/aircraft:check_flight.py"],
        main = "//tools/aircraft:check_flight.py",
        args = [
            "--flight",
            "$(rootpath {})".format(flight),
            "--airframe",
            "$(rootpath {})".format(airframe),
        ],
        data = [airframe, flight],
        legacy_create_init = 0,
        deps = ["//tools/aircraft:lib"],
    )
    for src in test_srcs:
        rust_test(
            symbolic = True,
            name = "{}_{}".format(name, src.name.removesuffix(".rs")).replace("flight_flight", "flight"),
            size = "medium",
            srcs = [src] + ([handbook] if handbook else []) + ([rigging] if rigging else []),
            crate_root = src,
            data = [built] + ([model] if model else []) + ([reference] if reference else []),
            edition = "2024",
            # The handbook's checks are flown several at a time, on every
            # core (flightlab::fitting::outcomes): Bazel is told, so that
            # it does not start as many other tests beside them. The
            # controls' tests are a few flights each, in the test
            # harness's threads.
            tags = ["cpu:8"] if src.name.startswith("performance") else ["cpu:4"] if src.name.startswith("controls") else [],
            env = {"EZFS_THREADS": "8"} if src.name.startswith("performance") else {"EZFS_THREADS": "4"} if src.name.startswith("controls") else {},
            # One list for every aircraft's tests, of which each uses some.
            rustc_flags = ["-Aunused_crate_dependencies"],
            # The controls' tests hold the cockpit's trim step
            # (`input::trim`) to what the aircraft needs.
            deps = [
                "//flightlab",
                "//laps",
                "//model",
                "//sim",
                "@crates//:glam",
            ] + (["//input"] if src.name.startswith("controls") else []),
        )

    if fit:
        rust_binary(
            symbolic = True,
            name = name + "_fit",
            srcs = [fit, handbook],
            crate_root = fit,
            args = [
                "--flight",
                "$(rootpath :{})".format(built),
                "--reference",
                native.package_name() + "/reference",
                "--source",
                "{}/{}".format(native.package_name(), flight.name),
            ],
            data = [built, reference],
            edition = "2024",
            visibility = visibility,
            deps = ["//flightlab", "//sim"],
        )

    if rigging:
        rust_binary(
            symbolic = True,
            name = name + "_rig",
            srcs = [rigging],
            crate_root = rigging,
            args = [
                "--flight",
                "$(rootpath :{})".format(built),
                "--source",
                "{}/{}".format(native.package_name(), flight.name),
            ],
            data = [built],
            edition = "2024",
            visibility = visibility,
            deps = ["//flightlab", "//sim"],
        )

aircraft_flight = macro(
    doc = "An aircraft's flight model file, tested for agreement with its airframe data and flown by the simulation.",
    implementation = _aircraft_flight_impl,
    attrs = {
        "airframe": attr.label(mandatory = True, configurable = False, doc = "The airframe TOML, whose [[flight_check]] entries say what the two files share."),
        "flight": attr.label(mandatory = True, configurable = False, doc = "The flight model TOML."),
        "model": attr.label(configurable = False, doc = "The aircraft_model target; the test finds its `.glb` among its data files. None for an aircraft without a visual model."),
        "reference": attr.label(configurable = False, doc = "The aircraft_reference target, for tests that fly against the published data."),
        "handbook": attr.label(configurable = False, doc = "Rust file listing the aircraft's checks against its reference data (`pub fn checks`); compiled into every test and the fit tool, which include it with `#[path]`."),
        "fit": attr.label(configurable = False, doc = "Rust file whose `main` is the fit tool, giving `:<name>_fit`."),
        "rigging": attr.label(configurable = False, doc = "Rust file with `pub fn rigging`, the conditions the aircraft's trim tabs are rigged in, and a `main` that is the rigging tool, giving `:<name>_rig`; compiled into every test too, which include it with `#[path]`."),
        "test_srcs": attr.label_list(mandatory = True, configurable = False, doc = "Rust tests, one target each: `flight_test.rs` is `:<name>_test`, any other `x.rs` is `:<name>_x`. They read the built flight model, the model and the reference data from their runfiles, and may use the `sim`, `flightlab`, `model` and `glam` crates."),
    },
)

def _aircraft_list_impl(ctx):
    fleet = [src[AircraftDataInfo] for src in ctx.attr.srcs]

    # The tool reads each airframe file and the model speeds. A change to
    # a model or a picture leaves the list as it was.
    manifest = ctx.actions.declare_file("aircraft.json")
    listed = ctx.actions.args()
    listed.add("--out", manifest)
    for aircraft in fleet:
        listed.add("--aircraft")
        listed.add_all([
            aircraft.id,
            aircraft.airframe.path,
            aircraft.model_path,
            aircraft.flight.short_path,
            aircraft.thumbnail_path,
            aircraft.speeds.path,
        ])
    ctx.actions.run(
        executable = ctx.executable._manifest,
        arguments = [listed],
        inputs = [a.airframe for a in fleet] + [a.speeds for a in fleet],
        outputs = [manifest],
        mnemonic = "AircraftManifest",
        progress_message = "Listing %d aircraft" % len(fleet),
    )
    return [
        DefaultInfo(files = depset([manifest] + [a.flight for a in fleet])),
        OutputGroupInfo(manifest = depset([manifest])),
    ]

_aircraft_list = rule(
    implementation = _aircraft_list_impl,
    doc = "`aircraft.json` and the flight models: what the build makes of the aircraft without Blender.",
    attrs = {
        "srcs": attr.label_list(mandatory = True, providers = [AircraftDataInfo]),
        "_manifest": attr.label(default = Label("//tools/aircraft:manifest"), executable = True, cfg = "exec"),
    },
)

def _aircraft_fleet_impl(ctx):
    fleet = [src[AircraftInfo] for src in ctx.attr.srcs]
    manifest = ctx.attr.list[OutputGroupInfo].manifest
    models = [a.model for a in fleet]
    flights = [a.data.flight for a in fleet]
    pictures = [a.thumbnail for a in fleet]
    return [
        # No runfiles: a site that takes a group has that group alone.
        DefaultInfo(files = depset(models + flights + pictures, transitive = [manifest])),
        OutputGroupInfo(
            manifest = manifest,
            flight = depset(models + flights, transitive = [manifest]),
            menu = depset(pictures, transitive = [manifest]),
            reference = depset(flights, transitive = [manifest] + [a.reference for a in fleet]),
        ),
    ]

_aircraft_fleet = rule(
    implementation = _aircraft_fleet_impl,
    attrs = {
        "srcs": attr.label_list(mandatory = True, providers = [AircraftInfo]),
        "list": attr.label(mandatory = True, providers = [OutputGroupInfo]),
    },
)

def aircraft_fleet(name, srcs, visibility = None):
    """The aircraft the build offers: `aircraft.json`, and their files for the page.

    `<name>_data` is the list and the flight models alone, which need no Blender.

    Args:
      name: the rule's name.
      srcs: the aircraft, the package of one `aircraft_model` target each. The first is the default.
      visibility: of both.
    """
    _aircraft_list(
        name = name + "_data",
        srcs = [Label(src).same_package_label(Label(src).name + "_data") if src.startswith("//") else src + "_data" for src in srcs],
        visibility = visibility,
    )
    _aircraft_fleet(
        name = name,
        srcs = srcs,
        list = name + "_data",
        visibility = visibility,
    )
