"""Builds the roads' tiles from OpenStreetMap: `road/src/` documents the files."""

def _directory(name, level, x, y, top = False):
    return "%s_%s%d_%d_%d" % (name, "top_" if top else "", level, x, y)

def _road_tiles_impl(ctx):
    name = ctx.label.name
    roots = [[int(n) for n in root.split(",")] for root in ctx.attr.roots]
    blocks = [[int(n) for n in block.split(",")] for block in ctx.attr.blocks]
    dirs = [
        ctx.actions.declare_directory(_directory(name, ctx.attr.root_level, x, y, top = True))
        for x, y in roots
    ] + [
        ctx.actions.declare_directory(_directory(name, ctx.attr.block_level, x, y))
        for x, y in blocks
    ]
    report = ctx.actions.declare_file(name + ".report.json")

    # A page lists six levels of tiles, or five and the pages below
    # (terrain/src/page.rs): one page at each root for the levels above
    # the blocks, one at each block for those from it down.
    page_levels = [ctx.attr.root_level, ctx.attr.block_level]
    if ctx.attr.block_level - ctx.attr.root_level > 5 or ctx.attr.leaf_level - ctx.attr.block_level > 5:
        fail("the levels are too far apart for two levels of pages")

    args = ctx.actions.args()
    args.add("--name", name)
    args.add("--jurisdiction", ctx.attr.jurisdiction)
    args.add("--root-level", ctx.attr.root_level)
    args.add_joined("--roots", ctx.attr.roots, join_with = ";")
    args.add("--block-level", ctx.attr.block_level)
    args.add_joined("--blocks", ctx.attr.blocks, join_with = ";")
    args.add("--leaf", ctx.attr.leaf_level)
    args.add_joined("--page-levels", page_levels, join_with = ",")
    for bridge in ctx.files.bridges:
        args.add("--bridge", bridge)
    if ctx.file.spans:
        args.add("--spans", ctx.file.spans)
        args.add("--summaries", ctx.file.summaries)
    for pavement in ctx.files.pavements:
        args.add("--pavement", pavement)
    args.add("--out", dirs[0].dirname)
    args.add("--report", report)
    args.add(ctx.file.src)
    ctx.actions.run(
        executable = ctx.executable._paver,
        arguments = [args],
        inputs = [ctx.file.src] + ctx.files.bridges + ctx.files.spans + ctx.files.summaries + ctx.files.pavements,
        outputs = dirs + [report],
        mnemonic = "RoadTiles",
        progress_message = "Cutting the roads of %{label}",
    )

    # The root of the set's index: the tiler writes it from the top
    # pages, as it does the terrain's (tiler/src/index.rs).
    layout = ctx.actions.declare_file(name + "_layout.json")
    ctx.actions.write(layout, json.encode_indent({
        "sets": [{
            "name": name,
            "dir": ctx.label.package,
            "root_level": ctx.attr.root_level,
            "block_level": ctx.attr.block_level,
            "leaf_level": ctx.attr.leaf_level,
            "page_levels": page_levels,
            "extension": "road",
            "roots": roots,
        }],
    }, indent = "  ") + "\n")
    index = ctx.actions.declare_file(name + ".json")
    index_args = ctx.actions.args()
    index_args.add("index")
    index_args.add("--layout", layout)
    index_args.add("--out", index)
    index_args.add_all(dirs, expand_directories = False)
    ctx.actions.run(
        executable = ctx.executable._tiler,
        arguments = [index_args],
        inputs = [layout] + dirs,
        outputs = [index],
        mnemonic = "RoadIndex",
        progress_message = "Indexing %{label}",
    )
    return [
        DefaultInfo(files = depset([index] + dirs)),
        OutputGroupInfo(
            index = depset([index]),
            tiles = depset(dirs),
            report = depset([report]),
        ),
    ]

road_tiles = rule(
    implementation = _road_tiles_impl,
    doc = """The roads and railways of an OpenStreetMap file, cut into tiles along the terrain's quadtree.

`<name>.json` is the root of the set's index, a `terrain::Index` whose
files end in `.road`; the tiles and the index's pages are in directories
named as a terrain set's are. The tiles are a database derived from
OpenStreetMap, under its Open Database License. Output groups: `index`,
the root alone; `tiles`, the directories; `report`, `<name>.report.json`,
what was made and how large.

Tiles are cut at the root level under each root, and from the block
level down to the leaf level under each block: the coarse levels hold
only the roads seen from far away and can cover more ground than the
fine ones.""",
    attrs = {
        "src": attr.label(mandatory = True, allow_single_file = [".pbf"]),
        "jurisdiction": attr.string(mandatory = True, doc = "Whose standards the roads were built and painted to, as ISO 3166: road/src/rules.rs."),
        "root_level": attr.int(mandatory = True),
        "roots": attr.string_list(mandatory = True, doc = "The root tiles, each \"x,y\"."),
        "block_level": attr.int(mandatory = True),
        "blocks": attr.string_list(mandatory = True, doc = "The tiles at the block level that are cut down to the leaf level, each \"x,y\"."),
        "leaf_level": attr.int(mandatory = True),
        "bridges": attr.label_list(allow_files = [".json"], doc = "Measured bridges (`bridge`, //landmark:defs.bzl) that are landmarks: the network leaves their decks to them and meets them at their ends."),
        "spans": attr.label(allow_single_file = [".json"], doc = "Every bridge of the map (`spans`, //landmark:defs.bzl)."),
        "summaries": attr.label(allow_single_file = [".json"], doc = "What was made of them: a `bridge_tiles`'s `summaries`. The roads stop where each deck begins, and run on where it ends."),
        "pavements": attr.label_list(allow_files = [".json"], doc = "Airports' pavement and the paint on it (the `pavement` output group of `aerodrome`, //landmark:defs.bzl): laid in the tiles with the roads, and drawn by the same shader."),
        "_paver": attr.label(default = "//paver", executable = True, cfg = "exec"),
        "_tiler": attr.label(default = "//tiler", executable = True, cfg = "exec"),
    },
)
