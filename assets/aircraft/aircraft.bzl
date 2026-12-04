"""One macro per aircraft: model, previews and the model test.

    aircraft_model(
        name = "c172sp",
        airframe = "airframe.toml",
        model = "model.py",
    )

gives `:c172sp` (the file `c172sp.glb`), `:c172sp_preview` and
`:c172sp_preview_deflected` (PNG renderings), `:c172sp_four_view` (side,
top, front and quarter views on one sheet), one `:c172sp_preview_<pose>`
for each entry of `extra_poses`, and `:c172sp_model_test`.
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
"""

load("@rules_python//python:defs.bzl", "py_test")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_test")
load("//tools/blender:defs.bzl", "blender_model", "blender_render")

# Renders for looking at a model while working on it. Nothing is built
# from them, and each takes a minute of eight cores, so they are built
# only when asked for by name: `bazelisk build //assets/aircraft/pc21:pc21_preview`.
PICTURES_FOR_PEOPLE = ["manual"]

def _aircraft_model_impl(name, visibility, airframe, model, srcs, deflected_pose, extra_poses, details, max_triangles):
    glb = name + ".glb"
    blender_model(
        name = name,
        model = model,
        airframe = airframe,
        srcs = srcs,
        out = glb,
        visibility = visibility,
    )
    blender_render(
        name = name + "_preview",
        model = glb,
        views = ["quarter", "rear_quarter", "side", "top", "front"],
        visibility = visibility,
        tags = PICTURES_FOR_PEOPLE,
    )
    # The picture the aircraft chooser shows (app/src/menus.rs): the
    # quarter view at the size it is shown, 120 by 72 CSS pixels, at
    # twice that for a high-density screen, as WebP. Rendered small with
    # more samples, so that there is little noise left to encode, and
    # held to a budget by //assets:aircraft_pictures_test.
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
    blender_render(
        name = name + "_four_view",
        model = glb,
        views = ["side", "top", "front", "quarter"],
        sheet = True,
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

aircraft_model = macro(
    doc = "Builds an aircraft's glTF model with Blender, renders previews of it and tests it against its airframe data.",
    implementation = _aircraft_model_impl,
    attrs = {
        "airframe": attr.label(mandatory = True, configurable = False, doc = "The airframe TOML: dimensions, moving parts and limits, with sources."),
        "model": attr.label(mandatory = True, configurable = False, doc = "Python file defining `build(airframe)`."),
        "srcs": attr.label_list(default = [], configurable = False, doc = "Other Python files `model` imports."),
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
            doc = "Control positions for the second set of previews.",
        ),
        "extra_poses": attr.string_list_dict(
            default = {},
            configurable = False,
            doc = "More previews, by name: a list of CONTROL=VALUE positions each (`{\"gear_up\": [\"gear=1\"]}` gives `:<name>_preview_gear_up`).",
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
            name = "{}_{}".format(name, src.name.removesuffix(".rs")).replace("flight_flight", "flight"),
            size = "medium",
            srcs = [src] + ([handbook] if handbook else []) + ([rigging] if rigging else []),
            crate_root = src,
            data = [model, built] + ([reference] if reference else []),
            edition = "2024",
            # The handbook's checks are flown several at a time, on every
            # core (flightlab::fitting::outcomes): Bazel is told, so that
            # it does not start as many other tests beside them. The
            # controls' tests are a few flights each, in the test
            # harness's threads.
            tags = ["cpu:8"] if src.name.startswith("performance") else ["cpu:4"] if src.name.startswith("controls") else [],
            env = {"FLIGHTSIM_THREADS": "8"} if src.name.startswith("performance") else {},
            # The controls' tests hold the cockpit's trim step
            # (`input::trim`) to what the aircraft needs.
            deps = [
                "//flightlab",
                "//model",
                "//sim",
                "@crates//:glam",
            ] + (["//input"] if src.name.startswith("controls") else []),
        )

    if fit:
        rust_binary(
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
        "model": attr.label(mandatory = True, configurable = False, doc = "The aircraft_model target; the test finds its `.glb` among its data files."),
        "reference": attr.label(configurable = False, doc = "The aircraft_reference target, for tests that fly against the published data."),
        "handbook": attr.label(configurable = False, doc = "Rust file listing the aircraft's checks against its reference data (`pub fn checks`); compiled into every test and the fit tool, which include it with `#[path]`."),
        "fit": attr.label(configurable = False, doc = "Rust file whose `main` is the fit tool, giving `:<name>_fit`."),
        "rigging": attr.label(configurable = False, doc = "Rust file with `pub fn rigging`, the conditions the aircraft's trim tabs are rigged in, and a `main` that is the rigging tool, giving `:<name>_rig`; compiled into every test too, which include it with `#[path]`."),
        "test_srcs": attr.label_list(mandatory = True, configurable = False, doc = "Rust tests, one target each: `flight_test.rs` is `:<name>_test`, any other `x.rs` is `:<name>_x`. They read the built flight model, the model and the reference data from their runfiles, and may use the `sim`, `flightlab`, `model` and `glam` crates."),
    },
)
