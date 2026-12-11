"""Builds the ordinary buildings of a region: README, "Buildings".

Three steps, each a build action or one for each block: the map's
footprints of every block in one read of the map (`building-footprints`),
each of Microsoft's files as footprints (`microsoft-buildings`), then for
each block its heights (`building-heights`) and its tiles (`modeller
buildings`); and the root of the tree from the blocks' roots.
"""

# What each block's actions declare to Bazel: as many cores as the
# threads their pools are given (`threads`). Bazel runs one action for
# each block, so the blocks share the machine among them, not each
# action all of it.
def _cores_1(_os, _inputs):
    return {"cpu": 1}

def _cores_2(_os, _inputs):
    return {"cpu": 2}

def _cores_4(_os, _inputs):
    return {"cpu": 4}

def _cores_8(_os, _inputs):
    return {"cpu": 8}

_CORES = {1: _cores_1, 2: _cores_2, 4: _cores_4, 8: _cores_8}

def _block_name(block):
    return block.replace(",", "_")

_Footprints = provider(fields = ["blocks", "runways", "places", "microsoft"])

def _footprints_impl(ctx):
    name = ctx.attr.region
    blocks = ctx.attr.blocks

    # The map's footprints of every block, and the runways near them.
    footprints = [ctx.actions.declare_file("{}_work/{}.footprints".format(name, _block_name(b))) for b in blocks]
    runways = ctx.actions.declare_file(name + "_work/runways.json")
    places = ctx.actions.declare_file(name + "_work/places.json")
    args = ctx.actions.args()
    args.add("building-footprints")
    args.add("--osm", ctx.file.osm)
    for block, out in zip(blocks, footprints):
        args.add("--block", block)
        args.add("--out", out)
    args.add("--runways", runways)
    if ctx.attr.places:
        args.add_joined("--place", ctx.attr.places, join_with = ",")
    args.add("--places", places)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = [ctx.file.osm],
        outputs = footprints + [runways, places],
        mnemonic = "BuildingFootprints",
        progress_message = "Reading the buildings of %{label} from the map",
    )

    # Microsoft's, a file at a time, shared out among the blocks: each
    # block's heights read only theirs of each file.
    microsoft = {b: [] for b in blocks}
    for n, src in enumerate(ctx.files.microsoft):
        outs = [ctx.actions.declare_file("{}_work/microsoft_{}/{}.footprints".format(name, n, _block_name(b))) for b in blocks]
        args = ctx.actions.args()
        args.add("microsoft-buildings")
        args.add("--number", n)
        for block, out in zip(blocks, outs):
            args.add("--block", block)
            args.add("--out", out)
        args.add(src)
        ctx.actions.run(
            executable = ctx.executable._surveyor,
            arguments = [args],
            inputs = [src],
            outputs = outs,
            mnemonic = "MicrosoftBuildings",
            progress_message = "Reading Microsoft's buildings in %s" % src.basename,
        )
        for block, out in zip(blocks, outs):
            microsoft[block].append(out)

    return [
        DefaultInfo(files = depset(footprints)),
        _Footprints(blocks = footprints, runways = runways, places = places, microsoft = microsoft),
        OutputGroupInfo(microsoft = depset([f for b in blocks for f in microsoft[b]])),
    ]

_footprints = rule(
    implementation = _footprints_impl,
    attrs = {
        "microsoft": attr.label_list(allow_files = [".gz"], doc = "Microsoft's files of footprints over the blocks."),
        "region": attr.string(mandatory = True),
        "blocks": attr.string_list(mandatory = True),
        "osm": attr.label(mandatory = True, allow_single_file = [".pbf"]),
        "places": attr.string_list(),
        "_surveyor": attr.label(default = "//surveyor:surveyor_buildings", executable = True, cfg = "exec"),
    },
)

