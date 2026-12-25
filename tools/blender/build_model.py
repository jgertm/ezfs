"""Build a glTF binary from a model description. Runs inside Blender.

    blender --background --python build_model.py -- \
        --model model.py --airframe airframe.toml --out model.glb

`model.py` defines `build(airframe) -> description` (see
ezfs_blender/description.py). This script is the only place the
description meets Blender: it makes one object per part, parents them,
attaches the articulation records and exports.
"""

import argparse
import importlib.util
import math
import os
import sys
import tomllib

import bmesh
import bpy

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from ezfs_blender import description as desc  # noqa: E402


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="build_model", description=__doc__.split("\n")[0])
    parser.add_argument("--model", required=True, help="Python file defining build(airframe)")
    parser.add_argument("--airframe", required=True, help="TOML file passed to build()")
    parser.add_argument("--out", required=True, help="glTF binary to write")
    parser.add_argument("--smooth-angle", type=float, default=35.0, help="edges sharper than this many degrees stay sharp")
    return parser.parse_args(argv)


def load_build(path):
    sys.path.insert(0, os.path.dirname(os.path.abspath(path)))
    spec = importlib.util.spec_from_file_location("aircraft_model", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.build


def make_material(name, spec):
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    # Every piece is a closed shape seen from outside, so its materials are
    # single sided; the exporter writes `doubleSided` otherwise.
    material.use_backface_culling = True
    shader = material.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*spec["color"], 1.0)
    shader.inputs["Metallic"].default_value = spec["metallic"]
    shader.inputs["Roughness"].default_value = spec["roughness"]
    return material


def make_mesh(part, pivot, unit_scale, materials, smooth_angle):
    """One Blender mesh for a part: vertices relative to its pivot, one slot per material."""
    mesh = bpy.data.meshes.new(part["name"])
    slots = []
    bm = bmesh.new()
    custom_normals = {}
    for piece in part["meshes"]:
        names = desc.face_materials(piece)
        for name in names:
            if name not in slots:
                slots.append(name)
        verts = [
            bm.verts.new(desc.scaled(desc.to_blender_axes(tuple(a - b for a, b in zip(v, pivot))), unit_scale))
            for v in piece["vertices"]
        ]
        faces = []
        for indices, name in zip(piece["faces"], names):
            face = bm.faces.new([verts[i] for i in indices])
            face.material_index = slots.index(name)
            face.smooth = True
            faces.append(face)
        # Each piece is a closed shape, so its outside is well defined.
        bmesh.ops.recalc_face_normals(bm, faces=faces)
        # Recalculation makes neighbours consistent, but can choose the
        # inward orientation on a sharply tapered solid (the PC-21 tips).
        # Measure this piece alone: disconnected pieces must not cancel
        # one another's signed volumes.
        solid = bmesh.new()
        copied = {v: solid.verts.new(v.co) for v in verts}
        for face in faces:
            solid.faces.new([copied[v] for v in face.verts])
        if solid.calc_volume(signed=True) < 0.0:
            bmesh.ops.reverse_faces(bm, faces=faces)
        solid.free()
        for face, indices, normals in zip(faces, piece["faces"], piece.get("corner_normals", [])):
            if normals is not None:
                # Face orientation may have changed. Associate normals with
                # vertices so the final winding does not change the mapping.
                custom_normals[face] = {
                    verts[index]: desc.to_blender_axes(normal) for index, normal in zip(indices, normals)
                }
    if custom_normals:
        bm.faces.index_update()
        bm.verts.index_update()
        custom_normals = {
            face.index: {vert.index: normal for vert, normal in corners.items()}
            for face, corners in custom_normals.items()
        }
    bm.to_mesh(mesh)
    bm.free()
    for name in slots:
        mesh.materials.append(materials[name])
    mesh.set_sharp_from_angle(angle=math.radians(smooth_angle))
    if custom_normals:
        normals = [(0.0, 0.0, 0.0)] * len(mesh.loops)
        for face_index, corners in custom_normals.items():
            for loop_index in mesh.polygons[face_index].loop_indices:
                normals[loop_index] = corners[mesh.loops[loop_index].vertex_index]
        mesh.normals_split_custom_set(normals)
    return mesh


def build_scene(description, smooth_angle):
    unit_scale = description["unit_scale"]
    materials = {name: make_material(name, spec) for name, spec in description["materials"].items()}
    collection = bpy.context.scene.collection

    root = bpy.data.objects.new(description["name"], None)
    root["aircraft"] = description["metadata"]
    collection.objects.link(root)

    objects, pivots = {None: root}, {None: (0.0, 0.0, 0.0)}
    for part in description["parts"]:
        pivot = tuple(part["pivot"])
        mesh = make_mesh(part, pivot, unit_scale, materials, smooth_angle) if part["meshes"] else None
        obj = bpy.data.objects.new(part["name"], mesh)
        collection.objects.link(obj)
        obj.parent = objects[part["parent"]]
        parent_pivot = pivots[part["parent"]]
        obj.location = desc.scaled(
            desc.to_blender_axes(tuple(a - b for a, b in zip(pivot, parent_pivot))), unit_scale
        )
        if part["articulation"] is not None:
            obj["articulation"] = desc.articulation_extras(part["articulation"], unit_scale)
        if part.get("armament") is not None:
            obj["armament"] = part["armament"]
        if part.get("outside_only"):
            obj["outside_only"] = True
        objects[part["name"]], pivots[part["name"]] = obj, pivot
    return root


def main(argv):
    args = parse_args(argv)
    with open(args.airframe, "rb") as f:
        airframe = tomllib.load(f)
    description = desc.validate(load_build(args.model)(airframe))

    bpy.ops.wm.read_factory_settings(use_empty=True)
    build_scene(description, args.smooth_angle)
    bpy.ops.export_scene.gltf(
        filepath=os.path.abspath(args.out),
        export_format="GLB",
        export_yup=True,
        export_apply=False,
        export_extras=True,
        export_normals=True,
        export_texcoords=False,
        export_materials="EXPORT",
        export_animations=False,
        export_skins=False,
        export_cameras=False,
        export_lights=False,
    )


if __name__ == "__main__":
    main(sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else [])
