"""Builds terrain tiles from source elevation data."""

def _source_bounds(name):
    """Latitude and longitude covered by a 3DEP file, from its name.

    Files are named for their north-west corner: n38w123 covers 37 to 38
    north and 123 to 122 west.
    """
    north = int(name[1:3]) * (1 if name[0] == "n" else -1)
    west = int(name[4:7]) * (-1 if name[3] == "w" else 1)
    return struct(south = north - 1, west = west, north = north, east = west + 1)

def _overlaps(source, level, x, y):
    size = 180.0 / (1 << level)
    west = x * size - 180
    south = y * size - 90
    return (source.west < west + size and west < source.east and
            source.south < south + size and south < source.north)

def _page_levels(root_level, block_level, leaf_level):
    """The quadtree levels a set's index pages are rooted at.

    A page lists the tiles from its level down to the next page level,
    and the pages there (see terrain/src/page.rs). It may hold six levels
    of tiles, or five and the pages below them. A page is rooted at the
    block level, so that each lies in one directory; from there the
    levels go up five at a time, and from the leaves up to there six and
    then five at a time, which leaves the smallest pages at the top,
    where everyone starts.
    """
    levels = [block_level]
    for level in range(block_level - 5, root_level, -5):
        levels.append(level)
    if block_level > root_level:
        levels.append(root_level)
    for level in range(leaf_level - 5, block_level, -5):
        levels.append(level)
    return sorted(levels)

# A block is cut on four threads, four cores declared to Bazel. The
# Bay Area's nine blocks and the world's 128 go at once, and each on
# every core made some thirty actions each take all forty: one whole
# terrain build took 97.1 s, its critical path 90.2 s, its longest cut
# 89 s and the load 273 at its peak; on four, 85.7 s, 47.5 s, 32 s (and
# 15 s waiting for cores) and 212, the same files (2026-11-29, both cut
# afresh on this machine with other agents' builds about). Alone, the
# nine blocks on every core take 21.8 s.
_BLOCK_THREADS = 4
_BLOCK_CORES = 4

