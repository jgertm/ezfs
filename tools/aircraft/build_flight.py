"""Build an aircraft's flight model file from its airframe and flight data.

    build_flight --airframe airframe.toml --flight flight.toml --out <id>.flight.json

`airframe.toml` gives the geometry, in the manufacturer's stations and
units, under [aero]: lifting surfaces, bodies, the propeller, jets
and the rotors of a helicopter.
`flight.toml` gives what geometry cannot: mass properties, section and
flap behaviour, drag coefficients, the engine, the landing gear. The
output is everything the simulation needs, in SI and body axes (x
forward, y right, z down, from the reference centre of gravity), with
each surface cut into strips. `sim/src/aircraft.rs` reads it;
assets/aircraft/README.md describes both inputs.

Pure functions over plain data, and nothing about any one aircraft.
"""

import argparse
import json
import math
import sys
import tomllib

import airframe as af

# Words of a part's `moves` direction, as unit vectors in body axes.
DIRECTIONS = {"down": (0, 0, 1), "up": (0, 0, -1), "left": (0, -1, 0), "right": (0, 1, 0)}


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="build_flight", description=__doc__.split("\n")[0])
    parser.add_argument("--airframe", required=True)
    parser.add_argument("--flight", required=True)
    parser.add_argument("--out", required=True)
    return parser.parse_args(argv)


def add(a, b):
    return tuple(x + y for x, y in zip(a, b))


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def scale(a, k):
    return tuple(x * k for x in a)


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def unit(a):
    return scale(a, 1.0 / math.sqrt(dot(a, a)))


def lerp(a, b, t):
    return a + (b - a) * t


def rotate(v, axis, angle):
    """`v` turned about the unit vector `axis` by `angle`, right-handed."""
    c, s = math.cos(angle), math.sin(angle)
    return add(add(scale(v, c), scale(cross(axis, v), s)), scale(axis, dot(axis, v) * (1.0 - c)))


def body(airframe, station):
    """A station-frame point [FS, BL, WL] in body axes at the reference centre of gravity, metres."""
    cg, metre = airframe["cg"]["reference"], airframe["units"]["length_m"]
    fs, bl, wl = station
    return ((cg["fs"] - fs) * metre, (bl - cg.get("bl", 0.0)) * metre, (cg["wl"] - wl) * metre)


def numbers(airframe, values):
    return [af.number(airframe, v) for v in values]


def station_at(stations, axis, coordinate):
    """The surface's leading edge, chord and incidence at a span coordinate, interpolated between stations."""
    for s0, s1 in zip(stations, stations[1:]):
        if min(s0[axis], s1[axis]) <= coordinate <= max(s0[axis], s1[axis]):
            t = (coordinate - s0[axis]) / (s1[axis] - s0[axis])
            return [lerp(a, b, t) for a, b in zip(s0, s1)]
    raise ValueError("span coordinate {} is off the surface".format(coordinate))


def edges(stations, axis, counts):
    """Span coordinates of the strip edges: each pair of stations cut into its number of equal strips."""
    if len(counts) != len(stations) - 1:
        raise ValueError("`strips` needs one count for each pair of stations")
    out = [stations[0][axis]]
    for s0, s1, count in zip(stations, stations[1:], counts):
        out += [lerp(s0[axis], s1[axis], (k + 1) / count) for k in range(count)]
    return out


def strip_controls(airframe, surface, axis, lo, hi, chord, normal, mirrored):
    """The controls on the strip between span coordinates lo and hi."""
    out = []
    for control in surface.get("controls", []):
        side = control.get("side", "both")
        if (side == "right" and mirrored) or (side == "left" and not mirrored):
            continue
        start, end = sorted(numbers(airframe, [control["from"], control["to"]]))
        overlap = min(hi, end) - max(lo, start)
        if overlap <= 1e-9:
            continue
        name = control.get("mirror_part", control["part"]) if mirrored else control["part"]
        part = airframe["parts"][name]
        t = (0.5 * (max(lo, start) + min(hi, end)) - start) / (end - start)
        if "chord_fraction" in control:
            fraction = lerp(*control["chord_fraction"], t)
        else:
            fraction = lerp(*numbers(airframe, control["chord"]), t) / chord
        towards = dot(DIRECTIONS[part["moves"][1]], normal)
        slat = part["control"] == "slat"
        if part["moves"][0] != ("forward" if slat else "aft") or abs(towards) < 0.5:
            raise ValueError("{}: `moves` must take the trailing edge, or a slat's nose, along the surface's lift direction".format(name))
        # A hinge turns by degrees. A slide goes by metres.
        travel = math.radians if part["kind"] == "hinge" else float
        out.append({
            "input": part["control"],
            "sense": float(part["sense"]),
            "sign": -math.copysign(1.0, towards),
            "min": travel(part["travel"][0]),
            "max": travel(part["travel"][1]),
            "chord_fraction": fraction,
            "span_fraction": overlap / (hi - lo),
        })
    return out


