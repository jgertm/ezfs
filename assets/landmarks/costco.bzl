"""Operating nine-county warehouses verified against Costco, 2026-12-02."""
load("//landmark:defs.bzl", "roof_surfaces")

COSTCO_IDS = ["21", "41", "118", "129", "141", "143", "144", "146", "147", "148", "422", "423", "453", "470", "475", "482", "654", "659", "663", "694", "760", "778", "823", "848", "1002", "1004", "1042", "1061", "1267", "1341", "1660", "1662", "1679", "1684"]

def costco_warehouses():
    for id in COSTCO_IDS:
        name = "costco_" + id
        tool = "//surveyor:surveyor_warehouses"
        terrain = "//assets/terrain:bay_area"
        native.genrule(
            name = name + "_survey",
            srcs = ["costco/inventory.json", terrain],
            outs = [name + ".survey.json"],
            tools = [tool],
            cmd = "$(location %s) --inventory $(location costco/inventory.json) --id %s --out $@ --terrain $(locations %s)" % (tool, id, terrain),
        )
        roof_surfaces(
            name = name,
            survey = ":" + name + "_survey",
            tolerances = ["0.3", "2", "10"],
            tags = ["cpu:8"],
        )
