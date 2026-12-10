"""Exterior surveys and delivered models for San Francisco Civic Center."""

load("//landmark:defs.bzl", "osm_extract", "paved", "roof_surfaces")
load("@rules_rust//rust:defs.bzl", "rust_test")

_SF_CIVIC = {
    "sf_city_hall": "city-hall 494810795 7261820 7262073 --pavement $(location sf_city_hall.pavement.json) --lights $(location sf_city_hall.lights.json)",
    "sf_opera": "civic-hall 32865161",
    "sf_veterans": "civic-hall 32865757",
    "sf_davies": "civic-hall 32865746 --glass",
    "sf_asian_art": "civic-hall 24588037",
    "sf_main_library": "civic-hall 24446086",
    "sf_civic_auditorium": "civic-hall 25759141",
    "sf_earl_warren": "civic-hall 260137839",
}

def sf_civic_center():
    osm_extract(name = "sf_civic_map")
    for name, command in _SF_CIVIC.items():
        survey = name + ".survey.json"
        city_hall = name == "sf_city_hall"
        native.genrule(
            name = name + "_survey",
            srcs = [":sf_civic_map", "@geoids//:geoid18", "@geoids//:nadcon5_2007_2011", "@noaa_lidar//:golden_2010_sf_civic"],
            outs = [survey] + (["sf_city_hall.pavement.json", "sf_city_hall.lights.json"] if city_hall else []),
            tools = ["//surveyor:surveyor_sites"],
            cmd = "$(location //surveyor:surveyor_sites) --map $(location :sf_civic_map) " +
                  "--geoid18 $(location @geoids//:geoid18) --nadcon $(location @geoids//:nadcon5_2007_2011) " +
                  "--attribution '2010 Golden Gate lidar, USGS and NOAA Digital Coast' " +
                  "--lidar $(locations @noaa_lidar//:golden_2010_sf_civic) --out $(location " + survey + ") " + command,
            tags = ["cpu:8"],
        )
        roof_surfaces(
            name = name,
            survey = survey,
            light_set = "sf_city_hall.lights.json" if city_hall else None,
            tags = ["cpu:8"],
        )
    paved(
        name = "sf_city_hall_paved",
        landmark = ":sf_city_hall",
        levels = 4,
        pavement = "sf_city_hall.pavement.json",
    )
    rust_test(
        name = "sf_civic_test",
        size = "small",
        srcs = ["sf_civic_test.rs"],
        data = [":landmarks", ":ownership", ":sf_civic_map", "sf_city_hall.pavement.json", "sf_city_hall.lights.json"] + [name + ".survey.json" for name in _SF_CIVIC],
        edition = "2024",
        deps = ["//geodesy", "//landmark/format", "@crates//:glam", "@crates//:serde_json"],
        aliases = {"//landmark/format": "landmark"},
    )
