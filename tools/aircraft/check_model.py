"""Check a built aircraft model against its airframe data.

    check_model --model c172sp.glb --airframe airframe.toml

Reads the glTF file the way a renderer would and compares it with the
published figures in the airframe file: overall dimensions, every moving
part with its hinge, travel and sense, and the conventions of the format.
Exits non-zero and lists what failed.
"""

import argparse
import math
import sys
import tomllib

import glb
from flightsim_blender import description as desc
from flightsim_blender import geometry as g

INCH = 0.0254
X, Y, Z = 0, 1, 2  # model axes: right, up, aft


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="check_model", description=__doc__.split("\n")[0])
    parser.add_argument("--model", required=True)
    parser.add_argument("--airframe", required=True)
    parser.add_argument("--max-triangles", type=int, default=40000)
    parser.add_argument("--tolerance", type=float, default=0.5, help="inches, for published dimensions")
    return parser.parse_args(argv)


def points_of(nodes, names):
    return [p for name in names for p in nodes[name]["vertices"]]


def size(nodes, names, axis):
    low, high = glb.extent(points_of(nodes, names), axis)
    return (high - low) / INCH


def dimension_checks(nodes, airframe):
    """(what, measured, expected) for each published overall dimension, in inches."""
    overall, everything = airframe["overall"], list(nodes)
    wheels = {name: nodes[name]["origin"] for name in ("nose_wheel", "main_wheel_left", "main_wheel_right")}
    tail = glb.subtree(nodes, "stabilizer")
    return [
        ("span with strobe lights", size(nodes, everything, X), overall["span_with_strobes"]),
        ("length", size(nodes, everything, Z), overall["length"]),
        ("tail span", size(nodes, tail, X), overall["tail_span"]),
        ("propeller diameter", size(nodes, ["propeller"], Y), airframe["propeller"]["diameter"]),
        ("wheel base", (wheels["main_wheel_right"][Z] - wheels["nose_wheel"][Z]) / INCH, overall["wheel_base"]),
        ("track", (wheels["main_wheel_right"][X] - wheels["main_wheel_left"][X]) / INCH, overall["track"]),
        ("firewall at the origin", nodes["fuselage"]["origin"][Z] / INCH, 0.0),
        ("spinner tip station", glb.extent(points_of(nodes, ["propeller"]), Z)[0] / INCH,
         airframe["fuselage"]["nose"]["spinner_tip_fs"]),
    ]


def ground_checks(nodes, airframe, root):
    """Problems with how the model stands on the ground."""
    ground = root["ground_y"]
    problems = []
    if abs(ground / INCH - airframe["gear"]["ground_wl"]) > 0.01:
        problems.append("ground_y {} does not match the airframe's ground waterline".format(ground))
    for name in ("nose_wheel", "main_wheel_left", "main_wheel_right"):
        lowest = glb.extent(nodes[name]["vertices"], Y)[0]
        if abs(lowest - ground) > 0.3 * INCH:
            problems.append("{} bottom is {:.2f} in from the ground".format(name, (lowest - ground) / INCH))
    lowest = glb.extent(points_of(nodes, list(nodes)), Y)[0]
    if lowest < ground - 0.3 * INCH:
        problems.append("something reaches {:.2f} in below the ground".format((ground - lowest) / INCH))
    height = (glb.extent(points_of(nodes, list(nodes)), Y)[1] - ground) / INCH
    limit = airframe["overall"]["height_max"]
    # The published height is a maximum, with the nose gear depressed; standing
    # normally the tail is lower, but not by more than the nose gear can account for.
    if not limit - 15.0 <= height <= limit:
        problems.append("height standing normally is {:.1f} in; published maximum {:.1f}".format(height, limit))
    return problems


def moved(point, node, amount):
    """`point` after the node's articulation is displaced by `amount` (rad or m)."""
    extras = node["extras"]["articulation"]
    axis = tuple(extras["axis"])
    if extras["kind"] == "slide":
        return g.add(point, g.scale(axis, amount))
    return g.rotate_about(point, node["origin"], axis, amount)


# For each stated meaning of "positive": which vertex of the part to watch
# (as a key to maximise) and the direction it must move.
SENSES = {
    "trailing edge down": (lambda p: p[Z], (0, -1, 0)),
    "trailing edge left": (lambda p: p[Z], (-1, 0, 0)),
    "nose wheel turned right": (lambda p: -p[Z], (1, 0, 0)),
    "wheel deflected up": (lambda p: abs(p[X]), (0, 1, 0)),
    "rolling forward": (lambda p: p[Y], (0, 0, -1)),
    "clockwise seen from the cockpit": (lambda p: p[Y], (1, 0, 0)),
    "compressed": (lambda p: -p[Y], (0, 1, 0)),
}


