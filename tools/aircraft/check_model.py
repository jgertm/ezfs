"""Check a built aircraft model against its airframe data.

    check_model --model c172sp.glb --airframe airframe.toml

Reads the glTF file the way a renderer would and holds it to what the
airframe file declares: the dimensions under [checks], every moving part
under [parts] with its hinge, travel and sense, and the conventions of
the format (assets/aircraft/README.md). Nothing here is specific to one
aircraft. Exits non-zero and lists what failed.
"""

import argparse
import math
import sys
import tomllib

import airframe as af
import glb
from flightsim_blender import geometry as g

X, Y, Z = 0, 1, 2  # model axes: right, up, aft

# The vocabulary of a part's `moves`: which point to watch, as a key to
# maximise, and which way it must go, in the model frame.
POINTS = {
    "aft": lambda p: p[Z], "forward": lambda p: -p[Z], "up": lambda p: p[Y], "down": lambda p: -p[Y],
    "right": lambda p: p[X], "left": lambda p: -p[X], "outboard": lambda p: abs(p[X]),
}
DIRECTIONS = {
    "aft": (0, 0, 1), "forward": (0, 0, -1), "up": (0, 1, 0), "down": (0, -1, 0),
    "right": (1, 0, 0), "left": (-1, 0, 0),
}


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="check_model", description=__doc__.split("\n")[0])
    parser.add_argument("--model", required=True)
    parser.add_argument("--airframe", required=True)
    parser.add_argument("--max-triangles", type=int, default=40000)
    return parser.parse_args(argv)


def points_of(nodes, names):
    return [p for name in names for p in nodes[name]["vertices"]]


def selected(nodes, names):
    """Node names for a check's `nodes`: "all", or the listed nodes and everything below them."""
    if names == "all":
        return list(nodes)
    return [n for name in names for n in glb.subtree(nodes, name)]


def measure(nodes, check, airframe):
    """The quantity a dimension check asks for, in the airframe's length unit."""
    metre = airframe["units"]["length_m"]
    axis = af.AXES[check["axis"]]
    kind = check["measure"]
    if kind == "separation":
        return (nodes[check["to"]]["origin"][axis] - nodes[check["from"]]["origin"][axis]) / metre
    names = selected(nodes, check["nodes"])
    if kind == "origin":
        return nodes[names[0]]["origin"][axis] / metre
    low, high = glb.extent(points_of(nodes, names), axis)
    if kind == "extent":
        return (high - low) / metre
    if kind in ("min", "max"):
        return (low if kind == "min" else high) / metre - af.number(airframe, check.get("above", 0.0))
    raise ValueError("unknown measure {!r}".format(kind))


def dimension_problems(nodes, airframe):
    problems = []
    checks = airframe["checks"]
    for check in checks.get("dimension", []):
        try:
            value = measure(nodes, check, airframe)
        except (KeyError, ValueError, StopIteration) as error:
            problems.append("{}: cannot measure: {!r}".format(check["what"], error))
            continue
        tolerance = check.get("tolerance", checks["tolerance"])
        bounds = []
        if "equals" in check:
            target = af.number(airframe, check["equals"])
            bounds = [(target - tolerance, target + tolerance)]
            wanted = "{:9.2f}".format(target)
        else:
            low = af.number(airframe, check["at_least"]) if "at_least" in check else -math.inf
            high = af.number(airframe, check["at_most"]) if "at_most" in check else math.inf
            bounds, wanted = [(low, high)], "{:g} to {:g}".format(low, high)
        ok = all(low <= value <= high for low, high in bounds)
        print("{:28s} {:9.2f}   expected {}   {}".format(check["what"], value, wanted, "ok" if ok else "FAIL"))
        if not ok:
            problems.append("{}: {:.2f}, expected {}".format(check["what"], value, wanted.strip()))
    return problems


