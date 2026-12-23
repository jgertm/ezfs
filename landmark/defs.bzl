"""Builds what is known of landmarks from source data: the surveyor's rules.

`landmark/src/` documents the files these write.
"""

def _bounds(ctx):
    if len(ctx.attr.bounds) != 4:
        fail("bounds are south, west, north, east")
    return "--bounds=" + ",".join(ctx.attr.bounds)

def _regional_maps_impl(ctx):
    args = ctx.actions.args()
    args.add("osm-extracts")
    for out in ctx.outputs.outs:
        name = out.basename.removesuffix(".osm.json")
        args.add("--area=" + ctx.attr.boxes[name])
        args.add("--out", out)
    args.add(ctx.file.src)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.src],
        outputs = ctx.outputs.outs,
        mnemonic = "OsmExtract",
        progress_message = "Cutting the regional OpenStreetMap extracts",
    )

_regional_maps = rule(
    implementation = _regional_maps_impl,
    attrs = {
        "src": attr.label(mandatory = True, allow_single_file = [".pbf"]),
        "boxes": attr.string_dict(mandatory = True),
        "outs": attr.output_list(mandatory = True),
        "_surveyor": attr.label(default = "//surveyor:surveyor_map", executable = True, cfg = "exec"),
    },
)

def regional_maps(name, src, boxes, **kwargs):
    _regional_maps(
        name = name,
        src = src,
        boxes = boxes,
        outs = ["maps/" + key + ".osm.json" for key in sorted(boxes)],
        **kwargs
    )

def _map_file_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".osm.json")
    ctx.actions.symlink(output = out, target_file = ctx.file.src)
    return [DefaultInfo(files = depset([out]))]

_map_file = rule(
    implementation = _map_file_impl,
    attrs = {"src": attr.label(mandatory = True, allow_single_file = True)},
)

def osm_extract(name, **kwargs):
    """Expose the regional extract at the existing package-relative path."""
    _map_file(name = name, src = "//assets/landmarks:maps/" + name + ".osm.json", **kwargs)

def _osm_census_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".census.json")
    args = ctx.actions.args()
    args.add("osm-census")
    if ctx.attr.bounds:
        args.add(_bounds(ctx))
    args.add("--out", out)
    args.add(ctx.file.src)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.src],
        outputs = [out],
        mnemonic = "OsmCensus",
        progress_message = "Counting the landmarks of %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

osm_census = rule(
    implementation = _osm_census_impl,
    doc = """How many things of each kind that could be a landmark OpenStreetMap has in a box, or in the whole file: `<name>.census.json`.""",
    attrs = {
        "src": attr.label(mandatory = True, allow_single_file = [".pbf"]),
        "bounds": attr.string_list(doc = "South, west, north and east edges, degrees."),
        "_surveyor": attr.label(default = "//surveyor:surveyor_map", executable = True, cfg = "exec"),
    },
)

def _nbi_record_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".nbi.json")
    args = ctx.actions.args()
    args.add("nbi-record")
    args.add("--year", ctx.attr.year)
    args.add("--structure", ctx.attr.structure)
    args.add("--out", out)
    args.add(ctx.file.src)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.src],
        outputs = [out],
        mnemonic = "NbiRecord",
        progress_message = "Finding %{label} in the National Bridge Inventory",
    )
    return [DefaultInfo(files = depset([out]))]

nbi_record = rule(
    implementation = _nbi_record_impl,
    doc = """One bridge's record in the National Bridge Inventory: `<name>.nbi.json`.""",
    attrs = {
        "src": attr.label(mandatory = True, allow_single_file = [".txt"], doc = "A state's delimited file."),
        "year": attr.int(mandatory = True, doc = "The year of the inventory `src` is."),
        "structure": attr.string(mandatory = True, doc = "The structure number, item 8; blanks do not count."),
        "_surveyor": attr.label(default = "//surveyor:surveyor_records", executable = True, cfg = "exec"),
    },
)

def _bridge_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".bridge.json")
    inputs = [ctx.file.osm, ctx.file.geoid18] + ctx.files.lidar
    args = ctx.actions.args()
    args.add("bridge")
    args.add("--name", ctx.attr.title)
    args.add("--osm", ctx.file.osm)
    args.add_joined("--carriageways", ctx.attr.carriageways, join_with = ",")
    if ctx.attr.paths:
        args.add_joined("--paths", ctx.attr.paths, join_with = ",")
    if ctx.file.inventory:
        args.add("--inventory", ctx.file.inventory)
        inputs.append(ctx.file.inventory)
    args.add("--geoid18", ctx.file.geoid18)
    args.add("--survey", ctx.attr.survey)
    if ctx.attr.pole_class:
        args.add("--pole-class", ctx.attr.pole_class)
    args.add("--step", ctx.attr.step)
    args.add("--approach", ctx.attr.approach)
    args.add("--out", out)
    args.add_all(ctx.files.lidar)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = inputs,
        outputs = [out],
        mnemonic = "MeasureBridge",
        progress_message = "Measuring %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

bridge = rule(
    implementation = _bridge_impl,
    doc = """A girder bridge as measured: `<name>.bridge.json`.

The mapped carriageways say where to look, the lidar's bridge-deck
returns where the deck is, and the inventory what cannot be seen. The
lidar must be in NAD 83(2011) with NAVD 88 heights by GEOID18, and must
classify bridge decks.""",
    attrs = {
        "title": attr.string(mandatory = True, doc = "The bridge's name."),
        "osm": attr.label(mandatory = True, allow_single_file = [".json"], doc = "An `osm_extract` with the bridge in it."),
        "carriageways": attr.string_list(
            mandatory = True,
            doc = "The OpenStreetMap ways of the bridge's carriageways. Stations grow in the direction of the first.",
        ),
        "paths": attr.string_list(doc = "Other ways that run over the bridge, to be listed with their offsets."),
        "inventory": attr.label(allow_single_file = [".json"], doc = "The bridge's `nbi_record`."),
        "lidar": attr.label_list(mandatory = True, allow_files = [".laz", ".las"]),
        "survey": attr.string(mandatory = True, doc = "The lidar survey's name."),
        "pole_class": attr.int(doc = "The survey's own class for poles, if it has one."),
        "geoid18": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "step": attr.string(default = "5", doc = "Metres between sections."),
        "approach": attr.string(default = "50", doc = "Metres of road described before and after the deck."),
        "_surveyor": attr.label(default = "//surveyor:surveyor_bridge", executable = True, cfg = "exec"),
    },
)