def _block_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    args = ctx.actions.args()
    args.add("block")
    args.add("--level", ctx.attr.level)
    args.add("--x", ctx.attr.x)
    args.add("--y", ctx.attr.y)
    args.add("--leaf", ctx.attr.leaf_level)
    args.add_joined("--page-levels", ctx.attr.page_levels, join_with = ",")
    args.add("--datum", ctx.attr.datum)
    args.add("--egm2008", ctx.file.egm2008)
    inputs = ctx.files.srcs + [ctx.file.egm2008]
    for flag, file in [
        ("--geoid18", ctx.file.geoid18),
        ("--water", ctx.file.water),
        ("--fallback", ctx.file.fallback),
        ("--fallback-water", ctx.file.fallback_water),
        ("--shore", ctx.file.shore),
    ]:
        if file:
            args.add(flag, file)
            inputs.append(file)
    args.add("--out", out.path)
    args.add_all(ctx.files.srcs)
    ctx.actions.run(
        executable = ctx.executable._tiler,
        arguments = [args],
        inputs = inputs,
        outputs = [out],
        env = {"EZFS_THREADS": str(ctx.attr.threads)} if ctx.attr.threads else {},
        execution_requirements = {"cpu:%d" % ctx.attr.cores: ""} if ctx.attr.cores else {},
        mnemonic = "TerrainBlock",
        progress_message = "Cutting terrain tiles for %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

_block = rule(
    implementation = _block_impl,
    doc = "One quadtree tile and everything below it, as a directory of tile files and their index pages.",
    attrs = {
        "threads": attr.int(default = _BLOCK_THREADS, doc = "Threads to cut on (`EZFS_THREADS`); every core if 0."),
        "cores": attr.int(default = _BLOCK_CORES, doc = "Cores declared to Bazel (`cpu:N`); none if 0."),
        "level": attr.int(mandatory = True),
        "x": attr.int(mandatory = True),
        "y": attr.int(mandatory = True),
        "leaf_level": attr.int(mandatory = True),
        "page_levels": attr.int_list(mandatory = True),
        "srcs": attr.label_list(allow_files = [".tif"]),
        "datum": attr.string(mandatory = True, values = ["nad83-navd88", "wgs84-egm2008"]),
        "egm2008": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "geoid18": attr.label(allow_single_file = [".tif"]),
        "water": attr.label(allow_single_file = [".water"]),
        "fallback": attr.label(allow_single_file = [".tif"]),
        "fallback_water": attr.label(allow_single_file = [".water"]),
        "shore": attr.label(allow_single_file = [".shore"]),
        "_tiler": attr.label(default = "//tiler", executable = True, cfg = "exec"),
    },
)

def _carved_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    args = ctx.actions.args()
    args.add("carve")
    args.add("--dir", ctx.file.block.path)
    args.add("--leaf", ctx.attr.leaf_level)
    args.add_joined("--page-levels", ctx.attr.page_levels, join_with = ",")
    args.add("--out", out.path)
    args.add_all(ctx.files.carves)
    ctx.actions.run(
        executable = ctx.executable._tiler,
        arguments = [args],
        inputs = [ctx.file.block] + ctx.files.carves,
        outputs = [out],
        mnemonic = "TerrainCarve",
        progress_message = "Carving landmarks into %{label}",
        # The changed tiles are encoded on every core (tiler/src/carve.rs).
        execution_requirements = {"cpu:4": ""},
    )
    return [DefaultInfo(files = depset([out]))]

_carved = rule(
    implementation = _carved_impl,
    doc = "A block with landmarks' carves cut into it (tiler/src/carve.rs): a copy in which only the tiles a carve reaches differ.",
    attrs = {
        "block": attr.label(mandatory = True, allow_single_file = True),
        "carves": attr.label_list(allow_files = [".carve.json"]),
        "leaf_level": attr.int(mandatory = True),
        "page_levels": attr.int_list(mandatory = True),
        "_tiler": attr.label(default = "//tiler", executable = True, cfg = "exec"),
    },
)

def _fine_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    args = ctx.actions.args()
    args.add("--ground", ctx.file.ground.path)
    args.add("--leaf", ctx.attr.leaf_level)
    args.add("--name", ctx.label.name)
    args.add("--out", out.path)
    args.add_all(ctx.files.carves)
    ctx.actions.run(
        executable = ctx.executable._fine,
        arguments = [args],
        inputs = [ctx.file.ground] + ctx.files.carves,
        outputs = [out],
        mnemonic = "TerrainFine",
        progress_message = "Cutting the finer ground the carves of %{label} need",
    )
    return [
        DefaultInfo(files = depset([out])),
        TileSetInfo(
            name = ctx.label.name,
            dir = ctx.label.package + "/" + ctx.label.name,
            root_level = ctx.attr.leaf_level + 1,
            block_level = ctx.attr.leaf_level + 1,
            leaf_level = _FINEST,
            page_levels = [ctx.attr.leaf_level + 1],
            roots = None,
            patches = [],
        ),
    ]

# The finest level a carve may ask for (tiler/src/fine_main.rs).
_FINEST = 15

_fine = rule(
    implementation = _fine_impl,
    doc = """The ground finer than a set's leaf that one block's carves need (tiler/src/fine_main.rs).

A set of its own, `<name>`, in the directory `<name>`: one root a level
below the leaf for each tile a carve finer than the leaf reaches, each a
directory `<name>_<level>_<x>_<y>`; its roots are read from the directory
when the index is built. None if no carve is finer than the leaf.""",
    attrs = {
        "ground": attr.label(mandatory = True, allow_single_file = True, doc = "The block as cut, before the carves."),
        "carves": attr.label_list(allow_files = [".carve.json"]),
        "leaf_level": attr.int(mandatory = True),
        "_fine": attr.label(default = "//tiler:fine", executable = True, cfg = "exec"),
    },
)

def _linked_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    ctx.actions.symlink(output = out, target_file = ctx.file.block, progress_message = "Linking %{label}")
    return [DefaultInfo(files = depset([out]))]

_linked = rule(
    implementation = _linked_impl,
    doc = "A block no carve reaches, under the carved set's name: a link to the block as cut, with nothing copied or run.",
    attrs = {"block": attr.label(mandatory = True, allow_single_file = True)},
)

def _shore_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".shore")
    args = ctx.actions.args()
    args.add("--bounds=" + ",".join(ctx.attr.bounds))
    args.add("--leaf", ctx.attr.leaf_level)
    args.add("--datum", ctx.attr.datum)
    args.add("--egm2008", ctx.file.egm2008)
    inputs = ctx.files.srcs + [ctx.file.egm2008, ctx.file.osm]
    if ctx.file.geoid18:
        args.add("--geoid18", ctx.file.geoid18)
        inputs.append(ctx.file.geoid18)
    args.add("--osm", ctx.file.osm)
    args.add("--out", out)
    args.add_all(ctx.files.srcs)
    ctx.actions.run(
        executable = ctx.executable._tiler,
        arguments = [args],
        inputs = inputs,
        outputs = [out],
        mnemonic = "TerrainShore",
        progress_message = "Finding the coastline and the waters of %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

_shore = rule(
    implementation = _shore_impl,
    doc = """What OpenStreetMap says is water in a set of tiles: `<name>.shore`.

The coastline of the whole OpenStreetMap file and the outlines of the
waters that reach into `bounds`, each still water with its level, taken
from the elevation data inside its outline. The action holds every
source of the set in memory at once. The result is a database derived
from OpenStreetMap, under its Open Database License.""",
    attrs = {
        "osm": attr.label(mandatory = True, allow_single_file = [".pbf"]),
        "bounds": attr.string_list(mandatory = True, doc = "South, west, north and east edges, degrees."),
        "leaf_level": attr.int(mandatory = True),
        "srcs": attr.label_list(allow_files = [".tif"]),
        "datum": attr.string(mandatory = True, values = ["nad83-navd88", "wgs84-egm2008"]),
        "egm2008": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "geoid18": attr.label(allow_single_file = [".tif"]),
        "_tiler": attr.label(default = "//tiler:shore", executable = True, cfg = "exec"),
    },
)

def _top_impl(ctx):
    out = ctx.actions.declare_directory(ctx.label.name)
    args = ctx.actions.args()
    args.add("top")
    args.add("--level", ctx.attr.level)
    args.add("--x", ctx.attr.x)
    args.add("--y", ctx.attr.y)
    args.add("--block-level", ctx.attr.block_level)
    args.add("--leaf", ctx.attr.leaf_level)
    args.add_joined("--page-levels", ctx.attr.page_levels, join_with = ",")
    args.add("--out", out.path)
    args.add_all(ctx.files.blocks, expand_directories = False)
    ctx.actions.run(
        executable = ctx.executable._tiler,
        arguments = [args],
        inputs = ctx.files.blocks,
        outputs = [out],
        mnemonic = "TerrainTop",
        progress_message = "Building the upper levels of %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

_top = rule(
    implementation = _top_impl,
    doc = "The levels of a root tile above its blocks, built from the blocks' top tiles, with their index pages.",
    attrs = {
        "level": attr.int(mandatory = True),
        "x": attr.int(mandatory = True),
        "y": attr.int(mandatory = True),
        "block_level": attr.int(mandatory = True),
        "leaf_level": attr.int(mandatory = True),
        "page_levels": attr.int_list(mandatory = True),
        "blocks": attr.label_list(mandatory = True),
        "_tiler": attr.label(default = "//tiler", executable = True, cfg = "exec"),
    },
)

def _water_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".water")
    outline = [f for f in ctx.files.lakes if f.extension == "shp"]
    if len(outline) != 1:
        fail("lakes must hold exactly one .shp file")
    args = ctx.actions.args()
    args.add("--lakes", outline[0])
    args.add("--lake-surfaces", ctx.file.lake_surfaces)
    args.add("--out", out)
    args.add(ctx.file.src)
    ctx.actions.run(
        executable = ctx.executable._tiler,
        arguments = [args],
        inputs = [ctx.file.src, ctx.file.lake_surfaces] + ctx.files.lakes,
        outputs = [out],
        mnemonic = "Water",
        progress_message = "Finding the water in %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

water = rule(
    implementation = _water_impl,
    doc = """Where the water is in a global relief model, and how high its surface.

Relief models give the sea floor and some lake beds; tiles hold the
surface. The ocean is found by its connection to the open sea. Lakes come
from outlines: one that is not flat in the model must have its surface
height in `lake_surfaces`, or the build fails and lists it.""",
    attrs = {
        "src": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "lakes": attr.label(mandatory = True, allow_files = True),
        "lake_surfaces": attr.label(mandatory = True, allow_single_file = [".toml"]),
        "_tiler": attr.label(default = "//tiler:water", executable = True, cfg = "exec"),
    },
)

TileSetInfo = provider(
    doc = "What a set of terrain tiles holds.",
    fields = {
        "name": "the set's name",
        "dir": "workspace-relative directory holding its files",
        "root_level": "quadtree level of its root tiles",
        "block_level": "quadtree level its files are grouped into directories at",
        "leaf_level": "finest level it holds",
        "page_levels": "quadtree levels its index pages are rooted at",
        "roots": "list of (x, y) of its root tiles, or None for a set whose roots are the directories in `dir`, known when built",
        "patches": "sets of finer ground under it (`_fine`), indexed with it",
    },
)

def _tile_set_impl(ctx):
    return [
        DefaultInfo(files = depset(ctx.files.blocks + ctx.files.patches)),
        TileSetInfo(
            name = ctx.label.name,
            dir = ctx.label.package,
            root_level = ctx.attr.root_level,
            block_level = ctx.attr.block_level,
            leaf_level = ctx.attr.leaf_level,
            page_levels = ctx.attr.page_levels,
            roots = [[int(n) for n in root.split(",")] for root in ctx.attr.roots],
            patches = [patch[TileSetInfo] for patch in ctx.attr.patches],
        ),
    ]

_tile_set = rule(
    implementation = _tile_set_impl,
    attrs = {
        "root_level": attr.int(mandatory = True),
        "block_level": attr.int(mandatory = True),
        "leaf_level": attr.int(mandatory = True),
        "page_levels": attr.int_list(mandatory = True),
        "roots": attr.string_list(mandatory = True),
        "blocks": attr.label_list(mandatory = True),
        "patches": attr.label_list(providers = [TileSetInfo], doc = "Sets of finer ground under this one (`_fine`)."),
    },
)

def _holds(tile_set, level, x, y):
    """Whether a set holds the tile at (level, x, y)."""
    if tile_set.roots == None or level < tile_set.root_level or level > tile_set.leaf_level:
        return False
    up = level - tile_set.root_level
    return [x >> up, y >> up] in tile_set.roots

def _terrain_index_impl(ctx):
    sets = []
    for target in ctx.attr.sets:
        sets.append(target[TileSetInfo])
        sets.extend(target[TileSetInfo].patches)

    # Sets are whole subtrees, so two overlap exactly when a root of one
    # is held by the other. A set whose roots are known only when built
    # is checked when the index is (tiler/src/index.rs).
    for n, a in enumerate(sets):
        for b in sets[n + 1:]:
            for one, other in [(a, b), (b, a)]:
                for x, y in one.roots or []:
                    if _holds(other, one.root_level, x, y):
                        fail("tile sets %s and %s both hold tile %d/%d/%d" %
                             (a.name, b.name, one.root_level, x, y))

    # The layout is known here; the digests of each set's top pages need
    # the built directories. The format is in tiler/src/index.rs.
    layout = ctx.actions.declare_file(ctx.label.name + "_layout.json")
    ctx.actions.write(layout, json.encode_indent({
        "sets": [
            {
                "name": s.name,
                "dir": s.dir,
                "root_level": s.root_level,
                "block_level": s.block_level,
                "leaf_level": s.leaf_level,
                "page_levels": s.page_levels,
            } | ({"roots": s.roots} if s.roots != None else {"roots_from": s.name, "finer": True})
            for s in sets
        ],
    }, indent = "  ") + "\n")

    dirs = depset(transitive = [target[DefaultInfo].files for target in ctx.attr.sets])
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    args = ctx.actions.args()
    args.add("index")
    args.add("--layout", layout)
    args.add("--out", out)
    args.add_all(dirs, expand_directories = False)
    ctx.actions.run(
        executable = ctx.executable._tiler,
        arguments = [args],
        inputs = depset([layout], transitive = [dirs]),
        outputs = [out],
        mnemonic = "TerrainIndex",
        progress_message = "Indexing %{label}",
    )
    return [
        DefaultInfo(files = depset(
            [out],
            transitive = [target[DefaultInfo].files for target in ctx.attr.sets],
        )),
        # The root of the index alone, without the sets' tiles.
        OutputGroupInfo(index = depset([out])),
    ]

terrain_index = rule(
    implementation = _terrain_index_impl,
    doc = """All terrain there is: an index of tile sets, and their tiles.

`<name>.json` is the root of the index: the sets, where their files are,
and the digest of the top index page under each root tile. The pages,
which lie among the tiles, say which tiles exist and give a digest of
each; `terrain::Index` reads both. Sets must not overlap.""",
    attrs = {
        "sets": attr.label_list(mandatory = True, providers = [TileSetInfo]),
        "_tiler": attr.label(default = "//tiler", executable = True, cfg = "exec"),
    },
)

def _preview_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".png")
    args = ctx.actions.args()
    args.add("preview")
    args.add("--level", ctx.attr.level)
    args.add("--sea-level", ctx.file.sea_level)
    args.add("--out", out)
    args.add_all(ctx.files.blocks, expand_directories = False)
    ctx.actions.run(
        executable = ctx.executable._sea,
        arguments = [args],
        inputs = ctx.files.blocks + [ctx.file.sea_level],
        outputs = [out],
        mnemonic = "TerrainPreview",
        progress_message = "Drawing %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

_preview = rule(
    implementation = _preview_impl,
    attrs = {
        "level": attr.int(mandatory = True),
        "blocks": attr.label_list(mandatory = True),
        "sea_level": attr.label(mandatory = True, allow_single_file = [".geoid"]),
        "_sea": attr.label(default = "//tiler:sea", executable = True, cfg = "exec"),
    },
)

def _geoid_model_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".geoid")
    args = ctx.actions.args()
    args.add("geoid")
    args.add("--cells-per-degree", ctx.attr.cells_per_degree)
    args.add("--max-error", ctx.attr.max_error)
    args.add("--out", out)
    args.add(ctx.file.src)
    ctx.actions.run(
        executable = ctx.executable._sea,
        arguments = [args],
        inputs = [ctx.file.src],
        outputs = [out],
        mnemonic = "GeoidModel",
        progress_message = "Building geoid model %{label}",
    )
    return [DefaultInfo(files = depset([out]))]

geoid_model = rule(
    implementation = _geoid_model_impl,
    doc = """The simulation's model of sea level, thinned from a published global geoid grid.

The build fails if thinning changes any value of the source by more than
`max_error` metres.""",
    attrs = {
        "src": attr.label(mandatory = True, allow_single_file = [".tif"]),
        "cells_per_degree": attr.int(mandatory = True),
        "max_error": attr.string(mandatory = True),
        "_sea": attr.label(default = "//tiler:sea", executable = True, cfg = "exec"),
    },
)

# The model's tiles: 18 rows of 36, ten degrees to a side
# (`terrain_geoid::TILE`, `TileId::name`).
def _two(n):
    return ("0" if n < 10 else "") + str(n)

GEOID_TILES = ["%s_%s.geoid" % (_two(row), _two(column)) for row in range(18) for column in range(36)]

def _geoid_tiles_impl(ctx):
    outs = [ctx.actions.declare_file("%s/%s" % (ctx.label.name, name)) for name in GEOID_TILES + ["index.json"]]
    args = ctx.actions.args()
    args.add("geoid-tiles")
    args.add("--out", outs[0].dirname)
    args.add(ctx.file.model)
    ctx.actions.run(
        executable = ctx.executable._sea,
        arguments = [args],
        inputs = [ctx.file.model],
        outputs = outs,
        mnemonic = "GeoidTiles",
        progress_message = "Cutting geoid tiles %{label}",
    )
    return [DefaultInfo(files = depset(outs))]

geoid_tiles = rule(
    implementation = _geoid_tiles_impl,
    doc = """The simulation's geoid model cut into tiles, a file each in a directory of the rule's name.

A start reads only the tiles about it. Each tile has the model's own values.""",
    attrs = {
        "model": attr.label(mandatory = True, allow_single_file = [".geoid"]),
        "_sea": attr.label(default = "//tiler:sea", executable = True, cfg = "exec"),
    },
)

def _tops(set_name, roots, root_level, block_level, leaf_level, page_levels, blocks):
    """The levels of each root above a set's blocks, if they are below it."""
    tops = []
    if block_level > root_level:
        for x, y in roots:
            top = "%s_top_%d_%d_%d" % (set_name, root_level, x, y)
            _top(
                name = top,
                level = root_level,
                x = x,
                y = y,
                block_level = block_level,
                leaf_level = leaf_level,
                page_levels = page_levels,
                blocks = blocks,
            )
            tops.append(top)
    return tops

def terrain_tiles(
        name,
        root_level,
        leaf_level,
        roots,
        sources,
        source_datum,
        egm2008,
        sea_level,
        geoid18 = None,
        water = None,
        fallback = None,
        fallback_water = None,
        osm = None,
        block_level = None,
        preview_level = None,
        carves = None,
        **kwargs):
    """A set of terrain tiles: every tile under each of the given root tiles.

    Tiles hold heights above the WGS 84 ellipsoid at WGS 84 positions,
    whatever the source data uses; `source_datum` says what that is.

    The set is built in blocks: one action for each tile at `block_level`
    and everything below it, into a directory named
    `<name>_<block level>_<x>_<y>` holding tiles at `<level>/<x>/<y>.ter`.
    If the blocks are below the roots, one more action per root builds the
    levels above them into `<name>_top_<root level>_<x>_<y>`. Each action
    also writes the index pages of its directory, `<level>/<x>/<y>.page`,
    with a digest of every tile in it. List the set in a `terrain_index`
    to publish it.

    Args:
      name: the set's name, and the target for all its tiles.
      root_level: quadtree level of the root tiles.
      leaf_level: finest level to build.
      roots: (x, y) addresses of the root tiles.
      sources: source elevation files. Either a dict from 3DEP tile name
        (n38w123) to label, of which each block gets those it overlaps, or
        a list of labels that every block gets.
      source_datum: the datums of the sources. "nad83-navd88" is NAVD 88
        heights at NAD 83(2011) positions; "wgs84-egm2008" is heights
        above the EGM2008 geoid at WGS 84 positions.
      egm2008: the EGM2008 geoid model, as a GeoTIFF.
      sea_level: the simulation's geoid model, used to draw the preview.
      geoid18: the GEOID18 geoid model, for "nad83-navd88" sources.
      water: the water file of a "wgs84-egm2008" source, from `water`.
      fallback: a global relief model in "wgs84-egm2008" to take heights
        from where the sources have none.
      fallback_water: the water file of `fallback`.
      osm: an OpenStreetMap file that covers the set. Its coastline and
        its waters, with the heights, say what is water (tiler/src/hydro.rs).
        Needed for "nad83-navd88" sources, which do not say it themselves.
      block_level: quadtree level to build in blocks at; the root level
        unless given. Lower it for a set whose roots are too large to hold
        in memory at the leaf level.
      preview_level: if set, also draw `<name>_preview.png` at this level.
      carves: landmarks' carve files (`terrain::Carve`), by the block
        they reach, `{"<x>,<y>": [labels]}`: each block's carve step reads
        its own alone, so that a change to one landmark carves one block
        again and nothing before it. With them the
        tiles as cut from the sources are the set `<name>_ground`, in
        `<name>_ground_<block level>_<x>_<y>`, which what measures the
        world reads; each block is then copied with the carves cut into
        it (tiler/src/carve.rs) as `<name>`'s, which the page draws and
        everything laid on the ground is laid on: its tiles linked to the
        block as cut but those a carve changes, which are written anew
        with its index pages. A block no carve reaches is a link to the
        block as cut. A carve made from a
        survey that reads the terrain must read `<name>_ground`. A carve
        finer than the leaf (`terrain::Carve::level`) has ground of its
        own at the levels between, `<name>_fine_<x>_<y>` for its block,
        a set under this one that is indexed with it (tiler/src/fine_main.rs).
      **kwargs: passed to the set's target.
    """
    if block_level == None:
        block_level = root_level
    span = 1 << (block_level - root_level)
    page_levels = _page_levels(root_level, block_level, leaf_level)

    shore = None
    if osm:
        shore = name + "_shore"
        size = 180.0 / (1 << root_level)
        _shore(
            name = shore,
            osm = osm,
            bounds = [str(edge) for edge in [
                min([y for _, y in roots]) * size - 90,
                min([x for x, _ in roots]) * size - 180,
                (max([y for _, y in roots]) + 1) * size - 90,
                (max([x for x, _ in roots]) + 1) * size - 180,
            ]],
            leaf_level = leaf_level,
            datum = source_datum,
            egm2008 = egm2008,
            geoid18 = geoid18,
            srcs = sources if type(sources) == "list" else sources.values(),
        )

    ground = name + "_ground" if carves != None else name
    patches = []
    blocks = []
    for root_x, root_y in roots:
        for x in range(root_x * span, (root_x + 1) * span):
            for y in range(root_y * span, (root_y + 1) * span):
                block = "%s_%d_%d_%d" % (ground, block_level, x, y)
                _block(
                    name = block,
                    level = block_level,
                    x = x,
                    y = y,
                    leaf_level = leaf_level,
                    page_levels = page_levels,
                    datum = source_datum,
                    egm2008 = egm2008,
                    geoid18 = geoid18,
                    water = water,
                    fallback = fallback,
                    fallback_water = fallback_water,
                    shore = shore,
                    srcs = sources if type(sources) == "list" else [
                        label
                        for tile, label in sources.items()
                        if _overlaps(_source_bounds(tile), block_level, x, y)
                    ],
                )
                blocks.append(block)

    if carves != None:
        _tile_set(
            name = ground,
            root_level = root_level,
            block_level = block_level,
            leaf_level = leaf_level,
            page_levels = page_levels,
            roots = ["%d,%d" % (x, y) for x, y in roots],
            blocks = blocks + _tops(ground, roots, root_level, block_level, leaf_level, page_levels, blocks),
            visibility = kwargs.get("visibility"),
        )
        carved = []
        for block in blocks:
            target = name + block[len(ground):]
            _, _, x, y = target.rsplit("_", 3)
            reaching = carves.get("%s,%s" % (x, y), [])
            if reaching:
                _carved(
                    name = target,
                    block = block,
                    carves = reaching,
                    leaf_level = leaf_level,
                    page_levels = page_levels,
                )
                _fine(
                    name = "%s_fine_%s_%s" % (name, x, y),
                    ground = block,
                    carves = reaching,
                    leaf_level = leaf_level,
                )
                patches.append("%s_fine_%s_%s" % (name, x, y))
            else:
                _linked(name = target, block = block)
            carved.append(target)
        blocks = carved

    _tile_set(
        name = name,
        root_level = root_level,
        block_level = block_level,
        leaf_level = leaf_level,
        page_levels = page_levels,
        roots = ["%d,%d" % (x, y) for x, y in roots],
        blocks = blocks + _tops(name, roots, root_level, block_level, leaf_level, page_levels, blocks),
        patches = patches,
        **kwargs
    )
    if preview_level != None:
        _preview(
            name = name + "_preview",
            level = preview_level,
            blocks = blocks,
            sea_level = sea_level,
        )
