"""Check that the pilot cannot see out through the back of an opaque surface.

The simulator draws only the front of each face (render/src/gpu.rs,
`cull_mode`). A skin without a lining is thus invisible from the inside.
Rays go from the pilot's eye through a grid on the six sides of a cube.
The first opaque face on each ray must have its front to the eye, or lie on one that has.
Skin directly below a window pane is part of the window.

The cockpit view leaves out the nodes that are `outside_only`: the posts, the roof,
and their lining. A ray can go out where one of these stood, or beside it, where the
skin has an edge between the lining and a pane. For an aircraft with
such a node, the fuselage must not cover any of the view above the eye, except behind the pilot,
and the wing must not come through the floor.

With --sight, the view down is held to the angles that the manufacturer publishes.
"""

import argparse
import math

import glb

# Rays along each edge of a side of the cube: 2.3 degrees apart at its middle.
GRID = 50
# A lining can lie this far behind the back of a face, metres along the ray.
LINING = .05
# The simulator draws nothing nearer than 0.05 m along the axis of the camera
# (render/src/gpu.rs, `NEAR`). In the corner of a wide picture that is this far, metres.
NEAREST = .1
# The part of a triangle nearer than this to the plane of the eye is cut off, metres.
NEAR = 1e-3
# Behind the pilot, the tailcone can rise above the eye: 45 degrees to each side of straight aft, the tangent.
AFT = 1.0
# The floor: this far to each side of straight down, and forward and aft, the tangent.
DOWN = .5
# The first picture of the cockpit in the game, 16:10: the tangents to each side and up.
# Its field of view is 70 degrees from top to bottom (app/src/scene.rs, `camera`).
PICTURE = 1.6 * math.tan(math.radians(35)), math.tan(math.radians(35))
# The six sides of the cube, and the picture: an axis, a sign, and how far the side goes from its middle.
VIEWS = [(axis, sign, (1, 1)) for axis in range(3) for sign in (-1, 1)] + [(2, -1, PICTURE)]
# How much less and how much more the pilot can see than the published angles, degrees.
SIGHT = 1, 3


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def cross(a, b):
    return (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])


def triangles(gltf):
    """Each triangle: its part and material, whether it is glass, whether the cockpit view leaves it out, and its corners in the model frame."""
    doc, origins = gltf["json"], glb.nodes(gltf)
    for node in doc["nodes"]:
        if "mesh" not in node:
            continue
        origin, left_out = origins[node["name"]]["origin"], node.get("extras", {}).get("outside_only", False)
        for primitive in doc["meshes"][node["mesh"]]["primitives"]:
            material = doc["materials"][primitive["material"]]
            glass = material.get("alphaMode") == "BLEND" or material["name"] == "glass"
            points = [tuple(a + b for a, b in zip(p, origin)) for p in glb.accessor(gltf, primitive["attributes"]["POSITION"])]
            indices = [i for (i,) in glb.accessor(gltf, primitive["indices"])]
            for face in zip(indices[::3], indices[1::3], indices[2::3]):
                yield node["name"] + "/" + material["name"], glass, left_out, [points[i] for i in face]


def covered(corners, axis, sign, reach):
    """The cells of one of the views that a triangle can cover."""
    u, v = (axis + 1) % 3, (axis + 2) % 3
    ahead = []
    for a, b in zip(corners, corners[1:] + corners[:1]):
        da, db = sign * a[axis] - NEAR, sign * b[axis] - NEAR
        if da >= 0:
            ahead.append(a)
        if (da >= 0) != (db >= 0):
            ahead.append(tuple(p + (q - p) * da / (da - db) for p, q in zip(a, b)))
    if not ahead:
        return
    spans = []
    for k, far in zip((u, v), reach):
        at = [(p[k] / abs(p[axis]) / far + 1) / 2 * GRID - .5 for p in ahead]
        spans.append(range(max(0, math.ceil(min(at))), min(GRID - 1, math.floor(max(at))) + 1))
    for i in spans[0]:
        for j in spans[1]:
            ray = [0, 0, 0]
            ray[axis], ray[u], ray[v] = sign, ((i + .5) / GRID * 2 - 1) * reach[0], ((j + .5) / GRID * 2 - 1) * reach[1]
            yield (axis, sign, reach, i, j), tuple(ray)


def see_through(faces, eye):
    """The rays that meet an opaque face, and those that go out through the back of one.

    Each of the second is a distance, the name of the face, and the ray.
    The third value is the distance to the nearest drawn face, metres. The last has the
    name of the drawn face that stops each ray, without the propeller.
    """
    fronts, backs, panes, omitted = {}, {}, {}, {}
    for name, glass, left_out, corners in faces:
        a, b, c = corners = [sub(p, eye) for p in corners]
        normal = cross(sub(b, a), sub(c, a))
        for view in VIEWS:
            for cell, ray in covered(corners, *view):
                toward = dot(normal, ray)
                if abs(toward) < 1e-12:
                    continue
                sides = [dot(cross(p, q), ray) for p, q in ((a, b), (b, c), (c, a))]
                if min(sides) < 0 < max(sides):
                    continue
                distance = dot(normal, a) / toward
                nearest = panes if glass else omitted if left_out else fronts if toward < 0 else backs
                if distance > 0 and (cell not in nearest or distance < nearest[cell][0]):
                    nearest[cell] = distance, name, ray
    apart = lambda hit, other: (other[0] - hit[0]) * math.hypot(*hit[2]) if other else math.inf
    beside = lambda cell: ((*cell[:3], cell[3] + i, cell[4] + j) for i in (-1, 0, 1) for j in (-1, 0, 1))
    holes = {cell: hit for cell, hit in backs.items()
             if not any(near in omitted and omitted[near][0] <= hit[0] + LINING for near in beside(cell)) and apart(hit, fronts.get(cell)) > LINING and abs(apart(hit, panes.get(cell))) > LINING}
    nearest = min(hit[0] * math.hypot(*hit[2]) for hit in [*fronts.values(), *backs.values()])
    seen = {cell: hit[1] for cell, hit in fronts.items() if not hit[1].startswith("propeller")}
    return fronts.keys() | backs.keys() | omitted.keys(), holes, nearest, seen, bool(omitted)


