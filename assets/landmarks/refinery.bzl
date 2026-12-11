"""An industrial site's tanks, stacks, pier and lights: landmark/refinery/README.md."""
load("//landmark:defs.bzl", "LandmarkInfo")

# The levels the tool writes (landmark/refinery/README.md).
MESHES = ["tanks.0", "tanks.1", "tanks.2", "stacks.0", "stacks.1", "pier.0"]

def _impl(ctx):
    # Each file, not a directory: the regional buildings read the
    # coarsest levels by name (building/defs.bzl).
    meshes = [ctx.actions.declare_file("%s/%s.lmk" % (ctx.label.name, level)) for level in MESHES]
    # The pier's own lamps, which light its deck: the pier's entry names them.
    meshes.append(ctx.actions.declare_file(ctx.label.name + "/pier.lights.json"))
    entries = ctx.actions.declare_file(ctx.label.name + ".entries.json")
    lights = ctx.actions.declare_file(ctx.label.name + ".lights.json")
    positions = ctx.actions.declare_file(ctx.label.name + ".positions.json")
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    survey = ctx.actions.declare_file(ctx.label.name + ".survey.json")
    args = ctx.actions.args()
    args.add("--name", ctx.attr.title)
    args.add("--map", ctx.file.map)
    args.add("--dof", ctx.file.dof)
    args.add_joined("--bounds", ctx.attr.bounds, join_with = ",")
    args.add("--pier", ctx.attr.pier)
    args.add_all(ctx.files.terrain, before_each = "--terrain", expand_directories = False)
    args.add("--out", meshes[0].dirname)
    args.add("--path", meshes[0].short_path.rpartition("/")[0])
    args.add("--entries", entries)
    args.add("--lights", lights)
    args.add("--positions", positions)
    args.add("--ownership", ownership)
    args.add("--survey", survey)
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [args],
        inputs = [ctx.file.map, ctx.file.dof] + ctx.files.terrain,
        outputs = meshes + [entries, lights, positions, ownership, survey],
        mnemonic = "IndustrialSite",
        progress_message = "Building the tanks and stacks of %{label}",
    )
    return [
        DefaultInfo(files = depset([entries, survey] + meshes)),
        LandmarkInfo(entry = entries, meshes = meshes, ownership = ownership),
        OutputGroupInfo(
            lights = depset([lights]),
            positions = depset([positions]),
            ownership = depset([ownership]),
            survey = depset([survey]),
        ),
    ]

industrial_site = rule(
    implementation = _impl,
    doc = "A cylinder for each mapped storage tank, a stack for each mapped chimney and listed obstacle, a mapped pier's deck, and lights.",
    attrs = {
        "title": attr.string(mandatory = True, doc = "What its landmarks are called."),
        "map": attr.label(mandatory = True, allow_single_file = True, doc = "The OpenStreetMap extract (`osm_extract`)."),
        "bounds": attr.string_list(mandatory = True, doc = "South, west, north and east edges of the site, degrees."),
        "pier": attr.string(mandatory = True, doc = "The OSM way of the pier drawn as a deck."),
        "dof": attr.label(default = "@faa_dof//:california", allow_single_file = True),
        "terrain": attr.label(default = "//assets/terrain:bay_area"),
        "_tool": attr.label(default = "//landmark/refinery", executable = True, cfg = "exec"),
    },
)