def _buildings_impl(ctx):
    name = ctx.label.name
    blocks = ctx.attr.blocks
    source = ctx.attr.footprints[_Footprints]
    footprints, runways, places = source.blocks, source.runways, source.places

    microsoft = source.microsoft

    # What of the landmarks is each block's: a landmark added makes again
    # only the blocks it is in.
    index = [f for f in ctx.files.landmark_index if f.basename == "landmarks.json"]
    meshes = [f for f in ctx.files.landmark_index if f.extension == "lmk"]
    theirs = [ctx.actions.declare_file("{}_work/{}.landmarks.json".format(name, _block_name(b))) for b in blocks]
    args = ctx.actions.args()
    args.add("landmark-blocks")
    args.add_all(ctx.files.landmarks, before_each = "--landmarks")
    if index:
        args.add("--landmark-index", index[0])
        args.add_all(meshes, before_each = "--landmark-mesh")
    for block, mine, out in zip(blocks, footprints, theirs):
        args.add("--block", block)
        args.add("--footprints", mine)
        args.add("--out", out)
    ctx.actions.run(
        executable = ctx.executable._surveyor,
        arguments = [args],
        inputs = ctx.files.landmarks + ctx.files.landmark_index + footprints,
        outputs = theirs,
        mnemonic = "LandmarkBlocks",
        progress_message = "Sharing out the landmarks of %{label} among its blocks",
    )

    # Each block's heights, then its tiles, each on `threads` threads.
    threads = ctx.attr.threads
    env = {"EZFS_THREADS": str(threads)} if threads else {}
    cores = _CORES[threads] if threads else None
    dirs, nodes, reports, settled_all, made_reports = [], [], [], [], []
    light = {f.basename: f for f in ctx.files.road_light}
    for block, mine, landmarks_of in zip(blocks, footprints, theirs):
        b = _block_name(block)
        road_light = light[b + ".calibration.json"]
        settled = ctx.actions.declare_file("{}_work/{}.buildings".format(name, b))
        report = ctx.actions.declare_file("{}_work/{}.heights.json".format(name, b))
        args = ctx.actions.args()
        args.add("building-heights")
        args.add("--block", block)
        args.add("--osm", mine)
        args.add("--runways", runways)
        args.add_all(microsoft[block], before_each = "--microsoft")
        args.add("--obstacles", ctx.file.obstacles)
        if ctx.file.overrides:
            args.add("--overrides", ctx.file.overrides)
        args.add("--landmarks", landmarks_of)
        args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
        args.add("--leaf-level", ctx.attr.terrain_leaf_level)
        args.add("--geoid18", ctx.file.geoid18)
        args.add("--out", settled)
        args.add("--report", report)
        args.add_all(ctx.files.lidar)
        ctx.actions.run(
            executable = ctx.executable._surveyor,
            arguments = [args],
            inputs = [mine, runways, ctx.file.obstacles, ctx.file.geoid18, landmarks_of] + ([ctx.file.overrides] if ctx.file.overrides else []) + microsoft[block] + ctx.files.terrain + ctx.files.lidar,
            outputs = [settled, report],
            env = env,
            resource_set = cores,
            mnemonic = "BuildingHeights",
            progress_message = "Settling the heights of the buildings of %{label} in " + block,
        )
        level, x, y = block.split(",")
        prefix = "{}/{}/{}_{}_{}".format(ctx.label.package, name, level, x, y)

        # The block's tiles a quarter at a time, levels 11 to 16 of each:
        # a dense block's are four actions, not one. Each tar at the
        # paths the site serves them at.
        quarters = []
        for dy in [0, 1]:
            for dx in [0, 1]:
                quarter = "{},{},{}".format(int(level) + 1, 2 * int(x) + dx, 2 * int(y) + dy)
                q = _block_name(quarter)
                files = struct(
                    out = ctx.actions.declare_file("{}/{}_{}_{}.{}.tar".format(name, level, x, y, q)),
                    items = ctx.actions.declare_file("{}_work/{}.items.json".format(name, q)),
                    nodes = ctx.actions.declare_file("{}_work/{}.nodes.json".format(name, q)),
                    report = ctx.actions.declare_file("{}_work/{}.quarter.json".format(name, q)),
                )
                args = ctx.actions.args()
                args.add("buildings")
                args.add("--block", block)
                args.add("--quarter", quarter)
                args.add("--buildings", settled)
                args.add("--out", files.out)
                args.add("--prefix", prefix)
                args.add("--items", files.items)
                args.add("--nodes", files.nodes)
                args.add("--report", files.report)
                args.add("--road-light", road_light)
                ctx.actions.run(
                    executable = ctx.executable._modeller,
                    arguments = [args],
                    inputs = [settled, road_light],
                    outputs = [files.out, files.items, files.nodes, files.report],
                    env = env,
                    resource_set = cores,
                    mnemonic = "BuildingTiles",
                    progress_message = "Making the tiles of the buildings of %{label} in " + quarter,
                )
                quarters.append(files)

        # The block's own tile, from its quarters'.
        out = ctx.actions.declare_file("{}/{}_{}_{}.tar".format(name, level, x, y))
        node = ctx.actions.declare_file("{}_work/{}.nodes.json".format(name, b))
        made = ctx.actions.declare_file("{}_work/{}.tiles.json".format(name, b))
        args = ctx.actions.args()
        args.add("buildings-top")
        args.add("--block", block)
        args.add("--buildings", settled)
        for files in quarters:
            args.add("--items", files.items)
            args.add("--quarter-nodes", files.nodes)
            args.add("--quarter-report", files.report)
        args.add("--out", out)
        args.add("--prefix", prefix)
        args.add("--nodes", node)
        args.add("--report", made)
        args.add("--road-light", road_light)
        ctx.actions.run(
            executable = ctx.executable._modeller,
            arguments = [args],
            inputs = [settled, road_light] + [f for q in quarters for f in [q.items, q.nodes, q.report]],
            outputs = [out, node, made],
            mnemonic = "BuildingTop",
            progress_message = "Making the tile of the buildings of %{label} of " + block,
        )
        dirs += [q.out for q in quarters]
        dirs.append(out)
        settled_all.append(settled)
        nodes.append(node)
        made_reports.append(made)
        reports += [report, made]

    root = ctx.actions.declare_file(ctx.attr.root)
    args = ctx.actions.args()
    args.add("buildings-root")
    args.add_all(nodes, before_each = "--nodes")
    args.add_all(made_reports, before_each = "--reports")
    args.add("--dir", ctx.label.package + "/" + name)
    args.add("--block-level", blocks[0].split(",")[0])
    args.add("--out", root)
    ctx.actions.run(
        executable = ctx.executable._modeller,
        arguments = [args],
        inputs = nodes + made_reports,
        outputs = [root],
        mnemonic = "BuildingRoot",
        progress_message = "Rooting the buildings of %{label}",
    )
    work = footprints + [runways, places] + [f for b in blocks for f in microsoft[b]]
    return [
        DefaultInfo(files = depset([root] + dirs)),
        OutputGroupInfo(root = depset([root]), tiles = depset(dirs), report = depset(reports), work = depset(work + settled_all)),
    ]