def ahead(seen):
    """The share of the picture that the airframe covers."""
    return sum(cell[2] == PICTURE for cell in seen) / GRID ** 2


def sight(faces, eye, ahead):
    """How far down the pilot can see in the upright plane along `ahead`, a level axis of the model and its sign, degrees."""
    axis, sign = ahead
    across, down = 2 - axis, 90
    for name, glass, left_out, corners in faces:
        a, b, c = [sub(p, eye) for p in corners]
        if glass or left_out or name.startswith("propeller") or dot(cross(sub(b, a), sub(c, a)), a) >= 0:
            continue
        cut = [g for p, q in ((a, b), (b, c), (c, a)) if (p[across] < 0) != (q[across] < 0)
               for g in [[x + (y - x) * p[across] / (p[across] - q[across]) for x, y in zip(p, q)]]]
        angles = [math.degrees(math.atan2(p[1], sign * p[axis])) for p in cut if sign * p[axis] > 0]
        if angles and min(angles) < 0:
            down = min(down, max(0, -max(angles)))
    return down


def above(seen):
    """The names of what is drawn of the fuselage above the eye, but for behind the pilot."""
    def ray(axis, sign, reach, i, j):
        out = [0, 0, 0]
        out[axis], out[(axis + 1) % 3], out[(axis + 2) % 3] = sign, ((i + .5) / GRID * 2 - 1) * reach[0], ((j + .5) / GRID * 2 - 1) * reach[1]
        return out
    rays = ((name, ray(*cell)) for cell, name in seen.items() if name.startswith("fuselage/"))
    return sorted({name for name, (x, y, z) in rays if y > 0 and not (z > 0 and abs(x) <= AFT * z)})


def through_floor(seen):
    """The names of the parts of the wing that the pilot sees straight down."""
    at = lambda i: abs((i + .5) / GRID * 2 - 1)
    return sorted({name for (axis, sign, _, i, j), name in seen.items()
                   if (axis, sign) == (1, -1) and at(i) <= DOWN and at(j) <= DOWN and name.startswith("wing")})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", help="the aircraft's .glb")
    parser.add_argument("--bow", type=float, nargs=3, metavar=("FIRST", "LAST", "SILL"), default=(0, 0, 0),
                        help="a windscreen bow thinner than its skin, to keep the view ahead: the band of skin "
                             "between two stations and above a height, in metres, that can be see-through")
    parser.add_argument("--sight", type=float, nargs=2, metavar=("AHEAD", "ABEAM"),
                        help="the published angles of the view down, in degrees: ahead of the eye, and abeam on the captain's side")
    args = parser.parse_args()
    gltf, (first, last, sill) = glb.load(args.model), args.bow
    eye = next(node["extras"]["aircraft"]["pilot_eye"] for node in gltf["json"]["nodes"]
               if "aircraft" in node.get("extras", {}))
    faces = list(triangles(gltf))
    met, holes, nearest, seen, open_top = see_through(faces, eye)
    print("the airframe covers {:.0%} of the picture".format(ahead(seen)))
    angles = [sight(faces, eye, way) for way in ((2, -1), (0, -1))]
    print("the pilot sees {:.1f} degrees down ahead, and {:.1f} abeam".format(*angles))
    for angle, published in zip(angles, args.sight or ()):
        assert -SIGHT[0] <= angle - published <= SIGHT[1], "{:.1f} degrees and not {}".format(angle, published)
    at = lambda hole: [e + hole[0] * r for e, r in zip(eye, hole[2])]
    holes = [hole for hole in holes.values() if not (first <= at(hole)[2] <= last and at(hole)[1] >= sill)]
    assert not open_top or not above(seen), "above the eye the view has {}".format(above(seen))
    assert not open_top or not through_floor(seen), "the floor shows {}".format(through_floor(seen))
    assert len(met) > GRID * GRID, "the eye is not in a cockpit"
    assert nearest > NEAREST, "a surface {:.3f} m from the eye is too near to be drawn".format(nearest)
    shown = sorted(holes, key=lambda hole: hole[1])
    for hole in shown[::max(1, len(shown) // 40)]:
        print("the back of {} at x {:.2f}, y {:.2f}, z {:.2f}".format(hole[1], *at(hole)))
    assert not holes, "{} of {} rays go out through the back of a face".format(len(holes), len(met))


if __name__ == "__main__":
    main()