def _bridge_profile_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".profile.json")
    args = ctx.actions.args()
    args.add("profile")
    args.add("--bridge", ctx.file.bridge)
    args.add("--geoid18", ctx.file.geoid18)
    args.add("--survey", ctx.attr.survey)
    args.add("--out", out)
    args.add_all(ctx.files.lidar)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.bridge, ctx.file.geoid18] + ctx.files.lidar,
        outputs = [out],
        mnemonic = "BridgeProfile",
        progress_message = "Taking the profile of %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

bridge_profile = rule(
    implementation = _bridge_profile_impl,
    doc = """The height of a measured bridge's deck in another survey, to hold the first to: `<name>.profile.json`.""",
    attrs = {
        "bridge": attr.label(mandatory = True, allow_single_file = [".json"], doc = "A `bridge`."),
        "lidar": attr.label_list(mandatory = True, allow_files = [".laz", ".las"]),
        "survey": attr.string(mandatory = True),
        "geoid18": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "_surveyor": attr.label(default = "//surveyor:surveyor_bridge", executable = True, cfg = "exec"),
    },
)

def _faa_airport_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".faa.json")
    tables = {f.basename: f for f in ctx.files.src}
    args = ctx.actions.args()
    args.add("faa-airport")
    args.add("--ident", ctx.attr.ident)
    args.add("--base", tables["APT_BASE.csv"])
    args.add("--runways", tables["APT_RWY.csv"])
    args.add("--ends", tables["APT_RWY_END.csv"])
    args.add("--out", out)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = ctx.files.src,
        outputs = [out],
        mnemonic = "FaaAirport",
        progress_message = "Finding %{label} in the FAA's airport data",
    )
    return [DefaultInfo(files = depset([out]))]

faa_airport = rule(
    implementation = _faa_airport_impl,
    doc = """One airport's record in the FAA's airport data: `<name>.faa.json` (landmark/src/faa.rs).""",
    attrs = {
        "src": attr.label(mandatory = True, allow_files = [".csv"], doc = "The tables of one cycle: APT_BASE.csv, APT_RWY.csv and APT_RWY_END.csv."),
        "ident": attr.string(mandatory = True, doc = "The FAA's identifier for the airport: PAO."),
        "_surveyor": attr.label(default = "//surveyor:surveyor_records", executable = True, cfg = "exec"),
    },
)

def _airport_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".airport.json")
    carve = ctx.actions.declare_file(ctx.label.name + ".carve.json")

    # Each file of the survey sorted into the airport's grid by a step of
    # its own, cached by itself: the file, the record and the map the
    # airport's frame is made from, and GEOID18 (`airport-tile`). The
    # survey then adds them together, exactly (surveyor/src/grid.rs,
    # `Partial`).
    cells = []
    for lidar in ctx.files.lidar:
        partial = ctx.actions.declare_file("%s_cells/%s.cells" % (ctx.label.name, lidar.basename))
        tile = ctx.actions.args()
        tile.add("airport-tile")
        tile.add("--record", ctx.file.record)
        tile.add("--osm", ctx.file.osm)
        tile.add("--geoid18", ctx.file.geoid18)
        tile.add("--out", partial)
        tile.add(lidar)
        ctx.actions.run(
            executable = ctx.executable._surveyor,
            arguments = [tile],
            inputs = [ctx.file.record, ctx.file.osm, ctx.file.geoid18, lidar],
            outputs = [partial],
            execution_requirements = {"cpu:8": ""},
            mnemonic = "AirportTile",
            progress_message = "Sorting %s into the grid of %%{label}" % lidar.basename,
        )
        cells.append(partial)

    args = ctx.actions.args()
    args.add("airport")
    args.add("--record", ctx.file.record)
    args.add("--osm", ctx.file.osm)
    args.add("--geoid18", ctx.file.geoid18)
    args.add("--survey", ctx.attr.survey)
    if ctx.attr.unclassified_roof_accuracy:
        args.add_all("--unclassified-roof-accuracy", ctx.attr.unclassified_roof_accuracy)
    if ctx.attr.taxiway_width_ft:
        args.add("--taxiway-width-ft", ctx.attr.taxiway_width_ft)
    if ctx.file.obstacles:
        args.add("--obstacles", ctx.file.obstacles)
        args.add("--beacon-obstacle", ctx.attr.beacon_obstacle)
    args.add("--out", out)
    args.add("--carve-out", carve)
    args.add("--carve-level", ctx.attr.carve_level)
    args.add_all(cells)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.record, ctx.file.osm, ctx.file.geoid18] + cells + ctx.files.obstacles,
        outputs = [out, carve],
        execution_requirements = {"cpu:8": ""},
        mnemonic = "MeasureAirport",
        progress_message = "Measuring %{label}",
    )
    return [DefaultInfo(files = depset([out])), OutputGroupInfo(carve = depset([carve]))]

airport = rule(
    implementation = _airport_impl,
    doc = """An airport as measured: `<name>.airport.json` (landmark/src/airport.rs).

The record says where the runways are, the lidar where the pavement is
and how tall the buildings are, the map where the taxiways, buildings
and fixed objects are. The lidar must be in NAD 83(2011) with NAVD 88
heights by GEOID18. Its output group `carve` is its pavement as a carve
of the terrain, `<name>.carve.json` (`terrain::Carve`), on the lattice
of `carve_level`.""",
    attrs = {
        "carve_level": attr.int(default = 13, doc = "The finest level of the terrain the airport is carved into."),
        "unclassified_roof_accuracy": attr.string_list(doc = "Horizontal 95% error and vertical RMSE in metres, for surveys without building labels."),
        "taxiway_width_ft": attr.string(),
        "beacon_obstacle": attr.string(),
        "obstacles": attr.label(allow_single_file = True),
        "record": attr.label(mandatory = True, allow_single_file = [".json"], doc = "The airport's `faa_airport`."),
        "osm": attr.label(mandatory = True, allow_single_file = [".json"], doc = "An `osm_extract` with the airport in it."),
        "lidar": attr.label_list(mandatory = True, allow_files = [".laz", ".las"]),
        "survey": attr.string(mandatory = True, doc = "The lidar survey's name."),
        "geoid18": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "_surveyor": attr.label(default = "//surveyor:surveyor_airport", executable = True, cfg = "exec"),
    },
)