def surface_strips(airframe, surface):
    """One surface cut into strips, in body axes. A mirrored surface runs from the left tip to the right."""
    metre = airframe["units"]["length_m"]
    axis = {"bl": 1, "wl": 2}[surface["span_axis"]]
    stations = [numbers(airframe, s) for s in surface["stations"]]
    cuts = edges(stations, axis, surface["strips"])
    aft = (-1.0, 0.0, 0.0)

    def half(mirrored):
        flip = (lambda p: (p[0], -p[1], p[2])) if mirrored else (lambda p: p)
        strips = []
        for lo, hi in zip(cuts, cuts[1:]):
            ends = [station_at(stations, axis, c) for c in (lo, hi)]
            leading = [flip(body(airframe, e[:3])) for e in ends]
            # The line always runs the same way along the surface.
            if mirrored:
                ends, leading = ends[::-1], leading[::-1]
            span = unit(sub(leading[1], leading[0]))
            chord_dirs = [rotate(aft, span, math.radians(e[4])) for e in ends]
            quarter = [add(le, scale(d, 0.25 * e[3] * metre)) for le, d, e in zip(leading, chord_dirs, ends)]
            chord = 0.5 * (ends[0][3] + ends[1][3])
            chord_dir = unit(add(*chord_dirs))
            normal = unit(cross(chord_dir, sub(quarter[1], quarter[0])))
            strips.append({
                "surface": surface["name"],
                "section": surface["section"],
                "a": quarter[0],
                "b": quarter[1],
                "chord": chord * metre,
                "chord_dir": chord_dir,
                "controls": strip_controls(airframe, surface, axis, min(lo, hi), max(lo, hi), chord, normal, mirrored),
                "aspect_factor": surface.get("aspect_factor", 1.0),
                "beside_body": surface.get("beside_body", False),
            })
        return strips[::-1] if mirrored else strips

    return half(True) + half(False) if surface.get("mirror") else half(False)


def profile_body(airframe, spec):
    """A body given as cross-sections [FS, top WL, bottom WL, half width, ...]: its areas, volume and centre line."""
    metre = airframe["units"]["length_m"]
    sections = af.at(airframe, spec["sections"])
    fullness = spec["fullness"]
    area = lambda s: fullness * (s[1] - s[2]) * 2.0 * s[3]
    side = plan = volume = moment_fs = moment_wl = 0.0
    for s0, s1 in zip(sections, sections[1:]):
        length = s1[0] - s0[0]
        heights = [s[1] - s[2] for s in (s0, s1)]
        panel = 0.5 * (heights[0] + heights[1]) * length
        side += panel
        plan += (s0[3] + s1[3]) * length
        volume += 0.5 * (area(s0) + area(s1)) * length
        moment_fs += panel * 0.5 * (s0[0] + s1[0])
        moment_wl += panel * 0.25 * (s0[1] + s0[2] + s1[1] + s1[2])
    at = body(airframe, (moment_fs / side, 0.0, moment_wl / side))
    profile = []
    for s in sections:
        x, y, z = body(airframe, (s[0], 0.0, 0.5 * (s[1] + s[2])))
        profile.append([x, y, z, math.sqrt(area(s) / math.pi) * metre])
    return {
        "at": at,
        "areas": [max(area(s) for s in sections) * metre**2, side * metre**2, plan * metre**2],
        "volume": volume * metre**3,
        "profile": profile,
    }


