"""Terrain-following cemetery scenery, using the shared pinned regional map."""
load("//landmark:defs.bzl", "LandmarkInfo")

def _cemetery_impl(ctx):
    entry = ctx.actions.declare_file(ctx.label.name + ".landmark.json")
    report = ctx.actions.declare_file(ctx.label.name + ".coverage.json")
    meshes = [ctx.actions.declare_file(ctx.label.name + ".%d.lmk" % i) for i in range(3)]
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    args = ctx.actions.args()
    args.add("--map", ctx.file.map)
    args.add("--name", ctx.attr.title)
    args.add_joined("--terrain", ctx.files.terrain, join_with = ",", expand_directories = False)
    args.add("--entry", entry)
    args.add("--report", report)
    args.add("--ownership", ownership)
    if ctx.attr.millionaires_row:
        args.add("--millionaires-row")
    args.add_joined("--out", meshes, join_with = ",")
    args.add_joined("--path", [m.short_path for m in meshes], join_with = ",")
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = [ctx.file.map] + ctx.files.terrain,
        outputs = [entry, report, ownership] + meshes,
        mnemonic = "CemeteryScenery",
        progress_message = "Laying cemetery scenery %{label}",
    )
    return [
        DefaultInfo(files = depset(meshes)),
        LandmarkInfo(entry = entry, meshes = meshes, ownership = ownership),
        OutputGroupInfo(entry = depset([entry]), coverage = depset([report]), ownership = depset([ownership])),
    ]

cemetery = rule(
    implementation = _cemetery_impl,
    attrs = {
        "map": attr.label(mandatory = True, allow_single_file = True),
        "title": attr.string(mandatory = True),
        "millionaires_row": attr.bool(),
        "terrain": attr.label(default = "//assets/terrain:bay_area"),
        "_tool": attr.label(default = "//landmark/cemetery", executable = True, cfg = "exec"),
    },
)