def cover_problems(nodes, airframe):
    """Problems with parts that should hide other parts on one side."""
    problems = []
    checks = airframe["checks"]
    metre = airframe["units"]["length_m"]
    for check in checks.get("covers", []):
        axis, side = af.AXES[check["axis"]], check["side"]
        pick = (lambda span: span[1]) if side == "max" else (lambda span: -span[0])
        try:
            outer = pick(glb.extent(points_of(nodes, selected(nodes, check["outer"])), axis)) / metre
            inner = pick(glb.extent(points_of(nodes, selected(nodes, check["inner"])), axis)) / metre
        except (KeyError, ValueError) as error:
            problems.append("{}: cannot measure: {!r}".format(check["what"], error))
            continue
        margin = af.number(airframe, check.get("margin", 0.0))
        ok = outer - inner >= margin
        print("{:28s} {:9.2f}   expected at least {:g}   {}".format(check["what"], outer - inner, margin, "ok" if ok else "FAIL"))
        if not ok:
            problems.append("{}: covered by {:.2f}, expected at least {:g}".format(check["what"], outer - inner, margin))
    return problems


def ground_problems(nodes, airframe, root):
    """Problems with how the model stands on the ground."""
    metre = airframe["units"]["length_m"]
    spec = airframe["checks"]["ground"]
    ground = af.number(airframe, spec["wl"]) * metre
    problems = []
    if abs(root["ground_y"] - ground) > 1e-6:
        problems.append("root ground_y {} is not the airframe's ground".format(root["ground_y"]))
    slack = airframe["checks"]["tolerance"] * metre
    for name in spec["resting_on"]:
        if name not in nodes:
            problems.append("{}: no such node to rest on".format(name))
            continue
        lowest = glb.extent(nodes[name]["vertices"], Y)[0]
        if abs(lowest - ground) > slack:
            problems.append("{} bottom is {:.2f} from the ground".format(name, (lowest - ground) / metre))
    lowest = glb.extent(points_of(nodes, list(nodes)), Y)[0]
    if lowest < ground - slack:
        problems.append("something reaches {:.2f} below the ground".format((ground - lowest) / metre))
    return problems


def moved(point, node, amount):
    """`point` after the node's articulation is displaced by `amount` (rad or m)."""
    extras = node["extras"]["articulation"]
    axis = tuple(extras["axis"])
    if extras["kind"] == "slide":
        return g.add(point, g.scale(axis, amount))
    return g.rotate_about(point, node["origin"], axis, amount)


def part_problems(nodes, airframe):
    """Problems with the moving parts: presence, limits, hinge placement and sense."""
    metre = airframe["units"]["length_m"]
    problems = []
    for name, spec in airframe["parts"].items():
        fail = lambda text: problems.append("{}: {}".format(name, text))
        if name not in nodes:
            fail("no node of that name")
            continue
        node = nodes[name]
        extras = node["extras"].get("articulation")
        if extras is None:
            fail("no articulation record")
            continue
        for key in ("kind", "control", "sense", "positive", "moves", "basis"):
            if key not in spec:
                fail("airframe entry lacks {!r}".format(key))
            elif extras.get(key) != spec[key]:
                fail("{} is {!r}, airframe says {!r}".format(key, extras.get(key), spec[key]))
        if spec.get("control") not in airframe["controls"]:
            fail("control {!r} is not described under [controls]".format(spec.get("control")))
        if spec.get("sense") not in (1, -1):
            fail("sense must be 1 or -1")
        if abs(g.norm(extras["axis"]) - 1.0) > 1e-6:
            fail("axis is not a unit vector")
        if spec.get("kind") != "spin":
            factor = math.pi / 180 if spec["kind"] == "hinge" else metre
            expected = [t * factor for t in spec["travel"]]
            if any(abs(a - b) > 1e-6 for a, b in zip((extras["min"], extras["max"]), expected)):
                fail("limits {} {} differ from the airframe's {}".format(extras["min"], extras["max"], spec["travel"]))
            if not extras["min"] <= 0.0 <= extras["max"] or extras["min"] == extras["max"]:
                fail("limits must bracket the rest position")

        points = points_of(nodes, glb.subtree(nodes, name))
        if not points:
            fail("nothing to move: no geometry at or below the node")
            continue
        if spec.get("kind") != "slide":
            # The hinge line must run through or close by the part it turns.
            axis, origin = tuple(extras["axis"]), node["origin"]
            reach = max(g.norm(g.sub(p, origin)) for p in points)
            nearest = min(g.norm(g.cross(g.sub(p, origin), axis)) for p in points)
            if nearest > max(0.25 * reach, 0.05):
                fail("hinge line passes {:.2f} m from the part".format(nearest))
        moves = spec.get("moves", [])
        if len(moves) != 2 or moves[0] not in POINTS or moves[1] not in DIRECTIONS:
            fail("moves must be [one of {}, one of {}]".format(sorted(POINTS), sorted(DIRECTIONS)))
            continue
        watched = max(points, key=POINTS[moves[0]])
        motion = g.sub(moved(watched, node, 0.02 if spec["kind"] != "slide" else 0.01), watched)
        if g.dot(motion, DIRECTIONS[moves[1]]) <= 0.3 * g.norm(motion):
            fail("a positive displacement does not move its {} point {}".format(*moves))
    for name, node in nodes.items():
        if "articulation" in node["extras"] and name not in airframe["parts"]:
            problems.append("{}: moves, but is not under [parts] in the airframe".format(name))
    return problems