def side_force(airframe, spec, factor, interference):
    """The side force of a body with separated flow along its tail: its area per radian of sideslip, and where it acts.

    C. H. Wolowicz and R. B. Yancey, NASA TN D-6800 (1972), section 4.3
    and figure 4.3-4: potential flow holds up to the station x0 = 0.374 l
    + 0.533 x1, where x1 is where the section's area falls fastest, and
    gives 2 (k2 - k1) S(x0). Without separation the tail behind x0 would
    cancel that, so the force acts where the lost one did. NASA TN D-6946,
    equation 4.1.2-1: the wing multiplies the whole by `interference`; its
    part is put at the quarter chord of the first surface's root.
    """
    metre = airframe["units"]["length_m"]
    sections = af.at(airframe, spec["sections"])
    area = lambda s: spec["fullness"] * (s[1] - s[2]) * 2.0 * s[3]
    pairs = list(zip(sections, sections[1:]))
    steepest = min(pairs, key=lambda p: (area(p[1]) - area(p[0])) / (p[1][0] - p[0][0]))
    nose, end = sections[0][0], sections[-1][0]
    x0 = nose + 0.374 * (end - nose) + 0.533 * (0.5 * (steepest[0][0] + steepest[1][0]) - nose)
    a, b = next(p for p in pairs if p[0][0] <= x0 <= p[1][0])
    t = (x0 - a[0]) / (b[0] - a[0])
    cut = [lerp(u, v, t) for u, v in zip(a, b)]
    tail = [cut] + [s for s in sections if s[0] > x0]
    # Where the lost force acted: each length of the tail loses what its area falls by; the blunt end keeps its own.
    lost = [(area(p) - area(q), 0.5 * (p[0] + q[0]), 0.25 * (p[1] + p[2] + q[1] + q[2])) for p, q in zip(tail, tail[1:])]
    lost.append((area(tail[-1]), end, 0.5 * (tail[-1][1] + tail[-1][2])))
    total = sum(l[0] for l in lost)
    theory = [sum(l[0] * l[k] for l in lost) / total for k in (1, 2)]
    root = numbers(airframe, airframe["aero"]["surface"][0]["stations"][0])
    share = 1.0 / interference
    at = (lerp(root[0] + 0.25 * root[3], theory[0], share), 0.0, lerp(0.5 * (cut[1] + cut[2]), theory[1], share))
    return {"area": 2.0 * factor * interference * total * metre**2, "at": body(airframe, at)}


def bodies(airframe, flight):
    out = []
    for spec in airframe["aero"].get("body", []):
        if "sections" in spec:
            geometry = profile_body(airframe, spec)
        else:
            metre = airframe["units"]["length_m"]
            geometry = {
                "at": body(airframe, numbers(airframe, spec["at"])),
                "areas": [a * metre**2 for a in numbers(airframe, spec["areas"])],
            }
        names = [spec["name"]] + ([spec["mirror_name"]] if "mirror_name" in spec else [])
        for i, name in enumerate(names):
            behaviour = flight.get("bodies", {}).get(spec["name"])
            if behaviour is None:
                raise ValueError("flight file has no [bodies.{}]".format(spec["name"]))
            at = geometry["at"] if i == 0 else (geometry["at"][0], -geometry["at"][1], geometry["at"][2])
            behaviour = dict(behaviour)
            interference = behaviour.pop("side_interference", None)
            if interference is not None:
                behaviour["side_force"] = side_force(airframe, spec, behaviour["munk_factor"], interference)
            kinds = {k: spec[k] for k in ("retracts", "airbrake") if k in spec}
            out.append({**geometry, **behaviour, **kinds, "name": name, "at": at})
    return out


def propeller(airframe, flight):
    spec = airframe["aero"]["propeller"]
    metre = airframe["units"]["length_m"]
    radius = 0.5 * af.number(airframe, spec["diameter"]) * metre
    pitch = af.number(airframe, spec["pitch"]) * metre
    # A blade twisted for one pitch and turned in its hub to another setting.
    turn = math.radians(spec.get("turn", 0.0))
    stations = [
        {"radius": x * radius, "chord": c * radius, "pitch": math.atan(pitch / (2.0 * math.pi * x * radius)) + turn}
        for x, c in spec["blade"]
    ]
    up, right = math.radians(spec.get("axis_up", 0.0)), math.radians(spec.get("axis_right", 0.0))
    return {
        **flight["propeller"],
        "hub": body(airframe, numbers(airframe, spec["hub"])),
        "axis": unit((math.cos(up) * math.cos(right), math.sin(right), -math.sin(up))),
        "radius": radius,
        "blades": af.number(airframe, spec["blades"]),
        "direction": {"clockwise": 1.0, "counterclockwise": -1.0}[spec["rotation"]],
        "stations": stations,
    }


