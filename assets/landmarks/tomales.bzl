"""Expose the actual Tomales Point terrain, without replacing its geography."""
load("//landmark:defs.bzl", "LandmarkInfo")

def _impl(ctx):
    mesh = ctx.actions.declare_file(ctx.label.name + ".0.lmk")
    entry = ctx.actions.declare_file(ctx.label.name + ".landmark.json")
    ownership = ctx.actions.declare_file(ctx.label.name + ".ownership.json")
    args = ctx.actions.args()
    args.add("--block", ctx.file.terrain.path)
    args.add("--sources", ctx.file.sources)
    args.add("--out", mesh)
    args.add("--path", mesh.short_path)
    args.add("--entry", entry)
    ctx.actions.run(executable = ctx.executable._modeller, arguments = [args], inputs = [ctx.file.terrain, ctx.file.sources], outputs = [mesh, entry], mnemonic = "TomalesPoint")
    ctx.actions.write(ownership, '{"osm_ways": [], "osm_relations": []}')
    return [DefaultInfo(files = depset([mesh])), OutputGroupInfo(entry = depset([entry]), ownership = depset([ownership])), LandmarkInfo(entry = entry, meshes = [mesh], ownership = ownership)]

tomales_point = rule(
    implementation = _impl,
    attrs = {
        "terrain": attr.label(allow_single_file = True, default = "//assets/terrain:tomales_point_ground"),
        "sources": attr.label(allow_single_file = True, default = "//assets/landmarks:tomales_point.json"),
        "_modeller": attr.label(default = "//landmark/tomales:modeller", executable = True, cfg = "exec"),
    },
)
