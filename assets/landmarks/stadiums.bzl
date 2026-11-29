"""Build a venue from the mapped outlines, terrain and the named lidar tiles."""

load("//landmark:defs.bzl", "stadium")

def surveyed_stadium(name, title, map, lidar, credit, tool, settings):
    geoid = "@geoids//:geoid18"
    nadcon = "@geoids//:nadcon5_2007_2011"
    terrain = "//assets/terrain:bay_area"
    surveyor = "//surveyor:surveyor_" + tool
    open_air = tool != "arenas"
    native.genrule(
        name = name + "_survey",
        srcs = [map, lidar, geoid, nadcon] + ([terrain] if open_air else []),
        outs = [name + ".survey.json"],
        tools = [surveyor],
        cmd = " ".join([
            "$(location %s)" % surveyor,
            "--map $(location %s)" % map,
            "--name '%s'" % title,
            "--attribution '%s'" % credit,
            settings,
            "--terrain $(locations %s) --leaf-level 13" % terrain if open_air else "",
            "--geoid18 $(location %s) --nadcon $(location %s)" % (geoid, nadcon),
            "--out $@ $(locations %s)" % lidar,
        ]),
        tags = ["cpu:8"],
    )
    stadium(name = name, survey = ":" + name + "_survey", tolerances = ["0.3", "2", "10", "40"], tags = ["cpu:8"])
