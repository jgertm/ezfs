"""Write the stand-in's model: its record, and one small triangle.

    model --record record.json --out model.glb

A picture without the aircraft reads only the record: where the pilot's
eyes and the lights are. The loader (//model) wants a mesh too.
"""

import argparse
import json
import struct


def main():
    parser = argparse.ArgumentParser(prog="model", description=__doc__.split("\n")[0])
    parser.add_argument("--record", required=True)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    with open(args.record) as f:
        record = json.load(f)
    # Three positions, three normals, three indices.
    binary = struct.pack("<18f3I", 0, 0, 0, 0.01, 0, 0, 0, 0.01, 0, *(0, 0, 1) * 3, 0, 1, 2)
    corners = {"componentType": 5126, "count": 3, "type": "VEC3"}
    gltf = {
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "stand_in", "mesh": 0, "extras": {"aircraft": record}}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}, "indices": 2, "material": 0}]}],
        "materials": [{"name": "grey"}],
        "buffers": [{"byteLength": len(binary)}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 36},
            {"buffer": 0, "byteOffset": 72, "byteLength": 12},
        ],
        "accessors": [
            {"bufferView": 0, **corners, "min": [0, 0, 0], "max": [0.01, 0.01, 0]},
            {"bufferView": 1, **corners},
            {"bufferView": 2, "componentType": 5125, "count": 3, "type": "SCALAR"},
        ],
    }
    text = json.dumps(gltf).encode()
    text += b" " * (-len(text) % 4)
    with open(args.out, "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, 12 + 8 + len(text) + 8 + len(binary)))
        f.write(struct.pack("<I4s", len(text), b"JSON") + text)
        f.write(struct.pack("<I4s", len(binary), b"BIN\0") + binary)


if __name__ == "__main__":
    main()