def _airport_heights_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".heights.json")
    args = ctx.actions.args()
    args.add("airport-heights")
    args.add("--airport", ctx.file.airport)
    args.add("--geoid18", ctx.file.geoid18)
    args.add("--survey", ctx.attr.survey)
    args.add("--out", out)
    args.add_all(ctx.files.lidar)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.airport, ctx.file.geoid18] + ctx.files.lidar,
        outputs = [out],
        mnemonic = "AirportHeights",
        progress_message = "Taking the runway heights of %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

airport_heights = rule(
    implementation = _airport_heights_impl,
    doc = """The heights of a measured airport's runways in another survey, to hold the first to: `<name>.heights.json`.""",
    attrs = {
        "airport": attr.label(mandatory = True, allow_single_file = [".json"], doc = "An `airport`."),
        "lidar": attr.label_list(mandatory = True, allow_files = [".laz", ".las"]),
        "survey": attr.string(mandatory = True),
        "geoid18": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "_surveyor": attr.label(default = "//surveyor:surveyor_airport", executable = True, cfg = "exec"),
    },
)

def _lidar_pictures_impl(ctx):
    outs = {kind: ctx.actions.declare_file("{}.{}.png".format(ctx.label.name, kind)) for kind in ["intensity", "height", "classes"]}
    args = ctx.actions.args()
    args.add("lidar-pictures")
    args.add("--centre=" + ",".join(ctx.attr.centre))
    args.add("--reach=" + ",".join(ctx.attr.reach))
    args.add("--cell", ctx.attr.cell)
    args.add("--geoid18", ctx.file.geoid18)
    for kind, out in outs.items():
        args.add("--" + kind, out)
    args.add_all(ctx.files.lidar)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.geoid18] + ctx.files.lidar,
        outputs = outs.values(),
        mnemonic = "LidarPictures",
        progress_message = "Drawing the lidar of %{label}",
    )
    return [DefaultInfo(files = depset(outs.values()))]

lidar_pictures = rule(
    implementation = _lidar_pictures_impl,
    doc = """Pictures of what a lidar survey has of a place, north up, for people to look at:
`<name>.intensity.png`, `<name>.height.png` and `<name>.classes.png` (surveyor/src/pictures.rs).""",
    attrs = {
        "centre": attr.string_list(mandatory = True, doc = "Latitude and longitude of the middle, degrees."),
        "reach": attr.string_list(mandatory = True, doc = "How far the pictures reach east and west, and north and south, of it, m."),
        "cell": attr.string(default = "0.5", doc = "A pixel's side, m."),
        "lidar": attr.label_list(mandatory = True, allow_files = [".laz", ".las"]),
        "geoid18": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "_surveyor": attr.label(default = "//surveyor:surveyor_airport", executable = True, cfg = "exec"),
    },
)

def _spans_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".spans.json")
    args = ctx.actions.args()
    args.add("spans")
    args.add(_bounds(ctx))
    args.add("--jurisdiction", ctx.attr.jurisdiction)
    args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
    args.add("--leaf-level", ctx.attr.leaf_level)
    args.add("--inventory", ctx.file.inventory)
    args.add("--year", ctx.attr.year)
    args.add("--geoid18", ctx.file.geoid18)
    if ctx.files.lidar:
        args.add("--survey", ctx.attr.survey)
    if ctx.file.cable_spans:
        args.add("--cable-spans", ctx.file.cable_spans)
    args.add_all(ctx.files.profiles, before_each = "--profile")
    for landmark in ctx.files.landmarks:
        args.add("--landmark", landmark)
    args.add("--out", out)
    args.add("--osm", ctx.file.src)
    args.add_all(ctx.files.lidar)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.src, ctx.file.inventory, ctx.file.geoid18] + ctx.files.terrain + ctx.files.lidar + ctx.files.landmarks + ctx.files.profiles + ctx.files.cable_spans,
        outputs = [out],
        mnemonic = "MeasureSpans",
        progress_message = "Finding and measuring the bridges of %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

spans = rule(
    implementation = _spans_impl,
    doc = """Every bridge deck the map has in a box, as the map, the terrain, the inventory
and lidar measure it: `<name>.spans.json` (landmark/src/span.rs).""",
    attrs = {
        "src": attr.label(mandatory = True, allow_single_file = [".pbf"]),
        "bounds": attr.string_list(mandatory = True, doc = "South, west, north and east edges, degrees."),
        "jurisdiction": attr.string(mandatory = True, doc = "Whose standards the roads were built to: road/src/rules.rs."),
        "terrain": attr.label(mandatory = True, doc = "A terrain set (`terrain_tiles`): its block directories."),
        "leaf_level": attr.int(mandatory = True, doc = "The terrain set's finest level."),
        "inventory": attr.label(mandatory = True, allow_single_file = [".txt"], doc = "A state's delimited file of the National Bridge Inventory."),
        "year": attr.int(mandatory = True),
        "geoid18": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "lidar": attr.label_list(allow_files = [".laz", ".las"], doc = "Lidar that classifies bridge decks, in NAD 83(2011) with NAVD 88 heights by GEOID18."),
        "survey": attr.string(doc = "The lidar survey's name."),
        "cable_spans": attr.label(allow_single_file = [".json"], doc = "Published span lengths for mapped outlines that also include approach viaducts."),
        "profiles": attr.label_list(allow_files = [".json"], doc = "A surveyed surface shared by all its carriageways."),
        "landmarks": attr.label_list(allow_files = [".json"], doc = "Measured bridges (`bridge`) that are landmarks of their own: every deck that carries one of their ways is left to them."),
        "_surveyor": attr.label(default = "//surveyor:surveyor_spans", executable = True, cfg = "exec"),
    },
)