def part_checks(nodes, airframe):
    """Problems with the moving parts: presence, limits, hinge placement and sense."""
    problems = []
    for name, spec in airframe["parts"].items():
        if name not in nodes:
            problems.append("{}: no node of that name".format(name))
            continue
        node = nodes[name]
        extras = node["extras"].get("articulation")
        if extras is None:
            problems.append("{}: no articulation record".format(name))
            continue
        fail = lambda text: problems.append("{}: {}".format(name, text))
        for key in ("kind", "control", "sense", "positive", "source", "basis"):
            if extras.get(key) != spec[key]:
                fail("{} is {!r}, airframe says {!r}".format(key, extras.get(key), spec[key]))
        if spec["control"] not in airframe["controls"]:
            fail("control {!r} is not described under [controls]".format(spec["control"]))
        if abs(g.norm(extras["axis"]) - 1.0) > 1e-6:
            fail("axis is not a unit vector")
        if spec["kind"] != "spin":
            factor = math.pi / 180 if spec["kind"] == "hinge" else INCH
            expected = [t * factor for t in spec["travel"]]
            if any(abs(a - b) > 1e-6 for a, b in zip((extras["min"], extras["max"]), expected)):
                fail("limits {} {} differ from the airframe's {}".format(extras["min"], extras["max"], spec["travel"]))
            if not extras["min"] <= 0.0 <= extras["max"] or extras["min"] == extras["max"]:
                fail("limits must bracket the rest position")

        points = points_of(nodes, glb.subtree(nodes, name))
        if not points:
            fail("nothing to move: no geometry at or below the node")
            continue
        if spec["kind"] != "slide":
            # The hinge line must run through or close by the part it turns.
            axis, origin = tuple(extras["axis"]), node["origin"]
            reach = max(g.norm(g.sub(p, origin)) for p in points)
            nearest = min(g.norm(g.cross(g.sub(p, origin), axis)) for p in points)
            if nearest > max(0.25 * reach, 2 * INCH):
                fail("hinge line passes {:.1f} in from the part".format(nearest / INCH))
        key, direction = SENSES[spec["positive"]]
        watched = max(points, key=key)
        step = 0.02 if spec["kind"] != "slide" else 0.01
        motion = g.sub(moved(watched, node, step), watched)
        if g.dot(motion, direction) <= 0.3 * g.norm(motion):
            fail("a positive displacement does not move it {!r}".format(spec["positive"]))
    return problems


def convention_checks(nodes, airframe, max_triangles):
    problems = []
    roots = [name for name, node in nodes.items() if node["parent"] is None]
    if len(roots) != 1 or "aircraft" not in nodes[roots[0]]["extras"]:
        return ["expected one root node carrying an 'aircraft' record"], None
    root = nodes[roots[0]]["extras"]["aircraft"]
    for key in ("name", "units", "axes", "origin", "reference_cg", "reference_weight_kg", "ground_y", "sources"):
        if key not in root:
            problems.append("root record lacks {!r}".format(key))
    cg = airframe["cg"]["reference"]
    expected = [0.0, cg["wl"] * INCH, cg["fs"] * INCH]
    if any(abs(a - b) > 1e-6 for a, b in zip(root.get("reference_cg", []), expected)):
        problems.append("reference_cg {} is not the airframe's {}".format(root.get("reference_cg"), expected))
    triangles = sum(node["triangles"] for node in nodes.values())
    if not 5000 <= triangles <= max_triangles:
        problems.append("{} triangles, expected 5000 to {}".format(triangles, max_triangles))
    used = set().union(*(node["materials"] for node in nodes.values()))
    unknown = used - set(airframe["livery"]["materials"])
    if unknown:
        problems.append("materials not in the airframe livery: {}".format(sorted(unknown)))
    points = points_of(nodes, list(nodes))
    left, right = glb.extent(points, X)
    if abs(left + right) > 0.5 * INCH:
        problems.append("not symmetric about the centreline: {:.2f} to {:.2f} in".format(left / INCH, right / INCH))
    return problems, root


def main(argv):
    args = parse_args(argv)
    with open(args.airframe, "rb") as f:
        airframe = tomllib.load(f)
    nodes = glb.nodes(glb.load(args.model))

    problems, root = convention_checks(nodes, airframe, args.max_triangles)
    if root is not None:
        for what, measured, expected in dimension_checks(nodes, airframe):
            ok = abs(measured - expected) <= args.tolerance
            print("{:28s} {:9.2f} in   published {:9.2f}   {}".format(what, measured, expected, "ok" if ok else "FAIL"))
            if not ok:
                problems.append("{}: {:.2f} in, expected {:.2f}".format(what, measured, expected))
        problems += ground_checks(nodes, airframe, root)
        problems += part_checks(nodes, airframe)
    print("{} nodes, {} triangles, {} moving parts".format(
        len(nodes), sum(n["triangles"] for n in nodes.values()), len(airframe["parts"])))
    for problem in problems:
        print("FAIL:", problem)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
