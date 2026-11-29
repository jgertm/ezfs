"""Map windows around the Caltrain GTFS parent stations, San Francisco to Gilroy."""

load("//landmark:defs.bzl", "roof_surfaces")

STATION_BOXES = {
    "ct_22nd_street_map": "37.752972,-122.397492,37.760972,-122.387492",
    "ct_bayshore_map": "37.703660,-122.406665,37.711660,-122.396665",
    "ct_belmont_map": "37.517330,-122.281300,37.525330,-122.271300",
    "ct_blossom_hill_map": "37.248606,-121.802907,37.256606,-121.792907",
    "ct_broadway_map": "37.583260,-122.367000,37.591260,-122.357000",
    "ct_burlingame_map": "37.575850,-122.349180,37.583850,-122.339180",
    "ct_california_ave_map": "37.424834,-122.146130,37.432834,-122.136130",
    "ct_capitol_map": "37.280016,-121.846899,37.288016,-121.836899",
    "ct_college_park_map": "37.338890,-121.920650,37.346890,-121.910650",
    "ct_gilroy_map": "37.000466,-121.571727,37.008466,-121.561727",
    "ct_hayward_park_map": "37.549161,-122.314494,37.557161,-122.304494",
    "ct_hillsdale_map": "37.538393,-122.306612,37.546393,-122.296612",
    "ct_lawrence_map": "37.366700,-122.001900,37.374700,-121.991900",
    "ct_menlo_park_map": "37.450800,-122.187450,37.458800,-122.177450",
    "ct_morgan_hill_map": "37.125644,-121.655558,37.133644,-121.645558",
    "ct_mountain_view_map": "37.391067,-122.082220,37.399067,-122.072220",
    "ct_palo_alto_map": "37.439220,-122.169290,37.447220,-122.159290",
    "ct_millbrae_map": "37.595900,-122.391750,37.603900,-122.381750",
    "ct_redwood_city_map": "37.481865,-122.236500,37.489865,-122.226500",
    "ct_san_antonio_map": "37.403239,-122.112116,37.411239,-122.102116",
    "ct_san_bruno_map": "37.626460,-122.416709,37.634460,-122.406709",
    "ct_san_carlos_map": "37.504033,-122.265200,37.512033,-122.255200",
    "ct_san_martin_map": "37.081984,-121.615480,37.089984,-121.605480",
    "ct_san_mateo_map": "37.564240,-122.328900,37.572240,-122.318900",
    "ct_santa_clara_map": "37.349384,-121.941465,37.357384,-121.931465",
    "ct_sj_diridon_map": "37.325694,-121.908208,37.333694,-121.898208",
    "ct_south_sf_map": "37.651941,-122.409979,37.659941,-122.399979",
    "ct_stanford_map": "37.434950,-122.162150,37.442950,-122.152150",
    "ct_sunnyvale_map": "37.374934,-122.036500,37.382934,-122.026500",
    "ct_tamien_map": "37.308690,-121.889700,37.316690,-121.879700",
}

