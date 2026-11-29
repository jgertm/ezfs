"""Measure an airport and expose its buildings, lights, paving and runway records."""

load("//landmark:defs.bzl", "aerodrome", "airport", "faa_airport", "osm_extract")

def airport_landmark(name, ident, lidar, survey, taxiway_width_ft = "", beacon_obstacle = ""):
    """An airport as a landmark.

    Its pavement and paint are meshes laid on the `bay_area` terrain,
    drawn with its landmark (landmark/src/paving.rs)."""
    osm_extract(name = name + "_map")
    faa_airport(name = name + "_record", src = "@faa_nasr//:apt", ident = ident)
    airport(
        name = name + "_airport",
        geoid18 = "@geoids//:geoid18",
        lidar = [lidar],
        osm = ":" + name + "_map",
        record = ":" + name + "_record",
        survey = survey,
        tags = ["cpu:8"],
        taxiway_width_ft = taxiway_width_ft,
        beacon_obstacle = beacon_obstacle,
        obstacles = "@faa_dof//:california" if beacon_obstacle else None,
        visibility = ["//visibility:public"],
    )
    aerodrome(
        name = name,
        airport = ":" + name + "_airport",
        terrain = "//assets/terrain:bay_area",
        leaf_level = 13,
        visibility = ["//visibility:public"],
    )
    for group in ["plan", "pavement", "entry", "runways"]:
        native.filegroup(
            name = name + "_" + group,
            srcs = [":" + name],
            output_group = group,
            visibility = ["//visibility:public"] if group in ["pavement", "runways"] else ["//visibility:private"],
        )

def _airport_index_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    tables = {f.basename: f for f in ctx.files.src}
    roots = [f for f in ctx.files.terrain if f.basename == "terrain.json"]
    if len(roots) != 1:
        fail("%s: no one terrain.json among the terrain's files" % ctx.attr.terrain.label)
    args = ctx.actions.args()
    args.add("--base", tables["APT_BASE.csv"])
    args.add("--runways", tables["APT_RWY.csv"])
    args.add("--ends", tables["APT_RWY_END.csv"])
    args.add("--geoid18", ctx.file.geoid18)
    args.add("--terrain", roots[0])
    args.add("--out", out)
    ctx.actions.run(
        executable = ctx.executable._gazetteer,
        arguments = [args],
        inputs = ctx.files.src + [ctx.file.geoid18, roots[0]],
        outputs = [out],
        mnemonic = "AirportIndex",
        progress_message = "Indexing the airports flights can start at",
    )
    return [DefaultInfo(files = depset([out]))]

airport_index = rule(
    implementation = _airport_index_impl,
    doc = """The airports flights can start at, by location indicator: `<name>.json` (session/src/index.rs).""",
    attrs = {
        "src": attr.label(mandatory = True, allow_files = [".csv"], doc = "The tables of one cycle: APT_BASE.csv, APT_RWY.csv and APT_RWY_END.csv."),
        "geoid18": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "terrain": attr.label(mandatory = True, doc = "The terrain's index, whose root says which tiles the build ships."),
        "_gazetteer": attr.label(default = "//gazetteer", executable = True, cfg = "exec"),
    },
)
