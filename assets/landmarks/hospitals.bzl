"""Build the campuses selected from the pinned regional map."""

load("//landmark:defs.bzl", "roof_surfaces")

# The pinned map has ten qualifying polygons. The survey checks this count
# so a map update cannot silently lose a campus.
HOSPITALS = ["hospital_" + str(i) for i in range(10)]

def hospitals():
    native.genrule(
        name = "hospital_selection",
        srcs = ["@openstreetmap//:norcal", "//assets/buildings:bay_area_footprints"],
        outs = ["hospital_footprints.json", "hospital_candidates.json"],
        tools = ["//surveyor:hospital_footprints"],
        cmd = "$(location //surveyor:hospital_footprints) --osm $(location @openstreetmap//:norcal) --minimum-area 40000 --out $(location :hospital_footprints.json) --candidates $(location :hospital_candidates.json) $(locations //assets/buildings:bay_area_footprints)",
        visibility = ["//gallery:__pkg__"],
        tags = ["cpu:8"],
    )
    native.alias(name = "hospital_footprints", actual = ":hospital_footprints.json", visibility = ["//gallery:__pkg__"])
    inputs = [
        "@noaa_lidar//:sclara_2020_hospitals",
        "@noaa_lidar//:sf_bay_2025_hospitals",
        "@noaa_lidar//:norcal_2019_hospitals",
        "@usgs_ept//:sacramento_hospitals",
        "@usgs_ept//:alameda_2021_oakland_berkeley",
    ]
    for i, name in enumerate(HOSPITALS):
        native.genrule(
            name = name + "_survey",
            srcs = [":hospital_footprints", "//assets/terrain:bay_area", "@geoids//:geoid18"] + inputs,
            outs = [name + ".survey.json"],
            tools = ["//surveyor:hospital_roofs"],
            cmd = " ".join([
                "$(location //surveyor:hospital_roofs)",
                "--sites $(location :hospital_footprints) --slot %d --count %d" % (i, len(HOSPITALS)),
                "--out $@ --geoid18 $(location @geoids//:geoid18)",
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