def rotor_blades(airframe, spec, behaviour, axis):
    """A helicopter rotor's blades (`helicopter::Blades`): the airframe's geometry with the behaviour of the flight file."""
    metre = airframe["units"]["length_m"]
    radius = 0.5 * af.number(airframe, spec["diameter"])
    twist = math.radians(af.number(airframe, spec["twist"]))
    stations = [numbers(airframe, s) for s in spec["blade"]]
    return {
        **{k: behaviour[k] for k in ("section", "thickness", "induced_factor", "inertia")},
        "hub": body(airframe, numbers(airframe, spec["hub"])),
        "axis": axis,
        "radius": radius * metre,
        "blades": af.number(airframe, spec["blades"]),
        "stations": [(r * metre, c * metre, twist * (r / radius - 0.75)) for r, c in stations],
    }


def helicopter(airframe, flight):
    """The rotors, their rigging and what turns them (sim/src/helicopter.rs)."""
    spec, behaviour = airframe["aero"]["helicopter"], flight["helicopter"]
    rig, tail, drive = airframe["rotor"]["rigging"], airframe["tail_rotor"], airframe["drive"]
    angles = lambda *degrees: [math.radians(d) for d in degrees]
    main = {
        "blades": rotor_blades(airframe, spec["main"], behaviour["main"], (0.0, 0.0, -1.0)),
        "direction": {"counterclockwise": 1.0, "clockwise": -1.0}[spec["rotation"]],
        "collective": angles(*rig["collective"]),
        "fore": angles(rig["aft"], rig["forward"]),
        "side": angles(rig["left"], rig["right"]),
        "stop": math.radians(airframe["rotor"]["stop"]["teeter"]),
        "rated": behaviour["main"]["rated"],
        "limits": behaviour["main"]["limits"],
        "warning": behaviour["main"]["warning"],
    }
    shaft = drive["main"][1] / drive["main"][0]
    return {
        **behaviour,
        "main": main,
        "tail": {
            "blades": rotor_blades(airframe, spec["tail"], behaviour["tail"], DIRECTIONS[spec["pushes"]]),
            "pitch": angles(tail["left_pedal"], tail["right_pedal"]),
            "gear": shaft * drive["tail"][0] / drive["tail"][1],
            "fin": behaviour["tail"]["fin"],
        },
        "transmission": {**behaviour["transmission"], "gear": shaft / drive["belts"]},
    }


def jets(airframe, flight):
    """The jets, from the left to the right: `[[aero.jet]]`'s places, a mirrored one on both sides, with the engine of `[jet]`, a turbojet, or `[turbofan]`."""
    engine = {"turbofan": flight["turbofan"]} if "turbofan" in flight else {"turbojet": flight.get("jet")}
    out = []
    for spec in airframe["aero"].get("jet", []):
        up, right = math.radians(spec.get("axis_up", 0.0)), math.radians(spec.get("axis_right", 0.0))
        for side in (-1.0, 1.0) if spec.get("mirror") else (1.0,):
            place = lambda p: (lambda x, y, z: (x, side * y, z))(*body(airframe, numbers(airframe, p)))
            out.append({
                "intake": place(spec["intake"]),
                "nozzle": place(spec["nozzle"]),
                "axis": unit((math.cos(up) * math.cos(right), side * math.sin(right), -math.sin(up))),
                "engine": engine,
            })
    return sorted(out, key=lambda j: j["nozzle"][1])


