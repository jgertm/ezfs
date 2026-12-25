"""The airliners on an airport's stands: landmark/airliners/README.md."""

load("//landmark:defs.bzl", "LandmarkInfo")
load("//landmark/parked:defs.bzl", "ParkedShapeInfo", "shape_args")

def _impl(ctx):
    meshes = ctx.actions.declare_directory(ctx.label.name)
    entries = ctx.actions.declare_file(ctx.label.name + ".entries.json")
    survey = ctx.actions.declare_file(ctx.label.name + ".survey.json")
    bridges = ctx.actions.declare_file(ctx.label.name + ".bridges.json")
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    ctx.actions.write(ownership, '{"osm_ways":[],"osm_relations":[]}\n')
    args = ctx.actions.args()
    args.add("--name", ctx.attr.title)
    args.add("--map", ctx.file.map)
    shapes = shape_args(args, ctx.attr.shapes)
    args.add_all(ctx.files.terrain, before_each = "--terrain", expand_directories = False)
    args.add("--out", meshes.path)
    args.add("--path", meshes.short_path)
    args.add("--entries", entries)
    args.add("--survey", survey)
    args.add("--bridges", bridges)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = [ctx.file.map] + ctx.files.terrain + shapes,
        outputs = [meshes, entries, survey, bridges],
        mnemonic = "Airliners",
        progress_message = "Parking the airliners of %{label}",
    )
    return [
        DefaultInfo(files = depset([entries, meshes, survey, bridges] + ctx.files.shapes)),
        LandmarkInfo(entry = entries, meshes = [meshes] + ctx.files.shapes, ownership = ownership),
    ]

parked_airliners = rule(
    implementation = _impl,
    doc = "An airliner on most of the stands whose lead-in lines OpenStreetMap has at an airport, and its jet bridges.",
    attrs = {
        "title": attr.string(mandatory = True, doc = "What its landmarks are called."),
        "map": attr.label(mandatory = True, allow_single_file = True, doc = "The OpenStreetMap extract (`osm_extract`)."),
        "shapes": attr.label_list(default = [":parked/b738", ":parked/crj7"], providers = [ParkedShapeInfo], doc = "The playable airliners, parked (`parked_shape`)."),
        "terrain": attr.label(mandatory = True, doc = "The terrain the airliners stand on."),
        "_tool": attr.label(default = "//landmark/airliners", executable = True, cfg = "exec"),
    },
)