def convention_problems(nodes, airframe, max_triangles):
    problems = []
    roots = [name for name, node in nodes.items() if node["parent"] is None]
    if len(roots) != 1 or "aircraft" not in nodes[roots[0]]["extras"]:
        return ["expected one root node carrying an 'aircraft' record"], None
    root = nodes[roots[0]]["extras"]["aircraft"]
    for key in ("name", "units", "axes", "origin", "reference_cg", "reference_weight_kg", "ground_y", "pilot_eye", "controls", "sources"):
        if key not in root:
            problems.append("root record lacks {!r}".format(key))
    metre, cg = airframe["units"]["length_m"], airframe["cg"]["reference"]
    expected = [cg.get("bl", 0.0) * metre, cg["wl"] * metre, cg["fs"] * metre]
    if any(abs(a - b) > 1e-6 for a, b in zip(root.get("reference_cg", []), expected)):
        problems.append("reference_cg {} is not the airframe's {}".format(root.get("reference_cg"), expected))
    if abs(root.get("reference_weight_kg", 0.0) - cg["weight"] * airframe["units"]["weight_kg"]) > 1e-6:
        problems.append("reference_weight_kg is not the airframe's reference weight")
    if len(root.get("pilot_eye", [])) != 3:
        problems.append("pilot_eye must be a point: [x, y, z] in the model frame")
    if root.get("controls") != airframe["controls"]:
        problems.append("root controls differ from the airframe's [controls]")
    for name, control in airframe["controls"].items():
        if "positive" not in control or ("range" in control) == ("unit" in control):
            problems.append("control {}: needs 'positive' and either 'range' or 'unit'".format(name))
    bad = [name for name in nodes if name != name.lower() or " " in name]
    if bad:
        problems.append("node names must be lower snake case: {}".format(bad))
    triangles = sum(node["triangles"] for node in nodes.values())
    if not 0 < triangles <= max_triangles:
        problems.append("{} triangles, the budget is {}".format(triangles, max_triangles))
    used = set().union(*(node["materials"] for node in nodes.values()))
    unknown = used - set(airframe["livery"]["materials"])
    if unknown:
        problems.append("materials not in the airframe livery: {}".format(sorted(unknown)))
    if airframe["checks"].get("symmetric", True):
        left, right = glb.extent(points_of(nodes, list(nodes)), X)
        if abs(left + right) > airframe["checks"]["tolerance"] * metre:
            problems.append("not symmetric about the centreline: {:.3f} to {:.3f} m".format(left, right))
    return problems, root


def main(argv):
    args = parse_args(argv)
    with open(args.airframe, "rb") as f:
        airframe = tomllib.load(f)
    problems = af.provenance_problems(airframe)
    nodes = glb.nodes(glb.load(args.model))

    more, root = convention_problems(nodes, airframe, args.max_triangles)
    problems += more
    if root is not None:
        problems += dimension_problems(nodes, airframe)
        problems += cover_problems(nodes, airframe)
        problems += ground_problems(nodes, airframe, root)
        problems += part_problems(nodes, airframe)
    print("{} nodes, {} triangles, {} moving parts".format(
        len(nodes), sum(n["triangles"] for n in nodes.values()), len(airframe["parts"])))
    for problem in problems:
        print("FAIL:", problem)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