def loading(airframe):
    """The weight and balance data, `[loading]`, in SI and body axes; None if there is none."""
    spec = airframe.get("loading")
    if spec is None:
        return None
    units = airframe["units"]
    kg, metre = units["weight_kg"], units["length_m"]

    def points(station):
        fs, wl = af.number(airframe, station["fs"]), af.number(airframe, station["wl"])
        # One place off the centreline, or a pair, one on each side.
        if "at_bl" in station:
            return [body(airframe, (fs, station["at_bl"], wl))]
        bl = station.get("bl", 0.0)
        return [body(airframe, (fs, b, wl)) for b in ((-bl, bl) if bl else (0.0,))]

    stations, per_unit = [], []
    for s in spec["station"]:
        unit_kg = s["unit_weight"] * kg if "unit" in s else kg
        out = {"name": s["name"], "at": points(s)}
        if "max" in s:
            out["max"] = af.number(airframe, s["max"]) * unit_kg
        if "unit" in s:
            out["unit"] = [s["unit"], unit_kg]
        if "tank" in s:
            out["tank"] = {k: v * unit_kg if k == "low" else v for k, v in s["tank"].items()}
        # A tank in each wing: a station each, of half the capacity.
        if "sides" in s:
            half = {**out, "max": out["max"] / 2}
            sides = zip(s["sides"], out["at"], (False, True))
            both = [{**half, "name": name, "at": [at], "halved": right} for name, at, right in sides]
        else:
            both = [out]
        stations += both
        per_unit += [unit_kg] * len(both)
    names = [s["name"] for s in stations]
    empty = spec["empty"]
    cg = airframe["cg"]
    line = lambda points: [[w * kg, fs * metre] for w, fs in points]
    return {
        "units": {"mass": units["weight"], "mass_kg": kg, "arm": units["length"], "arm_m": metre},
        "empty": {
            "mass": empty["weight"] * kg,
            "at": body(airframe, (empty["moment"] / empty["weight"], empty.get("bl", 0.0), empty["wl"])),
        },
        "stations": stations,
        "reference": [load * k for load, k in zip(spec["reference"], per_unit)],
        "limits": [
            {"name": l["name"], "stations": [names.index(n) for n in l["stations"]], "max": l["max"] * kg}
            for l in spec.get("limit", [])
        ],
        "envelopes": [
            {"name": c, "forward": line(cg[c + "_forward"]), "aft": line(cg[c + "_aft"])}
            for c in spec["categories"]
        ],
    }


def armament(airframe, flight, spec):
    """One of the airframe's armaments: its name, its mass on the two sides, and its
    guns, if it has them, with those of a second kind: what `flight.toml` says of them,
    their muzzles where the airframe has them, a pair for each entry, and the sight line."""
    kg = airframe["units"]["weight_kg"]
    # A point on the centre line is one point.
    sides = lambda p: [body(airframe, (p[2], side * p[0], p[1])) for side in ((-1, 1) if p[0] else (1,))]
    kinds = [("guns", spec.get("muzzles"), flight.get("guns", {}).get(spec["id"])),
             ("second", spec.get("second_muzzles"), flight.get("second_guns", {}).get(spec["id"]))]
    if any((muzzles is None) != (guns is None) for _, muzzles, guns in kinds):
        raise ValueError("armament {}: the airframe's muzzles and the flight file's guns go together".format(spec["id"]))
    out = {"id": spec["id"], "name": spec["name"], "mass": spec["mass"] * kg, "at": sides(spec["at"]) if "at" in spec else []}
    for name, muzzles, guns in kinds:
        if guns is not None:
            sight = airframe["gunsight"]
            out[name] = {**guns, "muzzles": [m for p in muzzles for m in sides(p)], "sight": body(airframe, (sight["fs"], 0.0, sight["wl"]))}
    return out


def pilot_eye(airframe, datum):
    """The pilot's eye in body axes: that of the panel, or the station of one without an attitude indicator."""
    if "attitude" in airframe["panel"]:
        right, up, aft = airframe["panel"]["attitude"]["eye"]
        return add(datum, (-aft, right, -up))
    eye = airframe["cabin"]["pilot_eye"]
    return body(airframe, (eye["fs"], eye["bl"], eye["wl"]))


def build(airframe, flight):
    """The flight model file's contents."""
    out = {k: v for k, v in flight.items() if k not in ("bodies", "fit", "guns", "second_guns", "jet", "turbofan")}
    out["strips"] = [s for surface in airframe["aero"]["surface"] for s in surface_strips(airframe, surface)]
    out["bodies"] = bodies(airframe, flight)
    if "propeller" in airframe["aero"]:
        out["propeller"] = propeller(airframe, flight)
    if "helicopter" in airframe["aero"]:
        out["helicopter"] = helicopter(airframe, flight)
    out["jets"] = jets(airframe, flight)
    out["datum"] = body(airframe, (0.0, 0.0, 0.0))
    out["pilot"] = {"eye": pilot_eye(airframe, out["datum"]), **flight["pilot"]}
    if "loading" in airframe:
        out["loading"] = loading(airframe)
    if "armament" in airframe:
        out["armaments"] = [armament(airframe, flight, spec) for spec in airframe["armament"]]
    return out


def main(argv):
    args = parse_args(argv)
    with open(args.airframe, "rb") as f:
        airframe = tomllib.load(f)
    with open(args.flight, "rb") as f:
        flight = tomllib.load(f)
    with open(args.out, "w") as f:
        json.dump(build(airframe, flight), f, indent=1)
        f.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
