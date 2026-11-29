"""The airports drawn in the Bay Area: one list, by the name of each
airport's targets (its four-letter location indicator in small letters).

An airport with a survey (`lidar` and `survey`) is measured and drawn as
measured (`airport_landmark`); one without is drawn from its record
alone (`record_only_airport`): its paved runways as published, their
paint by the FAA's rules. Giving an airport a survey here takes it off
the record-only airports in the same change.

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
    },
    "kpao": {
        "ident": "PAO",
        "lidar": "@noaa_lidar//:sf_bay_2025_palo_alto",
        "survey": "sf_bay_2025",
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
    },
    "kapc": {"ident": "APC"},
    "kccr": {"ident": "CCR"},
    "kcvh": {"ident": "CVH"},
    "kdvo": {"ident": "DVO"},
    "kdwa": {"ident": "DWA"},
    "kedu": {"ident": "EDU"},
    "khaf": {"ident": "HAF"},
    "khes": {"ident": "HES"},
    "khwd": {"ident": "HWD"},
    "klvk": {"ident": "LVK"},
    "kmhr": {"ident": "MHR"},
    "kmod": {"ident": "MOD"},
    "kmry": {"ident": "MRY"},
    "knuq": {"ident": "NUQ"},
    "koak": {"ident": "OAK"},
    "koar": {"ident": "OAR"},
    "krhv": {"ident": "RHV"},
    "kriu": {"ident": "RIU"},
    "ksac": {"ident": "SAC"},
    "ksck": {"ident": "SCK"},
    "ksjc": {"ident": "SJC"},
    "ksns": {"ident": "SNS"},
    "ksts": {"ident": "STS"},
    "ksuu": {"ident": "SUU"},
    "ktcy": {"ident": "TCY"},
    "kvcb": {"ident": "VCB"},
    "kwvi": {"ident": "WVI"},
}

def surveyed(airport):
    """Whether an entry of `AIRPORTS` is measured from a survey."""
    return "lidar" in airport

RECORD_ONLY = [name for name, airport in AIRPORTS.items() if not surveyed(airport)]
