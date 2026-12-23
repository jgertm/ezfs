"""Paints what covers the ground on a set of terrain tiles: README.md."""

load("//terrain:tiles.bzl", "TileSetInfo")

def _eight(_os, _inputs):
    return {"cpu": 8}

def _four(_os, _inputs):
    return {"cpu": 4}

def _block(tile_dir):
    """The address in a block's directory's name, `<set>_<level>_<x>_<y>`."""
    return [int(n) for n in tile_dir.basename.rsplit("_", 3)[1:]]

def _drawn_terrain_impl(ctx):
    name = ctx.label.name
    tiles = ctx.attr.terrain[TileSetInfo]
    if tiles.root_level != tiles.block_level:
        fail("the levels above a set's blocks are not painted: its roots must be its blocks")
    patches = {p.name: p for p in tiles.patches}
    dirs = ctx.files.terrain
    blocks = [d for d in dirs if d.basename not in patches]
    fines = {d.basename.removeprefix(tiles.name + "_fine_"): d for d in dirs if d.basename in patches}

    # The map, read once for every block.
    maps = [ctx.actions.declare_file("%s_work/%s.map" % (name, "_".join([str(n) for n in _block(b)]))) for b in blocks]
    args = ctx.actions.args()
    args.add("map")
    args.add("--osm", ctx.file.osm)
    args.add("--leaf", tiles.leaf_level)
    args.add("--jurisdiction", ctx.attr.jurisdiction)
    for block, out in zip(blocks, maps):
        args.add("--block", ",".join([str(n) for n in _block(block)]))
        args.add("--out", out)
    ctx.actions.run(
        executable = ctx.executable._paint,
        arguments = [args],
        inputs = [ctx.file.osm],
        outputs = maps,
        env = {"EZFS_THREADS": "8"},
        resource_set = _eight,
        mnemonic = "GroundMap",
        progress_message = "Reading what covers the ground of %{label} from the map",
    )

    # The buildings, by the tile each file is of.
    buildings = {
        f.basename.removesuffix(".buildings"): f
        for f in ctx.attr.buildings[OutputGroupInfo].work.to_list()
        if f.extension == "buildings"
    }
    if not buildings:
        fail("no buildings in " + str(ctx.attr.buildings.label))
    building_level = int(buildings.keys()[0].split("_")[0])

    outs, painted = [], []
    for block, map in zip(blocks, maps):
        level, x, y = _block(block)
        out = ctx.actions.declare_directory("%s_%d_%d_%d" % (name, level, x, y))
        span = 1 << (building_level - level)
        near = [
            buildings[key]
            for key in [
                "%d_%d_%d" % (building_level, bx, by)
                for bx in range(x * span - 1, (x + 1) * span + 1)
                for by in range(y * span - 1, (y + 1) * span + 1)
            ]
            if key in buildings
        ]
        args = ctx.actions.args()
        args.add("paint")
        args.add("--dir", block.path)
        args.add("--out", out.path)
        args.add("--leaf", tiles.leaf_level)
        args.add_joined("--page-levels", tiles.page_levels, join_with = ",")
        args.add("--map", map)
        args.add("--styles", ctx.file.styles)
        inputs, outputs = [block, map, ctx.file.styles] + near, [out]
        fine = fines.get("%d_%d" % (x, y))
        if fine:
            info = patches[fine.basename]
            fine_out = ctx.actions.declare_directory("%s_fine_%d_%d" % (name, x, y))
            args.add("--fine", fine.path)
            args.add("--fine-out", fine_out.path)
            args.add("--fine-leaf", info.leaf_level)
            inputs.append(fine)
            outputs.append(fine_out)
            painted.append(TileSetInfo(
                name = fine_out.basename,
                dir = ctx.label.package + "/" + fine_out.basename,
                root_level = info.root_level,
                block_level = info.block_level,
                leaf_level = info.leaf_level,
                page_levels = info.page_levels,
                roots = info.roots,
                patches = [],
            ))
        args.add_all(near)
        ctx.actions.run(
            executable = ctx.executable._paint,
            arguments = [args],
            inputs = inputs,
            outputs = outputs,
            env = {"EZFS_THREADS": "4"},
            resource_set = _four,
            mnemonic = "GroundPaint",
            progress_message = "Painting the ground of " + out.short_path,
        )
        outs += outputs

    return [
        DefaultInfo(files = depset(outs)),
        TileSetInfo(
            name = name,
            dir = ctx.label.package,
            root_level = tiles.root_level,
            block_level = tiles.block_level,
            leaf_level = tiles.leaf_level,
            page_levels = tiles.page_levels,
            roots = tiles.roots,
            patches = painted,
        ),
    ]

drawn_terrain = rule(
    implementation = _drawn_terrain_impl,
    doc = """A set of terrain tiles with what covers the ground in them (`terrain::Tile::ground`).

The heights and the water are the set's. What is laid on the ground is
laid on the set itself, so a change to the covers changes the tiles the
page draws and nothing else.""",
    attrs = {
        "terrain": attr.label(mandatory = True, providers = [TileSetInfo]),
        "osm": attr.label(mandatory = True, allow_single_file = [".pbf"]),
        "jurisdiction": attr.string(mandatory = True, doc = "Whose rules give a road's width where the map does not, by ISO 3166 code."),
        "buildings": attr.label(mandatory = True, doc = "The buildings of the region (building/defs.bzl)."),
        "styles": attr.label(default = "//assets/ground:styles.json", allow_single_file = [".json"]),
        "_paint": attr.label(default = "//ground:paint", executable = True, cfg = "exec"),
    },
)