def _bridge_tiles_impl(ctx):
    name = ctx.label.name
    out = ctx.actions.declare_directory(name)
    root = ctx.actions.declare_file(ctx.attr.root)
    summaries = ctx.actions.declare_file(name + ".summaries.json")
    report = ctx.actions.declare_file(name + ".report.json")
    carve = ctx.actions.declare_file(name + ".carve.json")
    clear = ctx.actions.declare_file(name + ".clear.json")
    args = ctx.actions.args()
    args.add("spans")
    args.add("--spans", ctx.file.spans)
    args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
    args.add("--leaf-level", ctx.attr.leaf_level)
    args.add("--carve", carve)
    args.add("--clear", clear)
    args.add("--out", out.path)
    args.add("--dir", out.short_path)
    args.add("--root", root)
    args.add("--summaries", summaries)
    args.add("--report", report)
    ctx.actions.run(
        executable = ctx.executable._modeller,
        arguments = [args],
        inputs = [ctx.file.spans] + ctx.files.terrain,
        outputs = [out, root, summaries, report, carve, clear],
        mnemonic = "BridgeTiles",
        progress_message = "Making the bridges of %{label}",
    )
    return [
        DefaultInfo(files = depset([root, out])),
        OutputGroupInfo(root = depset([root]), tiles = depset([out]), summaries = depset([summaries]), report = depset([report]), carve = depset([carve]), clear = depset([clear])),
    ]

bridge_tiles = rule(
    implementation = _bridge_tiles_impl,
    doc = """Every deck of a `spans`, planned, made and filed into the tree the page draws
them from: `<name>/<level>/<x>/<y>.brg` and its root (landmark/src/bridges.rs).

Output groups: `root`, the root alone; `tiles`, the directory; `summaries`,
`<name>.summaries.json`, what each deck's plan comes to; `report`,
`<name>.report.json`, what was made and how large; `carve`,
`<name>.carve.json`, the terrain shaped to the approaches and kept under
the decks, for every block of the terrain set; `clear`,
`<name>.clear.json`, where no tree stands (landmark/vegetation/clear.rs).
landmark/src/viaduct.rs
and landmark/src/embankment.rs have the rules.""",
    attrs = {
        "spans": attr.label(mandatory = True, allow_single_file = [".json"], doc = "A `spans`."),
        "terrain": attr.label(mandatory = True, doc = "The terrain set (`terrain_tiles`) as cut, before any carve: its block directories."),
        "leaf_level": attr.int(mandatory = True, doc = "The terrain set's finest level."),
        "root": attr.string(default = "bridges.json"),
        "_modeller": attr.label(default = "//modeller:modeller_spans", executable = True, cfg = "exec"),
    },
)

LandmarkInfo = provider(
    doc = "A landmark the page can draw.",
    fields = {
        "ownership": "Build-only OSM ways and relations drawn by this landmark.",
        "entry": "Its entry for the list of landmarks, a File.",
        "meshes": "The files its entry names: its mesh at each level of detail, and its sheet of paint if it has one.",
    },
)

def _ownership(ctx, source, kind):
    out = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    args = ctx.actions.args()
    args.add("--source", source)
    args.add("--kind", kind)
    args.add("--out", out)
    ctx.actions.run(
        executable = ctx.executable._ownership_tool,
        arguments = [args],
        inputs = [source],
        outputs = [out],
        mnemonic = "LandmarkOwnership",
    )
    return out

def _girder_bridge_impl(ctx):
    name = ctx.label.name
    plan = ctx.actions.declare_file(name + ".plan.json")
    entry = ctx.actions.declare_file(name + ".landmark.json")
    meshes = [ctx.actions.declare_file("%s.%d.lmk" % (name, n)) for n in range(len(ctx.attr.tolerances))]
    lights = ctx.actions.declare_file(name + ".lights.json")
    args = ctx.actions.args()
    args.add("girder-bridge")
    args.add("--lights", lights)
    args.add("--lights-path", lights.short_path)
    args.add("--bridge", ctx.file.bridge)
    args.add("--plan", plan)
    args.add("--entry", entry)
    args.add_joined("--tolerances", ctx.attr.tolerances, join_with = ",")
    args.add_joined("--out", meshes, join_with = ",")

    # Where the site serves a file: its path from the workspace's root.
    args.add_joined("--path", [mesh.short_path for mesh in meshes], join_with = ",")
    if ctx.attr.terrain:
        args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
        args.add("--leaf-level", ctx.attr.leaf_level)
    ctx.actions.run(
        executable = ctx.executable._modeller,
        arguments = [args],
        inputs = [ctx.file.bridge] + ctx.files.terrain,
        outputs = [plan, entry, lights] + meshes,
        mnemonic = "GirderBridge",
        progress_message = "Making %{label}",
    )
    ownership = _ownership(ctx, ctx.file.bridge, "bridge")
    return [
        DefaultInfo(files = depset(meshes + [lights])),
        OutputGroupInfo(ownership = depset([ownership]), plan = depset([plan]), entry = depset([entry]), lights = depset([lights])),
        LandmarkInfo(entry = entry, ownership = ownership, meshes = meshes + [lights]),
    ]

girder_bridge = rule(
    implementation = _girder_bridge_impl,
    doc = """A girder bridge's shape, from its description: `<name>.<level>.lmk` for each tolerance.

Beside the meshes, in output groups of their own: `plan`, `<name>.plan.json`,
the description with what it leaves open filled by rules, each number
with what it rests on; and `entry`, `<name>.landmark.json`, for
`landmark_index`. `landmark/src/girder.rs` has the rules.""",
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "bridge": attr.label(mandatory = True, allow_single_file = [".json"], doc = "A `bridge`."),
        "tolerances": attr.string_list(
            # Each four times the one before: a level serves from where
            # its tolerance is a pixel to where the next one's is.
            default = ["0.1", "0.4", "1.6", "6.4", "25.6"],
            doc = "How far each level of detail may be from the finest, m, finest first.",
        ),
        "terrain": attr.label(doc = "The terrain set (`terrain_tiles`) the page draws around it: the deck's ends are eased to the road on its ground."),
        "leaf_level": attr.int(doc = "The terrain set's finest level."),
        "_modeller": attr.label(default = "//modeller:modeller_girders", executable = True, cfg = "exec"),
    },
)

