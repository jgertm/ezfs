"""Builds the ordinary buildings of a region: README, "Buildings".

Three steps, each a build action or one for each block: the map's
footprints of every block in one read of the map (`building-footprints`),
each of Microsoft's files as footprints (`microsoft-buildings`), then for
each block its heights (`building-heights`) and its tiles (`modeller
buildings`); and the root of the tree from the blocks' roots.
"""

def _block_name(block):
    return block.replace(",", "_")

def _buildings_impl(ctx):
    name = ctx.label.name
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

    # Microsoft's, a file at a time.
    microsoft = []
    for n, src in enumerate(ctx.files.microsoft):
        out = ctx.actions.declare_file("{}_work/microsoft_{}.footprints".format(name, n))
        args = ctx.actions.args()
        args.add("microsoft-buildings")
        args.add("--number", n)
        args.add("--out", out)
        args.add(src)
        ctx.actions.run(
            executable = ctx.executable._surveyor,
            arguments = [args],
            inputs = [src],
            outputs = [out],
            mnemonic = "MicrosoftBuildings",
            progress_message = "Reading Microsoft's buildings in %s" % src.basename,
        )
        microsoft.append(out)

    # Each block's heights, then its tiles.
    dirs, nodes, reports, settled_all = [], [], [], []
    for block, mine in zip(blocks, footprints):
        b = _block_name(block)
        settled = ctx.actions.declare_file("{}_work/{}.buildings".format(name, b))
        report = ctx.actions.declare_file("{}_work/{}.heights.json".format(name, b))
        args = ctx.actions.args()
        args.add("building-heights")
        args.add("--block", block)
        args.add("--osm", mine)
        args.add("--runways", runways)
        args.add_all(microsoft, before_each = "--microsoft")
        args.add("--obstacles", ctx.file.obstacles)
        args.add_all(ctx.files.landmarks, before_each = "--landmarks")
        index = [f for f in ctx.files.landmark_index if f.basename == "landmarks.json"]
        meshes = [f for f in ctx.files.landmark_index if f.extension == "lmk"]
        if index:
            args.add("--landmark-index", index[0])
            args.add_all(meshes, before_each = "--landmark-mesh")
        args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
        args.add("--leaf-level", ctx.attr.terrain_leaf_level)
        args.add("--geoid18", ctx.file.geoid18)
        args.add("--out", settled)
        args.add("--report", report)
        args.add_all(ctx.files.lidar)
        ctx.actions.run(
            executable = ctx.executable._surveyor,
            arguments = [args],
            inputs = [mine, runways, ctx.file.obstacles, ctx.file.geoid18] + microsoft + ctx.files.landmarks + ctx.files.landmark_index + ctx.files.terrain + ctx.files.lidar,
            outputs = [settled, report],
            mnemonic = "BuildingHeights",
            progress_message = "Settling the heights of the buildings of %{label} in " + block,
        )
        level, x, y = block.split(",")
        out = ctx.actions.declare_directory("{}/{}_{}_{}".format(name, level, x, y))
        node = ctx.actions.declare_file("{}_work/{}.nodes.json".format(name, b))
        made = ctx.actions.declare_file("{}_work/{}.tiles.json".format(name, b))
        args = ctx.actions.args()
        args.add("buildings")
        args.add("--block", block)
        args.add("--buildings", settled)
        args.add("--out", out.path)
        args.add("--nodes", node)
        args.add("--report", made)
        args.add("--roads-report", ctx.file.roads_report)
        ctx.actions.run(
            executable = ctx.executable._modeller,
            arguments = [args],
            inputs = [settled, ctx.file.roads_report],
            outputs = [out, node, made],
            mnemonic = "BuildingTiles",
            progress_message = "Making the tiles of the buildings of %{label} in " + block,
        )
        dirs.append(out)
        settled_all.append(settled)
        nodes.append(node)
        reports += [report, made]

    root = ctx.actions.declare_file(ctx.attr.root)
    args = ctx.actions.args()
    args.add("buildings-root")
    args.add_all(nodes, before_each = "--nodes")
    args.add("--dir", ctx.label.package + "/" + name)
    args.add("--block-level", blocks[0].split(",")[0])
    args.add("--out", root)
    ctx.actions.run(
        executable = ctx.executable._modeller,
        arguments = [args],
        inputs = nodes,
        outputs = [root],
        mnemonic = "BuildingRoot",
        progress_message = "Rooting the buildings of %{label}",
    )
    work = footprints + [runways, places] + microsoft
    return [
        DefaultInfo(files = depset([root] + dirs)),
        OutputGroupInfo(root = depset([root]), tiles = depset(dirs), report = depset(reports), work = depset(work + settled_all)),
    ]

buildings = rule(
    implementation = _buildings_impl,
    doc = """The buildings of a region's blocks, as the page draws them: `<name>/<block>/<level>/<x>/<y>.bld`
and the root, `buildings.json` (building/src/tile.rs).

Output groups: `root`; `tiles`, the blocks' directories; `report`, for each block what its heights
came from (`<block>.heights.json`) and what was made of it (`<block>.tiles.json`); `work`, what
the steps hand each other (`building::record`), the runways and the places, for the tests.""",
    attrs = {
        "blocks": attr.string_list(mandatory = True, doc = "Tiles of one level, `level,x,y`, at level 10 or coarser."),
        "osm": attr.label(mandatory = True, allow_single_file = [".pbf"]),
        "microsoft": attr.label_list(allow_files = [".gz"], doc = "Microsoft's files of footprints over the blocks."),
        "obstacles": attr.label(mandatory = True, allow_single_file = True, doc = "The FAA's Digital Obstacle File of the state."),
        "landmarks": attr.label_list(allow_files = [".json"], doc = "What the landmarks stand for: `osm_ways`, `osm_relations`."),
        "landmark_index": attr.label(doc = "The list of landmarks and their meshes (`landmark_index`): a building under a landmark's own shape is the landmark's."),
        "terrain": attr.label(mandatory = True, doc = "The terrain set the page draws: its block directories."),
        "terrain_leaf_level": attr.int(mandatory = True),
        "geoid18": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "lidar": attr.label_list(allow_files = [".laz", ".las"], doc = "One survey's files, NAD 83(2011), classifying buildings."),
        "root": attr.string(default = "buildings.json"),
        "roads_report": attr.label(mandatory = True, allow_single_file = [".json"], doc = "The roads' report (`road_tiles`): the lumens of the land's light a unit of weight comes to."),
        "places": attr.string_list(doc = "Cities, by their names in the map, whose bounds the tests count buildings in (`places.json`)."),
        "_surveyor": attr.label(default = "//surveyor:surveyor_buildings", executable = True, cfg = "exec"),
        "_modeller": attr.label(default = "//modeller:modeller_buildings", executable = True, cfg = "exec"),
    },
)