# Stop-area relation, optional depot footprint and lidar tile group.
STATIONS = {
    "ct_22nd_street": (9105618, None, "sf_bay_2025_ct_22nd_street"),
    "ct_bayshore": (9105619, None, "sf_bay_2025_ct_bayshore"),
    "ct_belmont": (9107670, None, "sf_bay_2025_ct_belmont"),
    "ct_blossom_hill": (9114448, None, "sclara_2020_ct_blossom_hill"),
    "ct_broadway": (9107675, None, "sf_bay_2025_ct_broadway"),
    "ct_burlingame": (9107674, 47517398, "golden_2010_ct_burlingame"),
    "ct_california_ave": (9107664, None, "sclara_2020_ct_california_ave"),
    "ct_capitol": (9114449, None, "sclara_2020_ct_capitol"),
    "ct_college_park": (5473724, None, "sclara_2020_ct_college_park"),
    "ct_gilroy": (9114446, 28884548, "sclara_2020_ct_gilroy"),
    "ct_hayward_park": (9107672, None, "sf_bay_2025_ct_hayward_park"),
    "ct_hillsdale": (9107671, None, "sf_bay_2025_ct_hillsdale"),
    "ct_lawrence": (9107661, None, "sclara_2020_ct_lawrence"),
    "ct_menlo_park": (9107667, 111830328, "sclara_2020_ct_menlo_park"),
    "ct_morgan_hill": (9114447, None, "sclara_2020_ct_morgan_hill"),
    "ct_mountain_view": (9107663, None, "sclara_2020_ct_mountain_view"),
    "ct_palo_alto": (8377622, 232276833, "sclara_2020_ct_palo_alto"),
    "ct_millbrae": (7870898, 77411120, "sf_bay_2025_ct_millbrae"),
    "ct_redwood_city": (8083100, None, "sf_bay_2025_ct_redwood_city"),
    "ct_san_antonio": (9107665, None, "sclara_2020_ct_san_antonio"),
    "ct_san_bruno": (9105616, None, "sf_bay_2025_ct_san_bruno"),
    "ct_san_carlos": (9107669, 868492104, "sf_bay_2025_ct_san_carlos"),
    "ct_san_martin": (7310390, None, "sclara_2020_ct_san_martin"),
    "ct_san_mateo": (9107673, None, "sf_bay_2025_ct_san_mateo"),
    "ct_santa_clara": (5473865, 95542838, "sclara_2020_ct_santa_clara"),
    "ct_sj_diridon": (5359732, 42478846, "sclara_2020_ct_sj_diridon"),
    "ct_south_sf": (9105617, None, "sf_bay_2025_ct_south_sf"),
    "ct_stanford": (5473916, None, "sclara_2020_ct_stanford"),
    "ct_sunnyvale": (9107662, None, "sclara_2020_ct_sunnyvale"),
    "ct_tamien": (9114450, None, "sclara_2020_ct_tamien"),
}

# Caltrain's Historic Stations register and photographs:
# https://www.caltrain.com/about/historic-stations
_DEPOT_FINISH = {
    "ct_burlingame": "stucco-tile",
    "ct_gilroy": "stucco-tile",
    "ct_menlo_park": "painted-siding",
    "ct_palo_alto": "masonry",
    "ct_san_carlos": "sandstone",
    "ct_santa_clara": "painted-siding",
    "ct_sj_diridon": "brick-tile",
}

def caltrain_stations():
    tool = "//surveyor:surveyor_sites"
    geoid = "@geoids//:geoid18"
    nadcon = "@geoids//:nadcon5_2007_2011"
    for name, (area, depot, group) in STATIONS.items():
        cloud = "@noaa_lidar//:" + group
        extract = ":maps/" + name + "_map.osm.json"
        survey = name + ".survey.json"
        lights = name + ".lights.json"
        source = "2020 Santa Clara County lidar, USGS and NOAA Digital Coast" if group.startswith("sclara") else "2025 Bay-Delta Estuary lidar, SFEI and NOAA Digital Coast"
        if group.startswith("golden"):
            source = "2010 Golden Gate lidar, USGS and NOAA Digital Coast"
        native.genrule(
            name = name + "_survey",
            srcs = [cloud, extract, geoid, nadcon],
            tools = [tool],
            outs = [survey, lights],
            cmd = " ".join([
                "$(location %s)" % tool,
                "--map $(location %s)" % extract,
                "--lidar $(locations %s)" % cloud,
                "--geoid18 $(location %s) --nadcon $(location %s)" % (geoid, nadcon),
                "--attribution '%s' --out $(location %s)" % (source, survey),
                "station %d --lights $(location %s)" % (area, lights),
                "--depot %d" % depot if depot else "",
                "--finish %s" % _DEPOT_FINISH[name] if name in _DEPOT_FINISH else "",
                "--roof-class 4" if group.startswith("golden") else "",
                "--island-edges" if name in ["ct_south_sf", "ct_hillsdale"] else "",
            ]),
            tags = ["cpu:8"],
        )
        # Diridon's ridges and stepped eaves are resolved in its close view.
        roof_surfaces(
            name = name,
            survey = ":" + survey,
            light_set = ":" + lights,
            tags = ["cpu:8"],
            **({"tolerances": ["0.25", "3.2", "12.8", "32"]} if name == "ct_sj_diridon" else {})
        )