def _aerodrome_impl(ctx):
    name = ctx.label.name
    plan = ctx.actions.declare_file(name + ".plan.json")
    # The entry as modelled, without the pavement where it is laid after.
    entry = ctx.actions.declare_file(name + ("_levels/models.json" if ctx.attr.terrain else ".landmark.json"))
    pavement = ctx.actions.declare_file(name + ".pavement.json")
    lights = ctx.actions.declare_file(name + ".lights.json")
    runways = ctx.actions.declare_file(name + ".runways.json")
    meshes = [ctx.actions.declare_file("%s.%d.lmk" % (name, n)) for n in range(len(ctx.attr.tolerances))]
    args = ctx.actions.args()
    args.add("airport")
    args.add("--airport", ctx.file.airport)
    args.add("--plan", plan)
    args.add("--entry", entry)
    args.add("--pavement", pavement)
    args.add("--lights", lights)
    args.add("--lights-path", lights.short_path)
    args.add("--runways", runways)
    args.add_joined("--tolerances", ctx.attr.tolerances, join_with = ",")
    args.add_joined("--out", meshes, join_with = ",")
    args.add_joined("--path", [mesh.short_path for mesh in meshes], join_with = ",")
    ctx.actions.run(
        executable = ctx.executable._modeller,
        arguments = [args],
        inputs = [ctx.file.airport],
        outputs = [plan, entry, pavement, lights, runways] + meshes,
        mnemonic = "Aerodrome",
        progress_message = "Making %{label}",
    )
    pavings = []
    if ctx.attr.terrain:
        # Each level of the pavement laid by a step of its own, on the
        # blocks of terrain it lies on alone, and cached apart; then the
        # files made of them and the entry with them (`pave-join`).
        terrain = [
            block
            for block in ctx.files.terrain
            if not ctx.attr.terrain_blocks or [b for b in ctx.attr.terrain_blocks if block.basename.endswith("_" + b.replace(",", "_"))]
        ]
        if not terrain:
            fail("no block of %s is among terrain_blocks %s" % (ctx.attr.terrain.label, ctx.attr.terrain_blocks))
        laid, same = [], []
        for n in range(len(ctx.attr.tolerances)):
            level = ctx.actions.declare_file("%s_levels/%d.pav" % (name, n))
            finer = ctx.actions.declare_file("%s_levels/%d.same" % (name, n))
            level_args = ctx.actions.args()
            level_args.add("pave-level")
            level_args.add("--pavement", pavement)
            level_args.add_joined("--terrain", terrain, join_with = ",", expand_directories = False)
            level_args.add("--leaf-level", ctx.attr.leaf_level)
            level_args.add_joined("--tolerances", ctx.attr.tolerances, join_with = ",")
            level_args.add("--level", n)
            level_args.add("--out", level)
            level_args.add("--same", finer)
            ctx.actions.run(
                executable = ctx.executable._modeller,
                arguments = [level_args],
                inputs = [pavement] + terrain,
                outputs = [level, finer],
                execution_requirements = {"cpu:8": ""},
                mnemonic = "PaveLevel",
                progress_message = "Laying level %d of the pavement of %%{label}" % n,
            )
            laid.append(level)
            same.append(finer)
        # Its far field: the pavement's cover over its plan, and the mesh
        # the page draws it on (`landmark_paving::far_field`).
        far_field = ctx.actions.declare_file(name + ".far")
        far_mesh = ctx.actions.declare_file(name + ".far.pav")
        far_args = ctx.actions.args()
        far_args.add("pave-far")
        far_args.add("--pavement", pavement)
        far_args.add_joined("--terrain", terrain, join_with = ",", expand_directories = False)
        far_args.add("--leaf-level", ctx.attr.leaf_level)
        far_args.add_joined("--tolerances", ctx.attr.tolerances, join_with = ",")
        far_args.add("--field", far_field)
        far_args.add("--mesh", far_mesh)
        ctx.actions.run(
            executable = ctx.executable._modeller,
            arguments = [far_args],
            inputs = [pavement] + terrain,
            outputs = [far_field, far_mesh],
            execution_requirements = {"cpu:8": ""},
            mnemonic = "PaveFar",
            progress_message = "Laying the far field of the pavement of %{label}",
        )
        pavings = [ctx.actions.declare_file("%s.%d.pav" % (name, n)) for n in range(len(ctx.attr.tolerances))]
        laid_entry = ctx.actions.declare_file(name + ".landmark.json")
        join = ctx.actions.args()
        join.add("pave-join")
        join.add("--entry", entry)
        join.add_joined("--laid", laid, join_with = ",")
        join.add_joined("--same", same, join_with = ",")
        join.add("--out", laid_entry)
        join.add_joined("--pavement-out", pavings, join_with = ",")
        join.add_joined("--pavement-path", [paving.short_path for paving in pavings], join_with = ",")
        join.add("--far-field", far_field)
        join.add("--far-mesh", far_mesh)
        join.add("--far-field-path", far_field.short_path)
        join.add("--far-mesh-path", far_mesh.short_path)
        ctx.actions.run(
            executable = ctx.executable._modeller,
            arguments = [join],
            inputs = [entry, far_field, far_mesh] + laid + same,
            outputs = [laid_entry] + pavings,
            mnemonic = "PaveJoin",
            progress_message = "Writing the pavement of %{label}",
        )
        entry = laid_entry
        pavings = pavings + [far_field, far_mesh]
    ownership = _ownership(ctx, plan, "airport")
    return [
        DefaultInfo(files = depset(meshes + pavings + [runways, lights])),
        OutputGroupInfo(ownership = depset([ownership]), plan = depset([plan]), entry = depset([entry]), runways = depset([runways]), pavement = depset([pavement]), lights = depset([lights])),
        LandmarkInfo(entry = entry, ownership = ownership, meshes = meshes + pavings + [lights]),
    ]

aerodrome = rule(
    implementation = _aerodrome_impl,
    doc = """An airport as it is drawn, from its description: `<name>.<level>.lmk`, what
stands on it, for each tolerance; and `<name>.runways.json`, where flights start
(session/src/airport.rs).

Beside them, in output groups of their own: `plan`, `<name>.plan.json`, the
description with what it leaves open filled by rules, each number with what it
rests on; `entry`, `<name>.landmark.json`, for `landmark_index`; and `pavement`,
`<name>.pavement.json`, the pavement and the paint on it (landmark/src/pavement.rs),
which `road_tiles` cuts into the tiles of roads, where the terrain's shader draws it.
`landmark/src/aerodrome.rs` has the rules.""",
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "airport": attr.label(mandatory = True, allow_single_file = [".json"], doc = "An `airport`."),
        "tolerances": attr.string_list(
            default = ["0.1", "0.4", "1.6", "6.4", "25.6"],
            doc = "How far each level of detail may be from the finest, m, finest first.",
        ),
        "terrain": attr.label(doc = "The terrain set (`terrain_tiles`) the page draws the airport on: its pavement is laid on its finest ground, `<name>.<level>.pav` (landmark/src/paving.rs)."),
        "terrain_blocks": attr.string_list(doc = "The blocks of `terrain` the pavement lies on, `<x>,<y>`: what its steps read of it, so that a change to another block lays it again not. All of them if none are given."),
        "leaf_level": attr.int(doc = "The terrain set's finest level."),
        "_modeller": attr.label(default = "//modeller:modeller_airports", executable = True, cfg = "exec"),
    },
)

