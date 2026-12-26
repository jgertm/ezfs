"""Builds the tiles of the land's colour: land/src/main.rs, README "The land's colour"."""

LandSetInfo = provider(
    doc = "A set of tiles of the land: what the root of the index lists.",
    fields = ["name", "root_level", "leaf_level", "page_levels", "roots", "dirs"],
)

def _land_set_impl(ctx):
    name = ctx.label.name
    roots = [[int(n) for n in root.split(",")] for root in ctx.attr.roots]
    dirs = [
        ctx.actions.declare_directory("%s_%d_%d_%d" % (name, ctx.attr.root_level, x, y))
        for x, y in roots
    ]
    window = ctx.actions.declare_file(name + ".window")
    crop = ctx.actions.args()
    crop.add("crop")
    crop.add_joined("--extent", ctx.attr.extent, join_with = ",")
    crop.add_joined("--window", ctx.attr.window, join_with = ",")
    crop.add("--out", window)
    crop.add_all(ctx.files.images)
    ctx.actions.run(
        executable = ctx.executable._convert,
        arguments = [crop],
        inputs = ctx.files.images,
        outputs = [window],
        mnemonic = "LandCrop",
        progress_message = "Land: the window of %{label}",
        # Four of the images decoded at a time (1.4 GB each at 500 m).
        env = {"EZFS_THREADS": "4"},
        resource_set = _four,
    )
    report = ctx.actions.declare_file(name + ".report.json")
    args = ctx.actions.args()
    args.add("tiles")
    args.add("--window", window)
    args.add("--cmf", ctx.file.cmf)
    args.add("--d65", ctx.file.d65)
    args.add("--root-level", ctx.attr.root_level)
    args.add("--leaf-level", ctx.attr.leaf_level)
    args.add("--background-level", ctx.attr.background_level)
    args.add_joined("--page-levels", ctx.attr.page_levels, join_with = ",")
    args.add_joined("--mask-levels", ctx.attr.mask_levels, join_with = ",")
    terrain = [f for f in ctx.files.terrain if f.is_directory]
    args.add_all(terrain, before_each = "--terrain", expand_directories = False)
    if ctx.file.beaches:
        args.add("--beaches", ctx.file.beaches)
    if ctx.file.habitat:
        args.add("--habitat", ctx.file.habitat)
    if ctx.file.woods:
        args.add("--woods", ctx.file.woods)
    args.add("--report", report)
    args.add_all(dirs, expand_directories = False)
    ctx.actions.run(
        executable = ctx.executable._convert,
        arguments = [args],
        inputs = [window, ctx.file.cmf, ctx.file.d65] + terrain + ([ctx.file.beaches] if ctx.file.beaches else []) + ([ctx.file.habitat] if ctx.file.habitat else []) + ([ctx.file.woods] if ctx.file.woods else []),
        outputs = dirs + [report],
        mnemonic = "LandTiles",
        progress_message = "Land: the tiles of %{label}",
        env = {"EZFS_THREADS": "8"},
        resource_set = _eight,
    )
    return [
        DefaultInfo(files = depset(dirs)),
        OutputGroupInfo(report = depset([report]), window = depset([window])),
        LandSetInfo(
            name = name,
            root_level = ctx.attr.root_level,
            leaf_level = ctx.attr.leaf_level,
            page_levels = ctx.attr.page_levels,
            roots = roots,
            dirs = dirs,
        ),
    ]

def _four(_os, _inputs):
    return {"cpu": 4}

def _eight(_os, _inputs):
    return {"cpu": 8}

land_set = rule(
    implementation = _land_set_impl,
    doc = """A set of tiles of the land's colour, from twelve monthly images of the Blue Marble.

A directory for each root tile, `<name>_<level>_<x>_<y>`, of `.land`
files (land/src/lib.rs) and index pages, from the root level down to
the leaf level, wherever the terrain has land.""",
    attrs = {
        "background_level": attr.int(default = 0, doc = "Finest background colour level; zero uses leaf_level. Beyond this only sand and habitat neighbourhoods are built."),
        "beaches": attr.label(allow_single_file = [".pbf"]),
        "habitat": attr.label(allow_single_file = [".bin"]),
        "woods": attr.label(allow_single_file = [".bin"], doc = "How much of the ground is the floor of a wood: landmark/vegetation/floor.rs."),
        "images": attr.label_list(mandatory = True, allow_files = [".jpg"], doc = "The twelve months' images, January first."),
        "extent": attr.string_list(mandatory = True, doc = "West, south, east and north of what the images cover, degrees."),
        "window": attr.string_list(mandatory = True, doc = "West, south, east and north of what the set needs of them, degrees."),
        "root_level": attr.int(mandatory = True),
        "roots": attr.string_list(mandatory = True, doc = "The root tiles, each \"x,y\"."),
        "leaf_level": attr.int(mandatory = True),
        "page_levels": attr.int_list(mandatory = True),
        "mask_levels": attr.int_list(mandatory = True, doc = "The levels of terrain tiles that say where the land is, finest first."),
        "terrain": attr.label_list(mandatory = True, doc = "The terrain's sets, their directories of tiles."),
        "cmf": attr.label(default = "@sky_data//:cie_1931", allow_single_file = True),
        "d65": attr.label(default = "@sky_data//:cie_d65", allow_single_file = True),
        "_convert": attr.label(default = "//land:convert", executable = True, cfg = "exec"),
    },
)

def _land_index_impl(ctx):
    sets = [s[LandSetInfo] for s in ctx.attr.sets]
    layout = ctx.actions.declare_file(ctx.label.name + "_layout.json")
    ctx.actions.write(layout, json.encode_indent({
        "sets": [{
            "name": s.name,
            "dir": ctx.label.package,
            "root_level": s.root_level,
            "block_level": s.root_level,
            "leaf_level": s.leaf_level,
            "page_levels": s.page_levels,
            "extension": "land",
            "roots": s.roots,
        } for s in sets],
    }, indent = "  ") + "\n")
    dirs = [d for s in sets for d in s.dirs]
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    args = ctx.actions.args()
    args.add("index")
    args.add("--layout", layout)
    args.add("--out", out)
    args.add_all(dirs, expand_directories = False)
    ctx.actions.run(
        executable = ctx.executable._convert,
        arguments = [args],
        inputs = [layout] + dirs,
        outputs = [out],
        mnemonic = "LandIndex",
        progress_message = "Indexing %{label}",
    )
    return [
        DefaultInfo(files = depset([out] + dirs)),
        OutputGroupInfo(index = depset([out]), tiles = depset(dirs)),
    ]

land_index = rule(
    implementation = _land_index_impl,
    doc = "The root of the land's index, `<name>.json`, a `terrain::Index` whose files end in `.land`, and the sets' directories.",
    attrs = {
        "sets": attr.label_list(mandatory = True, providers = [LandSetInfo]),
        "_convert": attr.label(default = "//land:convert", executable = True, cfg = "exec"),
    },
)
