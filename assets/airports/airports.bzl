"""The airports drawn in the Bay Area: one list, by the name of each
airport's targets (its four-letter location indicator in small letters).

An airport with a survey (`lidar` and `survey`) is measured and drawn as
measured (`airport_landmark`); one without is drawn from its record
alone (`record_only_airport`): its paved runways as published, their
paint by the FAA's rules. Giving an airport a survey here takes it off
the record-only airports in the same change.

Each says the blocks of the `bay_area` terrain, `<x>,<y>` of level 8,
its pavement may lie on (`terrain_blocks`): those within 3 km of its
reference point in the FAA's record, and only those the steps that lay
it read.

These are the airports of the index (`:airports`) in the `bay_area`
terrain with a paved runway; `//assets/airports:record_only_test`
holds the list to that.
"""

AIRPORTS = {
    "ksfo": {
        "ident": "SFO",
        # SFO Airport Development Plan, chapter 4.2: all taxiways meet a 75 ft
        # minimum; some exceed 82 ft. Use measured widths when available.
        # https://www.flysfo.com/sites/default/files/default/about/Chapter_4_Requirements_Draft_Final.pdf
        "taxiway_width_ft": "75",
        "lidar": "@noaa_lidar//:sf_bay_2025_sfo",
        "survey": "sf_bay_2025",
        "terrain_blocks": ["81,181"],
    },
    "koak": {
        "ident": "OAK",
        # Taxiway design group 5, which the DC-10 and MD-11 of the cargo
        # ramps are in: 75 ft. FAA AC 150/5300-13B, "Airport Design", table
        # 4-2. Used only where the lidar does not bound a taxiway.
        "taxiway_width_ft": "75",
        # FAA diagram 00294AD has the beacon star at the west end of the row
        # of hangars on the North Field. The roof of the hangar there has
        # this verified tower in the Digital Obstacle File.
        "beacon_obstacle": "06-026295",
        "lidar": "@noaa_lidar//:sf_bay_2025_oak",
        "survey": "sf_bay_2025",
        "terrain_blocks": ["82,181"],
    },
    "kpao": {
        "ident": "PAO",
        "lidar": "@noaa_lidar//:sf_bay_2025_palo_alto",
        "survey": "sf_bay_2025",
        "terrain_blocks": ["82,181"],
    },
    "ksql": {
        "ident": "SQL",
        # Existing taxiway width in the county airport layout plan, sheet 2:
        # https://ccag.ca.gov/wp-content/uploads/2026/01/SQL_FinalALUCP_Oct15_with-amendments.pdf
        "taxiway_width_ft": "30",
        # The beacon star northeast of the terminal on FAA diagram 09219AD
        # coincides with this verified tower in the Digital Obstacle File.
        "beacon_obstacle": "06-028454",
        "lidar": "@noaa_lidar//:sf_bay_2025_san_carlos",
        "survey": "sf_bay_2025",
        "terrain_blocks": ["82,181"],
    },
    "ksjc": {
        "ident": "SJC",
        # Existing taxiways Y and Z, Airport Layout Plan (June 2020), taxiway data:
        # https://www.flysanjose.com/sites/default/files/jwilson/ALP_FINAL_2020.pdf
        "taxiway_width_ft": "75",
        "lidar": "@noaa_lidar//:sclara_2020_sjc",
        "survey": "sclara_2020",
        "terrain_blocks": ["82,181"],
    },
    "kapc": {"ident": "APC", "terrain_blocks": ["82,182"]},
    "kccr": {"ident": "CCR", "terrain_blocks": ["82,181", "82,182"]},
    "kcvh": {"ident": "CVH", "terrain_blocks": ["83,180"]},
    "kdvo": {"ident": "DVO", "terrain_blocks": ["81,182"]},
    "kdwa": {"ident": "DWA", "terrain_blocks": ["82,182"]},
    "kedu": {"ident": "EDU", "terrain_blocks": ["82,182"]},
    "khaf": {"ident": "HAF", "terrain_blocks": ["81,181"]},
    "khes": {"ident": "HES", "terrain_blocks": ["81,182", "81,183"]},
    "khwd": {"ident": "HWD", "terrain_blocks": ["82,181"]},
    "klvk": {"ident": "LVK", "terrain_blocks": ["82,181"]},
    "kmhr": {"ident": "MHR", "terrain_blocks": ["83,182"]},
    "kmod": {"ident": "MOD", "terrain_blocks": ["83,181", "84,181"]},
    "kmry": {"ident": "MRY", "terrain_blocks": ["82,179", "82,180"]},
    "knuq": {"ident": "NUQ", "terrain_blocks": ["82,181"]},
    "koar": {"ident": "OAR", "terrain_blocks": ["82,180"]},
    "krhv": {"ident": "RHV", "terrain_blocks": ["82,181"]},
    "kriu": {"ident": "RIU", "terrain_blocks": ["83,182"]},
    "ksac": {"ident": "SAC", "terrain_blocks": ["83,182"]},
    "ksck": {"ident": "SCK", "terrain_blocks": ["83,181"]},
    "ksns": {"ident": "SNS", "terrain_blocks": ["82,180", "83,180"]},
    "ksts": {"ident": "STS", "terrain_blocks": ["81,182"]},
    "ksuu": {"ident": "SUU", "terrain_blocks": ["82,182"]},
    "ktcy": {"ident": "TCY", "terrain_blocks": ["83,181"]},
    "kvcb": {"ident": "VCB", "terrain_blocks": ["82,182"]},
    "kwvi": {"ident": "WVI", "terrain_blocks": ["82,180"]},
}

def surveyed(airport):
    """Whether an entry of `AIRPORTS` is measured from a survey."""
    return "lidar" in airport

RECORD_ONLY = [name for name, airport in AIRPORTS.items() if not surveyed(airport)]
