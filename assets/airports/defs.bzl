"""Measure an airport and expose its buildings, lights, paving and runway records."""

load("//landmark:defs.bzl", "aerodrome", "airport", "faa_airport", "osm_extract")

def airport_landmark(name, ident, lidar, survey, taxiway_width_ft = "", beacon_obstacle = "", paved_as_mesh = False):
    """An airport as a landmark.

    With `paved_as_mesh`, its pavement and paint are meshes laid on the
    `bay_area` terrain, drawn with its landmark (landmark/src/paving.rs);
    without, the tiles of roads carry them."""
    osm_extract(name = name + "_map")
    faa_airport(name = name + "_record", src = "@faa_nasr//:apt", ident = ident)
    airport(
        name = name + "_airport",
        geoid18 = "@geoids//:geoid18",
        lidar = [lidar],
        osm = ":" + name + "_map",
        record = ":" + name + "_record",
        survey = survey,
        taxiway_width_ft = taxiway_width_ft,
        beacon_obstacle = beacon_obstacle,
        obstacles = "@faa_dof//:california" if beacon_obstacle else None,
        visibility = ["//visibility:public"],
    )
    aerodrome(
        name = name,
        airport = ":" + name + "_airport",
        terrain = "//assets/terrain:bay_area" if paved_as_mesh else None,
        leaf_level = 13 if paved_as_mesh else 0,
        visibility = ["//visibility:public"],
    )
    for group in ["plan", "pavement", "entry", "runways"]:
        native.filegroup(
            name = name + "_" + group,
            srcs = [":" + name],
            output_group = group,
            visibility = ["//visibility:public"] if group in ["pavement", "runways"] else ["//visibility:private"],
        )
