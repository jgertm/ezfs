"""Stream surveyed street trees: a band of species, cut into tiles of the grid (`TILES`, landmark/vegetation/main.rs)."""
load("//landmark:defs.bzl", "LandmarkInfo")

def _vegetation_impl(ctx):
    entry = ctx.actions.declare_file(ctx.label.name + ".landmark.json")
    report = ctx.actions.declare_file(ctx.label.name + ".coverage.json")
    meshes = ctx.actions.declare_directory(ctx.label.name)
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    # Grounds and roads do not replace the ordinary mapped buildings.
    ctx.actions.write(ownership, '{"osm_ways": [], "osm_relations": []}\n')
    args = ctx.actions.args()
    args.add("--map", ctx.file.map)
    args.add("--inventory", ctx.file.inventory)
    args.add("--canopy", ctx.file.canopy)
    args.add("--band", ctx.attr.band)
    args.add("--name", ctx.attr.title)
    args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
    args.add("--entry", entry)
    args.add("--report", report)
    args.add("--out", meshes.path)
    args.add("--path", meshes.short_path)
    args.add("--clear", ctx.file.clear)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = [ctx.file.inventory, ctx.file.map, ctx.file.canopy, ctx.file.clear] + ctx.files.terrain,
        outputs = [entry, report, meshes],
        mnemonic = "StreetTreeScenery",
        progress_message = "Laying vegetation scenery %{label}",
    )
    return [
        DefaultInfo(files = depset([meshes])),
        LandmarkInfo(entry = entry, meshes = [meshes], ownership = ownership),
        OutputGroupInfo(entry = depset([entry]), coverage = depset([report])),
    ]

vegetation = rule(
    implementation = _vegetation_impl,
    attrs = {
        "map": attr.label(default = "//assets/landmarks:sf_tree_map", allow_single_file = True),
        "inventory": attr.label(default = "//assets/vegetation:sf_corridor.csv", allow_single_file = True),
        "canopy": attr.label(default = "//assets/vegetation:canopy", allow_single_file = True),
        "band": attr.int(mandatory = True),
        "title": attr.string(mandatory = True),
        "terrain": attr.label(default = "//assets/terrain:bay_area"),
        "clear": attr.label(default = "//assets/bridges:clear", allow_single_file = [".json"], doc = "Where no tree stands: landmark/vegetation/clear.rs."),
        "_tool": attr.label(default = "//landmark/vegetation", executable = True, cfg = "exec"),
    },
)

def _sixteen(_os, _inputs):
    return {"cpu": 16}

def _regional_impl(ctx):
    meshes = ctx.actions.declare_directory(ctx.label.name)
    entries = ctx.actions.declare_file(ctx.label.name + ".entries.json")
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    ctx.actions.write(ownership, '{"osm_ways":[],"osm_relations":[]}\n')
    args = ctx.actions.args()
    args.add("regional")
    args.add("--street-density", ctx.file.density)
    args.add("--map", ctx.file.map)
    args.add("--out", meshes.path)
    args.add("--path", meshes.short_path)
    args.add("--entry", entries)
    args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
    args.add("--clear", ctx.file.clear)
    args.add_joined("--surveyed", ctx.files.surveyed, join_with = ",", omit_if_empty = True)
    ctx.actions.run(executable = ctx.executable._tool, arguments = [args], inputs = [ctx.file.map, ctx.file.density, ctx.file.clear] + ctx.files.surveyed + ctx.files.terrain, outputs = [entries, meshes], mnemonic = "RegionalTrees", env = {"EZFS_THREADS": "16"}, resource_set = _sixteen)
    return [DefaultInfo(files = depset([entries, meshes])), LandmarkInfo(entry = entries, meshes = [meshes], ownership = ownership)]

regional_vegetation = rule(implementation = _regional_impl, attrs = {
    "surveyed": attr.label_list(allow_files = [".json"], doc = "Measured trees, which replace the estimated trees of their ground: surveyor/src/crowns.rs."),
    "density": attr.label(default = "//assets/vegetation:street_density.json", allow_single_file = True),
    "map": attr.label(default = "@openstreetmap//:norcal", allow_single_file = True),
    "terrain": attr.label(default = "//assets/terrain:bay_area"),
    "clear": attr.label(default = "//assets/bridges:clear", allow_single_file = [".json"], doc = "Where no tree stands: landmark/vegetation/clear.rs."),
    "_tool": attr.label(default = "//landmark/vegetation", executable = True, cfg = "exec"),
})
