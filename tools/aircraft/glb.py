"""Read a glTF binary into plain data. No dependencies beyond the standard library.

Only what the aircraft tests need: the node tree with extras, world
positions (the models use translations only), vertex positions and
triangles.
"""

import json
import struct

_COMPONENTS = {5120: "b", 5121: "B", 5122: "h", 5123: "H", 5125: "I", 5126: "f"}
_WIDTHS = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}


def load(path):
    """The file as `{"json": ..., "bin": bytes}`."""
    with open(path, "rb") as f:
        data = f.read()
    magic, version, length = struct.unpack_from("<4sII", data, 0)
    if magic != b"glTF" or version != 2:
        raise ValueError("{} is not a glTF 2 binary".format(path))
    chunks, offset = {}, 12
    while offset < length:
        size, kind = struct.unpack_from("<I4s", data, offset)
        chunks[kind] = data[offset + 8:offset + 8 + size]
        offset += 8 + size
    return {"json": json.loads(chunks[b"JSON"]), "bin": chunks.get(b"BIN\x00", b"")}


def accessor(gltf, index):
    """The elements of an accessor as a list of tuples."""
    doc = gltf["json"]
    acc = doc["accessors"][index]
    view = doc["bufferViews"][acc["bufferView"]]
    width = _WIDTHS[acc["type"]]
    fmt = "<{}{}".format(width, _COMPONENTS[acc["componentType"]])
    stride = view.get("byteStride") or struct.calcsize(fmt)
    start = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
    return [struct.unpack_from(fmt, gltf["bin"], start + i * stride) for i in range(acc["count"])]


def nodes(gltf):
    """Every node by name: parent, world position, extras, vertices in world space, triangles
    (count, and as index triples into the node's vertices).

    Raises if a node is rotated or scaled, which the aircraft convention
    forbids: a node's axes are the model's axes.
    """
    doc = gltf["json"]
    parents = {child: i for i, node in enumerate(doc["nodes"]) for child in node.get("children", [])}
    out = {}

    def world(i):
        node = doc["nodes"][i]
        if "matrix" in node or any(abs(a - b) > 1e-6 for a, b in zip(node.get("rotation", [0, 0, 0, 1]), [0, 0, 0, 1])) \
                or any(abs(s - 1) > 1e-6 for s in node.get("scale", [1, 1, 1])):
            raise ValueError("node {!r} is rotated or scaled".format(node.get("name")))
        t = node.get("translation", [0.0, 0.0, 0.0])
        if i not in parents:
            return tuple(t)
        return tuple(a + b for a, b in zip(world(parents[i]), t))

    for i, node in enumerate(doc["nodes"]):
        origin = world(i)
        vertices, triangles, materials, faces = [], 0, set(), []
        if "mesh" in node:
            for primitive in doc["meshes"][node["mesh"]]["primitives"]:
                points = accessor(gltf, primitive["attributes"]["POSITION"])
                base = len(vertices)
                vertices.extend(tuple(a + b for a, b in zip(p, origin)) for p in points)
                indices = [i for (i,) in accessor(gltf, primitive["indices"])] if "indices" in primitive else list(range(len(points)))
                triangles += len(indices) // 3
                faces.extend(tuple(base + i for i in indices[k:k + 3]) for k in range(0, len(indices) - 2, 3))
                if "material" in primitive:
                    materials.add(doc["materials"][primitive["material"]]["name"])
        out[node["name"]] = {
            "parent": doc["nodes"][parents[i]]["name"] if i in parents else None,
            "origin": origin,
            "extras": node.get("extras", {}),
            "vertices": vertices,
            "triangles": triangles,
            "faces": faces,
            "materials": materials,
        }
    return out


def subtree(all_nodes, name):
    """Names of `name` and everything below it."""
    names = [name]
    for other, node in all_nodes.items():
        if node["parent"] == name:
            names.extend(subtree(all_nodes, other))
    return names


def extent(points, axis):
    values = [p[axis] for p in points]
    return min(values), max(values)
