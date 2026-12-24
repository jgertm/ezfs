"""Measure an airport and expose its buildings, lights, paving and runway records."""

load("//landmark:defs.bzl", "aerodrome", "airport", "faa_airport", "osm_extract")

def airport_landmark(name, ident, lidar, survey, terrain_blocks, taxiway_width_ft = "", beacon_obstacle = ""):
    """An airport as a landmark.

    Its pavement and paint are meshes laid on the `bay_area` terrain,
    drawn with its landmark (landmark/src/paving.rs), on its
    `terrain_blocks` alone, `<x>,<y>` of level 8: what the steps that lay
    it read, so that another airport's carve lays it again not."""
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
    native.filegroup(
        name = name + "_carve",
        srcs = [":" + name + "_airport"],
        output_group = "carve",
        visibility = ["//assets/terrain:__pkg__"],
    )
    aerodrome(
        name = name,
        airport = ":" + name + "_airport",
        terrain = "//assets/terrain:bay_area",
        leaf_level = 13,
        visibility = ["//visibility:public"],
    )
    for group in ["plan", "pavement", "entry", "runways", "ownership"]:
        native.filegroup(
            name = name + "_" + group,
            srcs = [":" + name],
            output_group = group,
            visibility = ["//visibility:public"] if group in ["pavement", "runways"] else ["//visibility:private"],
        )

def _record_airport_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".airport.json")
    args = ctx.actions.args()
    args.add("record-airport")
    args.add("--record", ctx.file.record)
    args.add("--geoid18", ctx.file.geoid18)
    args.add("--out", out)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.record, ctx.file.geoid18],
        outputs = [out],
        mnemonic = "RecordAirport",
        progress_message = "Making %{label} from its record",
    )
    return [DefaultInfo(files = depset([out]))]

_record_airport = rule(
    implementation = _record_airport_impl,
    doc = """An airport from its record alone: `<name>.airport.json` (landmark/src/airport.rs), no map, no lidar.""",
    attrs = {
        "record": attr.label(mandatory = True, allow_single_file = [".json"], doc = "The airport's `faa_airport`."),
        "geoid18": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "_surveyor": attr.label(default = "//surveyor:surveyor_airport", executable = True, cfg = "exec"),
    },
)

def record_only_airport(name, ident, terrain_blocks):
    """An airport drawn from its record alone, where there is no survey of
    it: its paved runways as published, their paint by the FAA's rules,
    the lights the record names, laid on the `bay_area` terrain as a
    surveyed airport's are. The same targets as `airport_landmark`'s."""
    faa_airport(name = name + "_record", src = "@faa_nasr//:apt", ident = ident)
    _record_airport(
        name = name + "_airport",
        record = ":" + name + "_record",
        geoid18 = "@geoids//:geoid18",
        visibility = ["//visibility:public"],
    )
    aerodrome(
        name = name,
        airport = ":" + name + "_airport",
        terrain = "//assets/terrain:bay_area",
        terrain_blocks = terrain_blocks,
        leaf_level = 13,
        visibility = ["//visibility:public"],
    )
    for group in ["plan", "pavement", "entry", "runways", "ownership"]:
        native.filegroup(
            name = name + "_" + group,
            srcs = [":" + name],
            output_group = group,
            visibility = ["//visibility:public"] if group in ["pavement", "runways"] else ["//visibility:private"],
        )

def drawn_airports(airports):
    """Each airport of `airports` (airports.bzl), surveyed or from its
    record alone."""
    for name, airport in airports.items():
        if "lidar" in airport:
            airport_landmark(name = name, **airport)
        else:
            record_only_airport(name = name, ident = airport["ident"], terrain_blocks = airport["terrain_blocks"])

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