def _paved_impl(ctx):
    landmark = ctx.attr.landmark[LandmarkInfo]
    name = ctx.label.name
    entry = ctx.actions.declare_file(name + ".landmark.json")
    pavings = [ctx.actions.declare_file("%s.%d.pav" % (name, n)) for n in range(ctx.attr.levels)]
    args = ctx.actions.args()
    args.add("pave")
    args.add("--entry", landmark.entry)
    args.add("--pavement", ctx.file.pavement)
    args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
    args.add("--leaf-level", ctx.attr.leaf_level)
    args.add("--out", entry)
    args.add_joined("--pavement-out", pavings, join_with = ",")
    args.add_joined("--pavement-path", [paving.short_path for paving in pavings], join_with = ",")
    ctx.actions.run(
        executable = ctx.executable._modeller,
        arguments = [args],
        inputs = [landmark.entry, ctx.file.pavement] + ctx.files.terrain,
        outputs = [entry] + pavings,
        mnemonic = "Paving",
        progress_message = "Laying the pavement of %{label}",
    )
    return [
        DefaultInfo(files = depset(landmark.meshes + pavings)),
        LandmarkInfo(entry = entry, ownership = landmark.ownership, meshes = landmark.meshes + pavings),
    ]

paved = rule(
    implementation = _paved_impl,
    doc = """A landmark with what it lays on the ground, a `pavement.json` (landmark/src/pavement.rs),
laid as meshes on the terrain the page draws (landmark/src/paving.rs), a file to each of its levels:
`<name>.<level>.pav` and its entry with them.""",
    attrs = {
        "landmark": attr.label(mandatory = True, providers = [LandmarkInfo]),
        "pavement": attr.label(mandatory = True, allow_single_file = [".json"]),
        "levels": attr.int(mandatory = True, doc = "How many levels the landmark's entry has."),
        "terrain": attr.label(default = "//assets/terrain:bay_area", doc = "The terrain set (`terrain_tiles`) the page draws it on."),
        "leaf_level": attr.int(default = 13, doc = "The terrain set's finest level."),
        "_modeller": attr.label(default = "//modeller:modeller_airports", executable = True, cfg = "exec"),
    },
)

def _landmark_index_impl(ctx):
    out = ctx.actions.declare_file(ctx.attr.out)
    landmarks = [target[LandmarkInfo] for target in ctx.attr.landmarks]
    args = ctx.actions.args()
    args.add("index")
    args.add("--out", out)
    for lights in ctx.files.lights:
        args.add("--lights", lights)
        args.add("--lights-path", lights.short_path)
    # The region's lights, cut into tiles: fetched as each comes within
    # reach (landmark/src/index.rs).
    cells = ctx.actions.declare_directory(ctx.label.name + "_lights")
    args.add("--light-cells", cells.path)
    args.add("--light-cells-path", cells.short_path)
    # The same list in pages, which is what the page reads: the root
    # and a directory of pages (landmark/src/index.rs, "The pages").
    root = ctx.actions.declare_file("index.json")
    pages = ctx.actions.declare_directory(ctx.label.name + "_pages")
    args.add("--root", root)
    args.add("--pages", pages.path)
    args.add("--pages-path", pages.short_path)
    # The pavements' files: the landmarks' budgets count their chunks as
    # draws (landmark/src/budget.rs). The other meshes are not read.
    pavements = [mesh for landmark in landmarks for mesh in landmark.meshes if mesh.extension == "pav"]
    for pavement in pavements:
        args.add("--pavement", pavement)
        args.add("--pavement-path", pavement.short_path)
    args.add_all([landmark.entry for landmark in landmarks])
    ctx.actions.run(
        executable = ctx.executable._modeller,
        arguments = [args],
        inputs = [landmark.entry for landmark in landmarks] + ctx.files.lights + pavements,
        outputs = [out, cells, root, pages],
        mnemonic = "LandmarkIndex",
        progress_message = "Listing the landmarks of %{label}",
    )
    meshes = [mesh for landmark in landmarks for mesh in landmark.meshes]
    return [
        # The whole list, which the tests read, and everything else.
        DefaultInfo(files = depset([out, cells, root, pages] + meshes)),
        OutputGroupInfo(
            ownership = depset([landmark.ownership for landmark in landmarks]),
            # What the site serves: the paged list, not the whole.
            site = depset([cells, root, pages] + meshes),
            # The whole list alone.
            whole = depset([out]),
        ),
    ]

landmark_index = rule(
    implementation = _landmark_index_impl,
    doc = """The list of landmarks the page reads, and with it every mesh it names: what the site serves.""",
    attrs = {
        "landmarks": attr.label_list(mandatory = True, providers = [LandmarkInfo]),
        "lights": attr.label_list(allow_files = [".json"], doc = "Sets of lights that belong to no landmark: `obstacle_lights`."),
        "out": attr.string(default = "landmarks.json"),
        "_modeller": attr.label(default = "//modeller:modeller_index", executable = True, cfg = "exec"),
    },
)

def _obstacle_lights_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".lights.json")
    args = ctx.actions.args()
    args.add("obstacles")
    args.add_all(ctx.files.masts, before_each = "--masts")
    args.add_all(ctx.files.positions, before_each = "--positions")
    args.add_joined("--bounds", ctx.attr.bounds, join_with = ",")
    args.add("--name", ctx.attr.title)
    args.add("--out", out)
    args.add(ctx.file.src)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.src] + ctx.files.masts + ctx.files.positions,
        outputs = [out],
        mnemonic = "ObstacleLights",
        progress_message = "Lighting the obstacles of %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

