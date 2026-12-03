"""US 101 billboards. Site sources and placement estimates are in billboards.md."""
load("//landmark:defs.bzl", "LandmarkInfo")

def _billboard_impl(ctx):
    name = ctx.label.name
    entry = ctx.actions.declare_file(name + ".landmark.json")
    meshes = [ctx.actions.declare_file(name + ".%d.lmk" % i) for i in range(1 if ctx.attr.double_sided else 2)]
    ownership = ctx.actions.declare_file(name + ".ownership.json")
    ctx.actions.write(ownership, '{"osm_ways": [], "osm_relations": []}\n')
    args = ctx.actions.args()
    args.add("--name", ctx.attr.title)
    args.add("--latitude", ctx.attr.latitude)
    args.add("--longitude", ctx.attr.longitude)
    args.add("--bearing", ctx.attr.bearing)
    args.add("--width", ctx.attr.width)
    args.add("--height", ctx.attr.height)
    args.add("--bottom", ctx.attr.bottom)
    if ctx.attr.double_sided:
        args.add("--double-sided")
    if ctx.attr.two_posts:
        args.add("--two-posts")
    args.add_all(ctx.files.terrain, before_each = "--terrain", expand_directories = False)
    args.add("--entry", entry)
    args.add_all(meshes, before_each = "--out")
    args.add_all([mesh.short_path for mesh in meshes], before_each = "--path")
    ctx.actions.run(
        executable = ctx.executable._tool,
        inputs = ctx.files.terrain,
        outputs = [entry] + meshes,
        arguments = [args],
        mnemonic = "Billboard",
    )
    return [
        DefaultInfo(files = depset(meshes)),
        LandmarkInfo(entry = entry, meshes = meshes, ownership = ownership),
    ]

_billboard = rule(
    implementation = _billboard_impl,
    attrs = {
        "title": attr.string(mandatory = True),
        "latitude": attr.string(mandatory = True),
        "longitude": attr.string(mandatory = True),
        "bearing": attr.string(mandatory = True),
        "width": attr.string(mandatory = True),
        "height": attr.string(mandatory = True),
        "bottom": attr.string(mandatory = True),
        "double_sided": attr.bool(),
        "two_posts": attr.bool(),
        "terrain": attr.label(default = "//assets/terrain:bay_area"),
        "_tool": attr.label(default = "//landmark/billboard", executable = True, cfg = "exec"),
    },
)

# Name, label, latitude, longitude, front bearing, width, face height,
# height to bottom (metres), faces on both sides, and twin supports.
_SITES = [
    ("alemany", "San Francisco • Alemany billboard", "37.7393448", "-122.4087273", "15", "20.42", "7.62", "5.5", False, True),
    ("paul", "San Francisco • Paul Avenue billboard", "37.7209020", "-122.4006361", "350", "14.63", "4.27", "10", True, False),
    ("terminal", "South San Francisco • Terminal Court billboard", "37.6440131", "-122.4068067", "355", "14.63", "4.27", "17.1", True, False),
    ("belmont", "Belmont • Shoreway Road billboard", "37.5220562", "-122.2646520", "139", "14.63", "4.27", "9.5", True, False),
    ("holly", "San Carlos • Holly Street billboard", "37.5083650", "-122.2504970", "310", "14.63", "4.27", "12", True, False),
    ("duane", "Santa Clara • Duane Avenue billboard", "37.3793060", "-121.9559508", "286", "9.14", "4.88", "11", True, False),
    ("marburg", "San José • North Marburg Way billboard", "37.3579040", "-121.8698422", "150", "19.81", "4.88", "12", True, False),
    ("snow", "San José • Snow Drive billboard", "37.2766400", "-121.8058200", "340", "9.45", "4.88", "8", False, True),
]

BILLBOARDS = [":billboard_" + site[0] for site in _SITES]

def highway_billboards():
    for key, title, lat, lon, bearing, width, height, bottom, double_sided, two_posts in _SITES:
        _billboard(
            name = "billboard_" + key,
            title = title,
            latitude = lat,
            longitude = lon,
            bearing = bearing,
            width = width,
            height = height,
            bottom = bottom,
            double_sided = double_sided,
            two_posts = two_posts,
        )
