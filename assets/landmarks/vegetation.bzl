"""The trees of a region, in tiles of the grid (`TILES`, landmark/src/trees.rs)."""
load("//landmark:defs.bzl", "LandmarkInfo")

def _sixteen(_os, _inputs):
    return {"cpu": 16}

def _regional_impl(ctx):
    meshes = ctx.actions.declare_directory(ctx.label.name)
    entries = ctx.actions.declare_file(ctx.label.name + ".entries.json")
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    ctx.actions.write(ownership, '{"osm_ways":[],"osm_relations":[]}\n')
    args = ctx.actions.args()
    args.add("trees")
    args.add("--street-density", ctx.file.density)
    args.add("--map", ctx.file.map)
    args.add("--out", meshes.path)
    args.add("--path", meshes.short_path)
    args.add("--entry", entries)
    args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
    args.add("--clear", ctx.file.clear)
    args.add_joined("--surveyed", ctx.files.surveyed, join_with = ",", omit_if_empty = True)
    args.add_joined("--landfire", ctx.files.landfire, join_with = ",")
    args.add("--woods", ctx.file.woods)
    args.add("--planted", ctx.file.planted)
    args.add("--inventory", ctx.file.inventory)
    args.add("--canopy", ctx.file.canopy)
    unmapped = {"--paved": ctx.files.paved, "--warehouses": ctx.files.warehouses, "--tunnels": ctx.files.tunnels}
    for flag, files in unmapped.items():
        args.add_joined(flag, files, join_with = ",", omit_if_empty = True)
    ctx.actions.run(executable = ctx.executable._tool, arguments = [args], inputs = [ctx.file.map, ctx.file.density, ctx.file.clear, ctx.file.woods, ctx.file.planted, ctx.file.inventory, ctx.file.canopy] + ctx.files.landfire + ctx.files.surveyed + ctx.files.terrain + ctx.files.paved + ctx.files.warehouses + ctx.files.tunnels, outputs = [entries, meshes], mnemonic = "RegionalTrees", env = {"EZFS_THREADS": "16"}, resource_set = _sixteen)
    return [DefaultInfo(files = depset([entries, meshes])), LandmarkInfo(entry = entries, meshes = [meshes], ownership = ownership)]

regional_vegetation = rule(implementation = _regional_impl, attrs = {
    "surveyed": attr.label_list(allow_files = [".json"], doc = "Measured trees, which replace the estimated trees of their ground: surveyor/src/crowns.rs."),
    "paved": attr.label_list(allow_files = [".json"], doc = "The paved ground of landmarks: landmark/vegetation/unmapped.rs."),
    "warehouses": attr.label_list(allow_files = [".json"]),
    "tunnels": attr.label_list(allow_files = [".json"]),
    "density": attr.label(default = "//assets/vegetation:street_density.json", allow_single_file = True),
    "landfire": attr.label_list(default = ["@landfire//:type", "@landfire//:cover", "@landfire//:height"], allow_files = True, doc = "The type, the cover and the height of the woods."),
    "woods": attr.label(default = "//assets/vegetation:woods.json", allow_single_file = True),
    "planted": attr.label(default = "//assets/vegetation:planted.json", allow_single_file = True),
    "inventory": attr.label(default = "//assets/vegetation:sf_corridor.csv", allow_single_file = True),
    "canopy": attr.label(default = "//assets/vegetation:canopy", allow_single_file = True),
    "map": attr.label(default = "@openstreetmap//:norcal", allow_single_file = True),
    "terrain": attr.label(default = "//assets/terrain:bay_area"),
    "clear": attr.label(default = "//assets/bridges:clear", allow_single_file = [".json"], doc = "Where no tree stands: landmark/vegetation/clear.rs."),
    "_tool": attr.label(default = "//landmark/vegetation", executable = True, cfg = "exec"),
})
