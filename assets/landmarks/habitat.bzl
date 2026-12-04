"""Stream local non-tree clumps independently of regional trees."""
load("//landmark:defs.bzl", "LandmarkInfo")

def _habitat_impl(ctx):
    meshes = ctx.actions.declare_directory(ctx.label.name)
    entries = ctx.actions.declare_file(ctx.label.name + ".entries.json")
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    report = ctx.actions.declare_file(ctx.label.name + ".report.json")
    ctx.actions.write(ownership, '{"osm_ways":[],"osm_relations":[]}\n')
    terrain = [f for f in ctx.files.terrain if f.is_directory]
    args = ctx.actions.args()
    args.add("--roots", ctx.file.roots)
    args.add("--out", meshes.path)
    args.add("--path", meshes.short_path)
    args.add("--entry", entries)
    args.add("--report", report)
    args.add_joined("--terrain", terrain, join_with = ",", expand_directories = False)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = [ctx.file.roots] + terrain,
        outputs = [entries, meshes, report],
        mnemonic = "GroundVegetation",
    )
    return [
        DefaultInfo(files = depset([entries, meshes, report])),
        LandmarkInfo(entry = entries, meshes = [meshes], ownership = ownership),
    ]

habitat_clumps = rule(
    implementation = _habitat_impl,
    attrs = {
        "roots": attr.label(default = "//assets/vegetation:habitat_roots.json", allow_single_file = True),
        "terrain": attr.label(default = "//assets/terrain:bay_area"),
        "_tool": attr.label(default = "//habitat:clumps", executable = True, cfg = "exec"),
    },
)