_buildings = rule(
    implementation = _buildings_impl,
    doc = """The buildings of a region's blocks, as the page draws them: `<name>/<block>/<level>/<x>/<y>.bld`
and the root, `buildings.json` (building/src/tile.rs); each block's tiles in a tar, `<name>/<block>.tar`,
at those paths from the workspace's root, which the server serves them from (server/src/main.rs).

Output groups: `root`; `tiles`, the blocks' tars; `report`, for each block what its heights
came from (`<block>.heights.json`) and what was made of it (`<block>.tiles.json`); `work`, what
the steps hand each other (`building::record`), the runways and the places, for the tests.""",
    attrs = {
        "blocks": attr.string_list(mandatory = True, doc = "Tiles of one level, `level,x,y`, at level 10 or coarser."),
        "footprints": attr.label(mandatory = True, providers = [_Footprints]),

        "obstacles": attr.label(mandatory = True, allow_single_file = True, doc = "The FAA's Digital Obstacle File of the state."),
        "overrides": attr.label(allow_single_file = [".json"], doc = "Heights the map has wrong, each with its source (surveyor/src/buildings.rs, `Override`)."),
        "landmarks": attr.label_list(allow_files = [".json"], doc = "What the landmarks stand for: `osm_ways`, `osm_relations`."),
        "landmark_index": attr.label(doc = "The list of landmarks and their meshes (`landmark_index`): a building under a landmark's own shape is the landmark's."),
        "terrain": attr.label(mandatory = True, doc = "The terrain set the page draws: its block directories."),
        "terrain_leaf_level": attr.int(mandatory = True),
        "geoid18": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "lidar": attr.label_list(allow_files = [".laz", ".las"], doc = "Surveys' files in NAD 83(2011): NOAA's, UTM, classifying buildings, and USGS's point clouds, Web Mercator, leaving them unassigned (surveyor/src/lidar.rs)."),
        "root": attr.string(default = "buildings.json"),
        "road_light": attr.label(mandatory = True, doc = "The local lighting rates of each block, from road_tiles."),
        "threads": attr.int(default = 0, values = [0, 1, 2, 4, 8], doc = "The threads of each block's actions, and the cores they declare; 0 for every core, undeclared."),
        "_surveyor": attr.label(default = "//surveyor:surveyor_buildings", executable = True, cfg = "exec"),
        "_modeller": attr.label(default = "//modeller:modeller_buildings", executable = True, cfg = "exec"),
    },
)

def buildings(name, blocks, osm, places = [], microsoft = [], **kwargs):
    """Share the source footprints with landmark surveys before exclusions."""
    source = name + "_footprints"
    _footprints(
        name = source,
        region = name,
        microsoft = microsoft,
        blocks = blocks,
        osm = osm,
        places = places,
        visibility = ["//assets/landmarks:__pkg__"],
    )
    native.filegroup(name = name + "_microsoft", srcs = [":" + source], output_group = "microsoft", visibility = ["//assets/landmarks:__pkg__"])
    _buildings(name = name, blocks = blocks, footprints = ":" + source, **kwargs)