obstacle_lights = rule(
    implementation = _obstacle_lights_impl,
    doc = """The obstruction lights of the obstacles in a box, from a state's file of the
FAA's Digital Obstacle File: `<name>.lights.json` (surveyor/src/dof.rs).""",
    attrs = {
        "positions": attr.label_list(allow_files = [".json"], doc = "Surveyed WGS 84 ECEF top positions by FAA obstacle number."),
        "masts": attr.label_list(allow_files = [".json"]),
        "src": attr.label(mandatory = True, allow_single_file = True, doc = "A state's file: `@faa_dof//:california`."),
        "bounds": attr.string_list(mandatory = True, doc = "South, west, north and east edges, degrees."),
        "title": attr.string(mandatory = True, doc = "What the set is called."),
        "_surveyor": attr.label(default = "//surveyor:surveyor_obstacles", executable = True, cfg = "exec"),
    },
)

def _mast_survey_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".masts.json")
    args = ctx.actions.args()
    args.add("masts")
    args.add("--osm", ctx.file.osm)
    args.add("--name", ctx.attr.title)
    args.add_joined("--nodes", ctx.attr.nodes, join_with = ",")
    args.add_joined("--obstacles", ctx.attr.obstacles, join_with = ",")
    args.add("--geoid18", ctx.file.geoid18)
    args.add("--out", out)
    args.add_all(ctx.files.lidar)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.osm, ctx.file.geoid18] + ctx.files.lidar,
        outputs = [out],
        mnemonic = "MastSurvey",
    )
    return [DefaultInfo(files = depset([out]))]

mast_survey = rule(
    implementation = _mast_survey_impl,
    attrs = {
        "title": attr.string(mandatory = True),
        "nodes": attr.string_list(mandatory = True),
        "obstacles": attr.string_list(mandatory = True),
        "osm": attr.label(allow_single_file = True, mandatory = True),
        "geoid18": attr.label(allow_single_file = True, mandatory = True),
        "lidar": attr.label_list(allow_files = True, mandatory = True),
        "_surveyor": attr.label(default = "//surveyor:surveyor_masts", executable = True, cfg = "exec"),
    },
)

def _surveyed_meshes_impl(ctx):
    name = ctx.label.name
    entry = ctx.actions.declare_file(name + ".landmark.json")
    meshes = [ctx.actions.declare_file("%s.%d.lmk" % (name, n)) for n in range(len(ctx.attr.tolerances))]
    args = ctx.actions.args()
    args.add("--survey", ctx.file.survey)
    if hasattr(ctx.attr, "kind"):
        args.add("--kind", ctx.attr.kind)
    if hasattr(ctx.attr, "storage_yard") and ctx.attr.storage_yard:
        args.add("--storage-yard", ctx.attr.storage_yard)
    args.add("--entry", entry)
    args.add_joined("--tolerances", ctx.attr.tolerances, join_with = ",")
    args.add_joined("--out", meshes, join_with = ",")
    args.add_joined("--path", [mesh.short_path for mesh in meshes], join_with = ",")
    lights = []
    if hasattr(ctx.attr, "light_set") and ctx.file.light_set:
        lights = [ctx.file.light_set]
        args.add("--lights", ctx.file.light_set)
        args.add("--lights-path", ctx.file.light_set.short_path)
    ctx.actions.run(
        executable = ctx.executable._modeller,
        arguments = [args],
        inputs = [ctx.file.survey] + lights,
        outputs = [entry] + meshes,
        mnemonic = ctx.attr._mnemonic,
    )
    ownership = _ownership(ctx, ctx.file.survey, ctx.attr._ownership_kind)
    return [
        DefaultInfo(files = depset(meshes + lights)),
        OutputGroupInfo(ownership = depset([ownership]), entry = depset([entry])),
        LandmarkInfo(entry = entry, ownership = ownership, meshes = meshes + lights),
    ]

lattice_masts = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "masts"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.1", "3.2"]),
        "_mnemonic": attr.string(default = "LatticeMasts"),
        "_modeller": attr.label(default = "//modeller:modeller_masts", executable = True, cfg = "exec"),
    },
)
rotundas = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "Rotundas"),
        "_modeller": attr.label(default = "//modeller:modeller_rotundas", executable = True, cfg = "exec"),
    },
)

stadium = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "Stadium"),
        "_modeller": attr.label(default = "//landmark/stadium:modeller_stadiums", executable = True, cfg = "exec"),
    },
)
roof_surfaces = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "light_set": attr.label(allow_single_file = [".json"]),
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.65", "3.2", "12.8", "32"]),
        "_mnemonic": attr.string(default = "RoofSurfaces"),
        "_modeller": attr.label(default = "//landmark/roofs:modeller_roofs", executable = True, cfg = "exec"),
    },
)
radome = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "Radome"),
        "_modeller": attr.label(default = "//landmark/radome:modeller_radomes", executable = True, cfg = "exec"),
    },
)

cantina = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "Cantina"),
        "_modeller": attr.label(default = "//landmark/cantina:modeller_cantina", executable = True, cfg = "exec"),
    },
)

berkeley = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "Berkeley"),
        "_modeller": attr.label(default = "//landmark/berkeley:modeller_berkeley", executable = True, cfg = "exec"),
    },
)

airship_hangar = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.4", "1.6", "6.4"]),
        "_mnemonic": attr.string(default = "AirshipHangar"),
        "_modeller": attr.label(default = "//landmark/airship:modeller_airship", executable = True, cfg = "exec"),
    },
)

full_scale_tunnel = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.4", "1.6", "6.4"]),
        "_mnemonic": attr.string(default = "FullScaleTunnel"),
        "_modeller": attr.label(default = "//landmark/nfac:modeller_nfac", executable = True, cfg = "exec"),
    },
)

highrises = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "Highrises"),
        "_modeller": attr.label(default = "//modeller:modeller_highrises", executable = True, cfg = "exec"),
    },
)

halls = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "Halls"),
        "_modeller": attr.label(default = "//modeller:modeller_halls", executable = True, cfg = "exec"),
    },
)

