"""Builds what is known of landmarks from source data: the surveyor's rules.

`landmark/src/` documents the files these write.
"""

def _bounds(ctx):
    if len(ctx.attr.bounds) != 4:
        fail("bounds are south, west, north, east")
    return "--bounds=" + ",".join(ctx.attr.bounds)

def _osm_extract_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".osm.json")
    args = ctx.actions.args()
    args.add("osm-extract")
    args.add(_bounds(ctx))
    args.add("--out", out)
    args.add(ctx.file.src)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.src],
        outputs = [out],
        mnemonic = "OsmExtract",
        progress_message = "Cutting %{label} out of OpenStreetMap",
    )
    return [DefaultInfo(files = depset([out]))]

osm_extract = rule(
    implementation = _osm_extract_impl,
    doc = """Everything OpenStreetMap has in a box, with all its tags: `<name>.osm.json`.

Every way with a node in the box, whole, the nodes of those ways, the
tagged nodes in the box and the relations of any of them. The result is
a database derived from OpenStreetMap, under its Open Database License.""",
    attrs = {
        "src": attr.label(mandatory = True, allow_single_file = [".pbf"]),
        "bounds": attr.string_list(mandatory = True, doc = "South, west, north and east edges, degrees."),
        "_surveyor": attr.label(default = "//surveyor", executable = True, cfg = "exec"),
    },
)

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
        "_surveyor": attr.label(default = "//surveyor", executable = True, cfg = "exec"),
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
        "_surveyor": attr.label(default = "//surveyor", executable = True, cfg = "exec"),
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
        "_surveyor": attr.label(default = "//surveyor", executable = True, cfg = "exec"),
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
        "_surveyor": attr.label(default = "//surveyor", executable = True, cfg = "exec"),
    },
)
