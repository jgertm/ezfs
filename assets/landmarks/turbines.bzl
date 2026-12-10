"""Build the inventory's wind turbines in a box on the terrain (landmark/turbines)."""
load("//landmark:defs.bzl", "LandmarkInfo")

def _impl(ctx):
    meshes = ctx.actions.declare_directory(ctx.label.name)
    entries = ctx.actions.declare_file(ctx.label.name + ".entries.json")
    survey = ctx.actions.declare_file(ctx.label.name + ".survey.json")
    positions = ctx.actions.declare_file(ctx.label.name + ".positions.json")
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    ctx.actions.write(ownership, '{"osm_ways":[],"osm_relations":[]}\n')
    args = ctx.actions.args()
    args.add("--inventory", ctx.file.inventory)
    args.add("--dof", ctx.file.dof)
    args.add_joined("--bounds", ctx.attr.bounds, join_with = ",")
    args.add_joined("--grids", ctx.files.grids, join_with = ",")
    args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
    args.add("--out", meshes.path)
    args.add("--path", meshes.short_path)
    args.add("--entries", entries)
    args.add("--survey", survey)
    args.add("--positions", positions)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = [ctx.file.inventory, ctx.file.dof] + ctx.files.terrain + ctx.files.grids,
        outputs = [entries, meshes, survey, positions],
        mnemonic = "WindTurbines",
    )
    return [
        DefaultInfo(files = depset([entries, meshes, survey])),
        LandmarkInfo(entry = entries, meshes = [meshes], ownership = ownership),
        OutputGroupInfo(survey = depset([survey]), positions = depset([positions])),
    ]

turbines = rule(implementation = _impl, attrs = {
    "inventory": attr.label(default = "@uswtdb//:inventory", allow_single_file = True),
    "dof": attr.label(default = "@faa_dof//:california", allow_single_file = True),
    "bounds": attr.string_list(mandatory = True, doc = "South, west, north and east edges, degrees."),
    "grids": attr.label_list(default = ["@geoids//:nadcon5_" + pair for pair in ["1986_harn", "harn_fbn", "fbn_2007", "2007_2011"]], allow_files = True),
    "terrain": attr.label(default = "//assets/terrain:bay_area_ground"),
    "_tool": attr.label(default = "//landmark/turbines", executable = True, cfg = "exec"),
})