def _tunnel_impl(ctx):
    name = ctx.label.name
    entry = ctx.actions.declare_file(name + ".landmark.json")
    solid = ctx.actions.declare_file(name + ".solid.json")
    meshes = [ctx.actions.declare_file("%s.%d.lmk" % (name, n)) for n in range(len(ctx.attr.tolerances))]
    # The tunnel stands where the hall's mapped building stands, and owns it.
    ownership = _ownership(ctx, ctx.file.survey, "survey")
    args = ctx.actions.args()
    args.add("--survey", ctx.file.survey)
    args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
    args.add("--eastward-grade=" + ctx.attr.eastward_grade)
    args.add("--clear", ctx.attr.clear)
    args.add("--fascia-share", ctx.attr.fascia_share)
    args.add("--rib-pitch", ctx.attr.rib_pitch)
    args.add("--bays", ctx.attr.bays)
    args.add("--bridges", ctx.file.bridges)
    args.add("--bridge-summaries", ctx.file.bridge_summaries)
    args.add("--name", ctx.attr.title)
    args.add("--entry", entry)
    args.add("--solid", solid)
    args.add_joined("--tolerances", ctx.attr.tolerances, join_with = ",")
    args.add_joined("--out", meshes, join_with = ",")
    args.add_joined("--path", [mesh.short_path for mesh in meshes], join_with = ",")
    ctx.actions.run(
        executable = ctx.executable._modeller,
        arguments = [args],
        inputs = [ctx.file.survey, ctx.file.bridges, ctx.file.bridge_summaries] + ctx.files.terrain,
        outputs = [entry, solid] + meshes,
        mnemonic = "Tunnel",
        progress_message = "Modelling the tunnel %{label}",
    )
    return [
        DefaultInfo(files = depset(meshes + [solid])),
        OutputGroupInfo(ownership = depset([ownership]), entry = depset([entry]), solid = depset([solid])),
        LandmarkInfo(entry = entry, ownership = ownership, meshes = meshes + [solid]),
    ]

# A fly-through tunnel along a surveyed straight hall: a game element,
# drawn in place of the hall, whose mapped way it owns
# (landmark/tunnel/README.md). Its collision volume is `<name>.solid.json`.
tunnel = rule(
    implementation = _tunnel_impl,
    attrs = {
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "terrain": attr.label(mandatory = True),
        "bridges": attr.label(default = "//assets/bridges:bay_area", allow_single_file = True),
        "bridge_summaries": attr.label(default = "//assets/bridges:summaries", allow_single_file = True),
        "title": attr.string(mandatory = True),
        "eastward_grade": attr.string(mandatory = True),
        "clear": attr.string(mandatory = True),
        "fascia_share": attr.string(mandatory = True),
        "rib_pitch": attr.string(mandatory = True),
        "bays": attr.string(mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_modeller": attr.label(default = "//landmark/tunnel:modeller_tunnel", executable = True, cfg = "exec"),
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
    },
)

port_terminal = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "PortTerminal"),
        "_modeller": attr.label(default = "//modeller:modeller_ports", executable = True, cfg = "exec"),
    },
)

quay_group = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "kind": attr.string(mandatory = True, values = ["frames", "booms", "wharves", "containers"]),
        "storage_yard": attr.int(default = 0),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "QuayGroup"),
        "_modeller": attr.label(default = "//modeller:modeller_quays", executable = True, cfg = "exec"),
    },
)

def _suspension_impl(ctx):
    name = ctx.label.name
    entry = ctx.actions.declare_file(name + ".landmark.json")
    meshes = [ctx.actions.declare_file("%s.%d.lmk" % (name, n)) for n in range(len(ctx.attr.tolerances))]
    args = ctx.actions.args()
    lights = ctx.actions.declare_file(name + ".lights.json")
    ownership = ctx.actions.declare_file(name + ".ownership.json")
    args.add("--ownership", ownership)
    summary = []
    if ctx.attr.report_sources:
        summary = [ctx.actions.declare_file(name + ".structures.json")]
        args.add("--summary", summary[0])
    positions = ctx.actions.declare_file(name + ".positions.json")
    args.add("--positions", positions)
    args.add("--lights", lights)
    args.add("--lights-path", lights.short_path)
    args.add("--profile", ctx.file.profile)
    args.add("--map", ctx.file.map)
    args.add("--data", ctx.file.data)
    args.add("--entry", entry)
    args.add_joined("--tolerances", ctx.attr.tolerances, join_with = ",")
    args.add_joined("--out", meshes, join_with = ",")
    args.add_joined("--path", [mesh.short_path for mesh in meshes], join_with = ",")
    ctx.actions.run(
        executable = ctx.executable._modeller,
        arguments = [args],
        inputs = [ctx.file.map, ctx.file.profile, ctx.file.data],
        outputs = [entry, lights, positions, ownership] + meshes + summary,
        mnemonic = "SuspensionBridge",
    )
    return [
        DefaultInfo(files = depset(meshes + [lights])),
        OutputGroupInfo(structures = depset(summary), ownership = depset([ownership]), entry = depset([entry]), positions = depset([positions])),
        LandmarkInfo(entry = entry, ownership = ownership, meshes = meshes + [lights]),
    ]

suspension_bridge = rule(
    implementation = _suspension_impl,
    attrs = {
        "report_sources": attr.bool(),
        "profile": attr.label(allow_single_file = True, mandatory = True),
        "map": attr.label(allow_single_file = True, mandatory = True),
        "data": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.1", "0.4", "1.6", "6.4", "25.6"]),
        "_modeller": attr.label(default = "//landmark/suspension", executable = True, cfg = "exec"),
    },
)

through_trusses = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "ThroughTrusses"),
        "_modeller": attr.label(default = "//landmark/truss:modeller_trusses", executable = True, cfg = "exec"),
    },
)

windmill = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "Windmill"),
        "_modeller": attr.label(default = "//landmark/windmill:modeller_windmills", executable = True, cfg = "exec"),
    },
)

temple = rule(
    implementation = _surveyed_meshes_impl,
    attrs = {
        "_ownership_tool": attr.label(default = "//landmark:ownership", executable = True, cfg = "exec"),
        "_ownership_kind": attr.string(default = "survey"),
        "survey": attr.label(allow_single_file = True, mandatory = True),
        "tolerances": attr.string_list(default = ["0.5", "3.2", "12.8"]),
        "_mnemonic": attr.string(default = "Temple"),
        "_modeller": attr.label(default = "//landmark/temple:modeller_temple", executable = True, cfg = "exec"),
    },
)
