"""The towers and wires of an overhead power line: landmark/power/README.md."""
load("//landmark:defs.bzl", "LandmarkInfo")

# How many levels of detail the tool writes (landmark/power/README.md).
LEVELS = 5

def _impl(ctx):
    # Each file, not a directory: the regional buildings read the
    # coarsest levels by name (building/defs.bzl).
    meshes = [
        ctx.actions.declare_file("%s/%d.%d.lmk" % (ctx.label.name, group, level))
        for group in range(ctx.attr.groups)
        for level in range(LEVELS)
    ]
    entries = ctx.actions.declare_file(ctx.label.name + ".entries.json")
    positions = ctx.actions.declare_file(ctx.label.name + ".positions.json")
    survey = ctx.actions.declare_file(ctx.label.name + ".survey.json")
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    ctx.actions.write(ownership, '{"osm_ways":[],"osm_relations":[]}\n')
    args = ctx.actions.args()
    args.add("--description", ctx.file.description)
    args.add("--map", ctx.file.map)
    args.add("--dof", ctx.file.dof)
    args.add_all(ctx.files.terrain, before_each = "--terrain", expand_directories = False)
    args.add("--groups", ctx.attr.groups)
    args.add("--out", meshes[0].dirname)
    args.add("--path", meshes[0].short_path.rpartition("/")[0])
    args.add("--entries", entries)
    args.add("--positions", positions)
    args.add("--survey", survey)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = [ctx.file.description, ctx.file.map, ctx.file.dof] + ctx.files.terrain,
        outputs = meshes + [entries, positions, survey],
        mnemonic = "PowerLine",
        progress_message = "Building the towers and wires of %{label}",
    )
    return [
        DefaultInfo(files = depset([entries, survey] + meshes)),
        LandmarkInfo(entry = entries, meshes = meshes, ownership = ownership),
        OutputGroupInfo(positions = depset([positions]), survey = depset([survey])),
    ]

power_line = rule(
    implementation = _impl,
    doc = "The lattice towers and wires of a mapped power line, as tall as the FAA lists them.",
    attrs = {
        "description": attr.label(mandatory = True, allow_single_file = True, doc = "The line and the shape of its towers, JSON."),
        "groups": attr.int(mandatory = True, doc = "The landmarks the line is cut into: one for each four towers."),
        "map": attr.label(mandatory = True, allow_single_file = True, doc = "The OpenStreetMap extract (`osm_extract`)."),
        "dof": attr.label(default = "@faa_dof//:california", allow_single_file = True),
        "terrain": attr.label(default = "//assets/terrain:bay_area"),
        "_tool": attr.label(default = "//landmark/power", executable = True, cfg = "exec"),
    },
)
