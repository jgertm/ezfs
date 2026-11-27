"""Reading airframe files: paths, units and the station frame. Pure functions."""

import math

BASES = ("published", "derived", "measured", "estimated", "reported", "model")
# Bases that need no source: what no document gives.
UNSOURCED = ("estimated", "model")
# Station axis name -> index in the model frame (x right, y up, z aft).
AXES = {"bl": 0, "wl": 1, "fs": 2}


def at(data, path):
    """The value at a dotted path; numeric components index lists, others keys.

    A list of tables with `name` keys can be addressed by name
    ("contacts.left main.pos").
    """
    value = data
    for step in path.split("."):
        if isinstance(value, list):
            if step.isdigit():
                value = value[int(step)]
            else:
                value = next(item for item in value if item.get("name") == step)
        else:
            value = value[step]
    return value


def number(data, value):
    """`value` if it is a number, else the number at that path in `data`."""
    return at(data, value) if isinstance(value, str) else value


def si_scale(airframe, check):
    """Factor from an airframe value to SI, from a check's `unit` or `scale`."""
    if "scale" in check:
        return check["scale"]
    unit = check.get("unit", "none")
    if unit == "none":
        return 1.0
    return {"length": airframe["units"]["length_m"], "weight": airframe["units"]["weight_kg"],
            "angle": math.pi / 180.0}[unit]


def provenance_problems(airframe):
    """Tables whose `basis` or `source` is not well formed."""
    sources = set(airframe.get("sources", {}))
    problems = []

    def walk(table, path):
        if "basis" in table and table["basis"] not in BASES:
            problems.append("{}: basis {!r} is not one of {}".format(path, table["basis"], BASES))
        if "basis" in table and table["basis"] not in UNSOURCED and "source" not in table:
            problems.append("{}: {} but no source".format(path, table["basis"]))
        if isinstance(table.get("source"), str):
            for ref in table["source"].split(","):
                key = ref.strip().split(":")[0]
                if key not in sources:
                    problems.append("{}: source {!r} is not under [sources]".format(path, key))
        for key, value in table.items():
            if isinstance(value, dict) and key != "sources":
                walk(value, path + "." + key if path else key)

    walk(airframe, "")
    return problems
