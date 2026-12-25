"""Check that the pilot cannot see out through the back of an opaque surface.

The simulator draws only the front of each face (render/src/gpu.rs,
`cull_mode`). A skin without a lining is thus invisible from the inside.
Rays go from the pilot's eye through a grid on the six sides of a cube.
The first opaque face on each ray must have its front to the eye, or lie on one that has.
Skin directly below a window pane is part of the window.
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
# The forward view: the tangents of 30 degrees to each side, and of 17 up and down.
FORWARD = math.tan(math.radians(30)), math.tan(math.radians(17))


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def cross(a, b):
    return (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])


def triangles(gltf):
    """Each triangle: its part and material, whether it is glass, and its corners in the model frame."""
    doc, origins = gltf["json"], glb.nodes(gltf)
    for node in doc["nodes"]:
        if "mesh" not in node:
            continue
        origin = origins[node["name"]]["origin"]
        for primitive in doc["meshes"][node["mesh"]]["primitives"]:
            material = doc["materials"][primitive["material"]]
            glass = material.get("alphaMode") == "BLEND" or material["name"] == "glass"
            points = [tuple(a + b for a, b in zip(p, origin)) for p in glb.accessor(gltf, primitive["attributes"]["POSITION"])]
            indices = [i for (i,) in glb.accessor(gltf, primitive["indices"])]
            for face in zip(indices[::3], indices[1::3], indices[2::3]):
                yield node["name"] + "/" + material["name"], glass, [points[i] for i in face]


def covered(corners, axis, sign):
    """The cells of a side of the cube that a triangle can cover."""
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
    for k in (u, v):
        at = [(p[k] / abs(p[axis]) + 1) / 2 * GRID - .5 for p in ahead]
        spans.append(range(max(0, math.ceil(min(at))), min(GRID - 1, math.floor(max(at))) + 1))
    for i in spans[0]:
        for j in spans[1]:
            ray = [0, 0, 0]
            ray[axis], ray[u], ray[v] = sign, (i + .5) / GRID * 2 - 1, (j + .5) / GRID * 2 - 1
            yield (axis, sign, i, j), tuple(ray)


def see_through(faces, eye):
    """The rays that meet an opaque face, and those that go out through the back of one.

    Each of the second is a distance, the name of the face, and the ray.
    The third value is the distance to the nearest face, metres. The last has the
    rays that a drawn face stops, without the propeller.
    """
    fronts, backs, panes = {}, {}, {}
    for name, glass, corners in faces:
        a, b, c = corners = [sub(p, eye) for p in corners]
        normal = cross(sub(b, a), sub(c, a))
        for axis in range(3):
            for sign in (-1, 1):
                for cell, ray in covered(corners, axis, sign):
                    toward = dot(normal, ray)
                    if abs(toward) < 1e-12:
                        continue
                    sides = [dot(cross(p, q), ray) for p, q in ((a, b), (b, c), (c, a))]
                    if min(sides) < 0 < max(sides):
                        continue
                    distance = dot(normal, a) / toward
                    nearest = panes if glass else fronts if toward < 0 else backs
                    if distance > 0 and (cell not in nearest or distance < nearest[cell][0]):
                        nearest[cell] = distance, name, ray
    apart = lambda hit, other: (other[0] - hit[0]) * math.hypot(*hit[2]) if other else math.inf
    holes = {cell: hit for cell, hit in backs.items()
             if apart(hit, fronts.get(cell)) > LINING and abs(apart(hit, panes.get(cell))) > LINING}
    nearest = min(hit[0] * math.hypot(*hit[2]) for hit in [*fronts.values(), *backs.values()])
    seen = {cell for cell, hit in fronts.items() if not hit[1].startswith("propeller")}
    return fronts.keys() | backs.keys(), holes, nearest, seen


def ahead(seen):
    """The share of the forward view that the airframe covers: x is right, y is up, and z is aft."""
    at = lambda i: abs((i + .5) / GRID * 2 - 1)
    view = [(2, -1, i, j) for i in range(GRID) for j in range(GRID) if at(i) <= FORWARD[0] and at(j) <= FORWARD[1]]
    return sum(cell in seen for cell in view) / len(view)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", help="the aircraft's .glb")
    parser.add_argument("--bow", type=float, nargs=3, metavar=("FIRST", "LAST", "SILL"), default=(0, 0, 0),
                        help="a windscreen bow thinner than its skin, to keep the view ahead: the band of skin "
                             "between two stations and above a height, in metres, that can be see-through")
    args = parser.parse_args()
    gltf, (first, last, sill) = glb.load(args.model), args.bow
    eye = next(node["extras"]["aircraft"]["pilot_eye"] for node in gltf["json"]["nodes"]
               if "aircraft" in node.get("extras", {}))
    met, holes, nearest, seen = see_through(triangles(gltf), eye)
    print("the airframe covers {:.0%} of the forward view, 60 by 34 degrees".format(ahead(seen)))
    at = lambda hole: [e + hole[0] * r for e, r in zip(eye, hole[2])]
    holes = [hole for hole in holes.values() if not (first <= at(hole)[2] <= last and at(hole)[1] >= sill)]
    assert len(met) > GRID * GRID, "the eye is not in a cockpit"
    assert nearest > NEAREST, "a surface {:.3f} m from the eye is too near to be drawn".format(nearest)
    shown = sorted(holes, key=lambda hole: hole[1])
    for hole in shown[::max(1, len(shown) // 40)]:
        print("the back of {} at x {:.2f}, y {:.2f}, z {:.2f}".format(hole[1], *at(hole)))
    assert not holes, "{} of {} rays go out through the back of a face".format(len(holes), len(met))


if __name__ == "__main__":
    main()
