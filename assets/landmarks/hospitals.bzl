"""Build the campuses selected from the pinned regional map."""

load("//landmark:defs.bzl", "roof_surfaces")

# The source manifest covers seventeen campuses. The survey checks this count
# so a map update cannot silently lose a campus.
HOSPITALS = ["hospital_" + str(i) for i in range(17)]

def hospitals():
    native.genrule(
        name = "hospital_selection",
        srcs = ["//assets/buildings:bay_area_microsoft", ":hospital_extensions.json", ":heliports.json", "@faa_nasr//:apt", "@openstreetmap//:norcal", "//assets/buildings:bay_area_footprints"],
        outs = ["hospital_footprints.json", "hospital_candidates.json"],
        tools = ["//surveyor:hospital_footprints"],
        cmd = "$(location //surveyor:hospital_footprints) --osm $(location @openstreetmap//:norcal) --minimum-area 40000 --extensions $(location :hospital_extensions.json) --heliports $(location :heliports.json) --apt $(locations @faa_nasr//:apt) --out $(location :hospital_footprints.json) --candidates $(location :hospital_candidates.json) --microsoft $(locations //assets/buildings:bay_area_microsoft) -- $(locations //assets/buildings:bay_area_footprints)",
        visibility = ["//gallery:__pkg__"],
        tags = ["cpu:8"],
    )
    native.alias(name = "hospital_footprints", actual = ":hospital_footprints.json", visibility = ["//gallery:__pkg__"])
    for i, name in enumerate(HOSPITALS):
        inputs = ["@usgs_ept//:sacramento_hospitals" if i == 8 else "@usgs_ept//:hospital_%d" % i]
        if i == 10:
            inputs.append("@noaa_lidar//:golden_2010_0915")
        native.genrule(
            name = name + "_survey",
            srcs = [":hospital_footprints", "//assets/terrain:bay_area", "@geoids//:geoid18", "@geoids//:nadcon5_2007_2011"] + inputs,
            outs = [name + ".survey.json"],
            tools = ["//surveyor:hospital_roofs"],
            cmd = " ".join([
                "$(location //surveyor:hospital_roofs)",
                "--sites $(location :hospital_footprints) --slot %d --count %d" % (i, len(HOSPITALS)),
                "--out $@ --nadcon $(location @geoids//:nadcon5_2007_2011) --geoid18 $(location @geoids//:geoid18)",
                "--terrain $(locations //assets/terrain:bay_area)",
                "--lidar",
            ] + ["$(locations %s)" % s for s in inputs]),
            tags = ["cpu:8"],
        )
        roof_surfaces(
            name = name,
            survey = ":" + name + "_survey",
            tolerances = ["0.5", "2", "8", "32"],
        )
