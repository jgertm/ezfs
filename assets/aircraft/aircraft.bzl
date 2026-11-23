"""One macro per aircraft: model, previews and the model test.

    aircraft_model(
        name = "c172sp",
        airframe = "airframe.toml",
        model = "model.py",
    )

gives `:c172sp` (the file `c172sp.glb`), `:c172sp_preview` and
`:c172sp_preview_deflected` (PNG renderings) and `:c172sp_model_test`.

    aircraft_reference(
        name = "reference",
        documents = "reference/documents.toml",
        srcs = glob(["reference/*.toml"], exclude = ["reference/documents.toml"]),
    )

gives `:reference` (the data files, for tests that fly the flight model
against them) and `:reference_test`. See assets/aircraft/README.md for
what each aircraft directory holds.
"""

load("@rules_python//python:defs.bzl", "py_test")
load("//tools/blender:defs.bzl", "blender_model", "blender_render")

def _aircraft_model_impl(name, visibility, airframe, model, srcs, deflected_pose, max_triangles):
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
    )
    blender_render(
        name = name + "_preview_deflected",
        model = glb,
        views = ["quarter", "rear_quarter"],
        pose = deflected_pose,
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
