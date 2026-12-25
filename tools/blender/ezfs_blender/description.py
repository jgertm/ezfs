"""The model description: what a model script returns and how it maps to glTF.

A description is plain data:

    {"name": "c172sp",
     "unit_scale": 0.0254,            # metres per unit of the numbers below
     "metadata": {...},               # goes to the root node's extras
     "materials": {name: {"color": [r, g, b], "metallic": m, "roughness": r}},
     "parts": [{"name": "rudder",
                "parent": None,       # or the name of an earlier part
                "pivot": (fs, bl, wl),
                "meshes": [{"material": name, "vertices": [...], "faces": [...]}],
                                      # or "face_materials": [name per face]
                                      # optional "corner_normals": [vectors per face, or None to auto-smooth]
                "articulation": None  # or the part's [parts.<name>] table from
                                      # the airframe file plus "axis": the
                                      # hinge or slide direction, station frame
                "armament": None      # optional: the id of the [[armament]] it is
                                      # part of, and drawn with
                "outside_only": False # optional: true for what the cockpit view
                                      # leaves out (assets/aircraft/README.md)
               }, ...]}

A part's name becomes its node's name. `metadata` must hold the root
record described in assets/aircraft/README.md.

Points are in the station frame: x aft (fuselage station), y right (butt
line), z up (waterline), origin at the manufacturer's datum. The functions
here turn that into the frames of Blender and of the glTF file. They are
pure, so the model test can use them without Blender.
Corner normals are unit vectors in the same station frame, in face vertex order.
"""

import math

KINDS = ("hinge", "slide", "spin")


def to_gltf_axes(v):
    """Station frame to glTF: x right, y up, z aft. A proper rotation."""
    return (v[1], v[2], v[0])


def to_blender_axes(v):
    """Station frame to Blender: x right, y forward, z up.

    Blender's exporter then writes (x, z, -y), which is `to_gltf_axes`.
    """
    return (v[1], -v[0], v[2])


def gltf_to_blender_axes(v):
    return (v[0], -v[2], v[1])


def scaled(v, k):
    return tuple(c * k for c in v)


def articulation_extras(articulation, unit_scale):
    """The articulation record written to a node's extras: SI units, glTF axes."""
    kind = articulation["kind"]
    if kind not in KINDS:
        raise ValueError("unknown articulation kind {!r}".format(kind))
    axis = articulation["axis"]
    length = math.sqrt(sum(c * c for c in axis))
    out = {
        key: value
        for key, value in articulation.items()
        if key not in ("axis", "travel")
    }
    out["axis"] = [c / length for c in to_gltf_axes(axis)]
    if kind != "spin":
        low, high = articulation["travel"]
        factor = math.pi / 180.0 if kind == "hinge" else unit_scale
        out["min"], out["max"] = low * factor, high * factor
        out["unit"] = "rad" if kind == "hinge" else "m"
    return out


def position(extras, control_value):
    """Node displacement (rad or m) for a control value, from a node's articulation extras.

    The control value times `sense` gives the surface's own command `s` in
    [-1, 1]; positive `s` runs to `max`, negative to `min`, so unequal
    travels (aileron differential) come out right. A spin takes radians.
    """
    s = control_value * extras["sense"]
    if extras["kind"] == "spin":
        return s
    return s * extras["max"] if s >= 0 else -s * extras["min"]


def face_materials(mesh):
    """The material name of each face of a mesh piece."""
    if "face_materials" in mesh:
        return mesh["face_materials"]
    return [mesh["material"]] * len(mesh["faces"])


def validate(description):
    """Raise ValueError unless the description is well formed."""
    names = set()
    for part in description["parts"]:
        name = part["name"]
        if name in names:
            raise ValueError("duplicate part {!r}".format(name))
        if part["parent"] is not None and part["parent"] not in names:
            raise ValueError("part {!r}: parent {!r} must come before it".format(name, part["parent"]))
        names.add(name)
        for mesh in part["meshes"]:
            materials = face_materials(mesh)
            if len(materials) != len(mesh["faces"]):
                raise ValueError("part {!r}: one material per face is required".format(name))
            unknown = set(materials) - set(description["materials"])
            if unknown:
                raise ValueError("part {!r}: unknown materials {}".format(name, sorted(unknown)))
            count = len(mesh["vertices"])
            if any(i < 0 or i >= count for face in mesh["faces"] for i in face):
                raise ValueError("part {!r}: face index out of range".format(name))
            if "corner_normals" in mesh:
                normals = mesh["corner_normals"]
                faces = mesh["faces"]
                if len(normals) != len(faces) or any(
                    corner is not None and len(corner) != len(face)
                    for face, corner in zip(faces, normals)
                ):
                    raise ValueError("part {!r}: one normal per face corner is required".format(name))
    return description
