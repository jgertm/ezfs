"""The light aircraft on the aprons of a region's airfields: landmark/tiedowns/README.md."""

load("//landmark:defs.bzl", "LandmarkInfo")
load("//landmark/parked:defs.bzl", "ParkedShapeInfo", "shape_args")

def _impl(ctx):
    maps = ctx.actions.declare_file(ctx.label.name + ".airfields.json")
    entries = ctx.actions.declare_file(ctx.label.name + ".entries.json")
    survey = ctx.actions.declare_file(ctx.label.name + ".survey.json")
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    ctx.actions.write(ownership, '{"osm_ways":[],"osm_relations":[]}\n')
    args = ctx.actions.args()
    args.add("osm-airfields")
    args.add("--bounds=" + ",".join(ctx.attr.bounds))
    args.add("--out", maps)
    args.add(ctx.file.osm)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.osm],
        outputs = [maps],
        mnemonic = "OsmAirfields",
        progress_message = "Cutting the maps of the airfields of %{label}",
    )
    args = ctx.actions.args()
    args.add("--name", ctx.attr.title)
    args.add("--airfields", maps)
    args.add_all(ctx.files.surveys, before_each = "--survey-of")
    args.add("--records", ctx.file.records)
    shapes = shape_args(args, ctx.attr.shapes)
    args.add_all(ctx.files.terrain, before_each = "--terrain", expand_directories = False)
    args.add("--entries", entries)
    args.add("--survey", survey)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = [maps, ctx.file.records] + ctx.files.surveys + ctx.files.terrain + shapes,
        outputs = [entries, survey],
        mnemonic = "LightAircraft",
        progress_message = "Parking the light aircraft of %{label}",
    )
    return [
        DefaultInfo(files = depset([entries, survey] + ctx.files.shapes)),
        LandmarkInfo(entry = entries, meshes = ctx.files.shapes, ownership = ownership),
        OutputGroupInfo(airfields = depset([maps])),
    ]

light_aircraft = rule(
    implementation = _impl,
    doc = "Light aircraft at the tie-downs and on the aprons that OpenStreetMap has in a box.",
    attrs = {
        "title": attr.string(mandatory = True, doc = "What its landmarks are called."),
        "bounds": attr.string_list(mandatory = True, doc = "South, west, north and east edges, degrees."),
        "osm": attr.label(mandatory = True, allow_single_file = [".pbf"], doc = "The OpenStreetMap file."),
        "records": attr.label(default = "@faa_nasr//:airports", allow_single_file = [".csv"], doc = "The FAA's records of airports."),
        "shapes": attr.label_list(mandatory = True, providers = [ParkedShapeInfo], doc = "The playable light aircraft, parked (`parked_shape`)."),
        "surveys": attr.label_list(allow_files = [".json"], doc = "The airports that are measured (`airport_landmark`), for their buildings."),
        "terrain": attr.label(mandatory = True, doc = "The terrain the aircraft stand on."),
        "_surveyor": attr.label(default = "//surveyor:surveyor_map", executable = True, cfg = "exec"),
        "_tool": attr.label(default = "//landmark/tiedowns", executable = True, cfg = "exec"),
    },
)
