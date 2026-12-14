"""Builds the roads' tiles from OpenStreetMap: `road/src/` documents the files."""

def _power(n):
    result = 1
    for _ in range(n):
        result *= 2
    return result

def _one(_os, _inputs):
    return {"cpu": 1}

def _two(_os, _inputs):
    return {"cpu": 2}

def _eight(_os, _inputs):
    return {"cpu": 8}

def _sixteen(_os, _inputs):
    return {"cpu": 16}

_CORES = {1: _one, 2: _two, 8: _eight, 16: _sixteen}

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

    partition = ctx.attr.partition_level
    root_ids = [(ctx.attr.root_level, x, y) for x, y in roots]
    block_ids = [(ctx.attr.block_level, x, y) for x, y in blocks]
    if partition <= ctx.attr.block_level or partition > ctx.attr.leaf_level:
        fail("the partition level must be below the page roots and at or above the leaves")
    ratio = _power(partition - ctx.attr.block_level)
    fine = {b: [
        (partition, b[1] * ratio + x, b[2] * ratio + y)
        for x in range(ratio)
        for y in range(ratio)
    ] for b in block_ids}
    groups = root_ids + block_ids + [g for b in block_ids for g in fine[b]]
    work = name + "_work/"

    def file(filename):
        return ctx.actions.declare_file(work + filename)

    def key(block):
        return "%d_%d_%d" % block

    maps = file("ways")
    outlines = file("outlines")
    land = file("land")
    lit = file("lit")
    urban = file("urban")
    tunnels = file("tunnels")
    net = file("network")
    inventory = file("network.json")
    light = file("light.json")
    ways = {g: file(key(g) + ".ways") for g in groups}
    ids = {g: file(key(g) + ".ids") for g in groups}
    lines = {g: file(key(g) + ".lines") for g in groups}
    glows = {g: file(key(g) + ".light") for g in groups}
    sizes = {g: file(key(g) + ".sizes") for g in groups}
    parts = {g: file(key(g) + ".tar") for g in groups}
    page_tars = {g: file(key(g) + ".pages.tar") for g in root_ids + block_ids}

    def action(phase, inputs, outputs, cores, block = None):
        args = ctx.actions.args()
        args.add("--phase", phase)
        args.add("--work", maps.dirname)
        args.add("--package", ctx.label.package)
        args.add("--partition-level", partition)
        args.add("--name", name)
        args.add("--jurisdiction", ctx.attr.jurisdiction)
        args.add("--root-level", ctx.attr.root_level)
        args.add_joined("--roots", ctx.attr.roots, join_with = ";")
        args.add("--block-level", ctx.attr.block_level)
        args.add_joined("--blocks", ctx.attr.blocks, join_with = ";")
        args.add("--leaf", ctx.attr.leaf_level)
        args.add_joined("--page-levels", page_levels, join_with = ",")
        args.add("--out", report.dirname)
        args.add("--report", report.path)
        if block:
            args.add("--block", "%d,%d,%d" % block)
        if phase == "network":
            args.add_all(ctx.files.bridges, before_each = "--bridge")
            if ctx.file.spans:
                args.add("--spans", ctx.file.spans)
                args.add("--summaries", ctx.file.summaries)
        args.add(ctx.file.src.path)
        ctx.actions.run(
            executable = ctx.executable._paver,
            arguments = [args],
            inputs = inputs,
            outputs = outputs,
            mnemonic = "Road" + phase.capitalize(),
            progress_message = "Roads: " + phase + " of %{label}" + (" in " + key(block) if block else ""),
            env = {"EZFS_THREADS": str(cores)},
            resource_set = _CORES[cores],
        )

    action("map", [ctx.file.src], [maps, outlines, tunnels], 16)
    calibration = [file(key(g) + ".calibration.json") for b in block_ids for g in fine[b]]
    action("land", [outlines, maps], [land, lit, urban] + calibration, 8)
    action("network", [maps, lit, urban, tunnels] + ctx.files.bridges + ctx.files.spans + ctx.files.summaries, [net, inventory] + ways.values(), 8)
    for g in groups:
        action("cut", [ways[g]], [ids[g], lines[g]], 2, g)
    action("light", [net, land] + ids.values(), [light] + glows.values(), 8)
    for g in groups:
        action("encode", [lines[g], glows[g]], [parts[g], sizes[g]], 2, g)
    directories = dict(zip(root_ids + block_ids, dirs))
    for g in block_ids:
        action("pages", [parts[g]] + [parts[f] for f in fine[g]], [directories[g], page_tars[g]], 1, g)
    for g in root_ids:
        divisor = _power(ctx.attr.block_level - ctx.attr.root_level)
        children = [directories[b] for b in block_ids if b[1] // divisor == g[1] and b[2] // divisor == g[2]]
        action("pages", [parts[g]] + children, [directories[g], page_tars[g]], 1, g)
    action("report", [inventory, light] + sizes.values(), [report], 1)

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
            calibration = depset(calibration),
            packed = depset(parts.values() + page_tars.values()),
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
        "partition_level": attr.int(default = 10),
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
        "_paver": attr.label(default = "//paver", executable = True, cfg = "exec"),
        "_tiler": attr.label(default = "//tiler", executable = True, cfg = "exec"),
    },
)
