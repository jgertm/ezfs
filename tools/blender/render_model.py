"""Render views of a built model. Runs inside Blender.

    blender --background --python render_model.py -- \
        --model model.glb --view side=side.png --view quarter=quarter.png \
        --pose flap=1 --pose elevator=-1

The model is read back from the glTF file and posed through the
articulation records in it, the way a renderer would, so the pictures
show what the file holds. It stands in its ground attitude: the root
record's `ground_pitch` turns it nose up (or down) so the ground under
its wheels is level. `--sheet` also lays the views out in one picture,
two to a row, in the order given.
"""

import argparse
import math
import os
import sys

import bpy
from mathutils import Matrix, Quaternion, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from ezfs_blender import description as desc  # noqa: E402

# View name -> (direction the camera looks, image up, orthographic).
# Blender axes: x right, y forward, z up. Side, top and front match the
# layout of a manufacturer's three-view.
VIEWS = {
    "side": ((1, 0, 0), (0, 0, 1), True),
    "top": ((0, 0, -1), (0, -1, 0), True),
    "front": ((0, -1, 0), (0, 0, 1), True),
    "below": ((0, 0, 1), (0, -1, 0), True),
    "quarter": ((0.62, -0.68, -0.38), (0, 0, 1), False),
    "rear_quarter": ((0.55, 0.75, -0.36), (0, 0, 1), False),
}


def key_value(text):
    key, sep, value = text.partition("=")
    if not sep:
        raise argparse.ArgumentTypeError("expected NAME=VALUE, got {!r}".format(text))
    return key, value


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="render_model", description=__doc__.split("\n")[0])
    parser.add_argument("--model", required=True, help="glTF binary to render")
    parser.add_argument("--view", action="append", type=key_value, required=True, metavar="NAME=PNG",
                        help="one of {} and where to write it".format(", ".join(VIEWS)))
    parser.add_argument("--pose", action="append", type=key_value, default=[], metavar="CONTROL=VALUE",
                        help="control position, -1 to 1")
    parser.add_argument("--focus", action="append", default=[], metavar="NODE",
                        help="frame only this node and its children (repeatable); default is the whole model")
    parser.add_argument("--width", type=int, default=1280)
    parser.add_argument("--height", type=int, default=800)
    parser.add_argument("--samples", type=int, default=24)
    parser.add_argument("--threads", type=int, required=True,
                        help="CPU threads Cycles renders with; the Bazel rule declares as many CPUs for the action")
    parser.add_argument("--format", choices=["png", "webp"], default="png",
                        help="how to write the views: PNG, lossless, or WebP, lossy, for pictures a page shows")
    parser.add_argument("--quality", type=int, default=80, help="WebP's quality, 0 to 100")
    parser.add_argument("--sheet", metavar="PNG", help="also write all views in one picture, two to a row")
    args = parser.parse_args(argv)
    for name, _ in args.view:
        if name not in VIEWS:
            parser.error("unknown view {!r}".format(name))
    return args


def plain(value):
    """Blender custom properties as plain Python data."""
    if hasattr(value, "to_dict"):
        return value.to_dict()
    if hasattr(value, "to_list"):
        return value.to_list()
    return value


def apply_pose(pose):
    for obj in bpy.data.objects:
        if "articulation" not in obj:
            continue
        extras = plain(obj["articulation"])
        if extras["control"] not in pose:
            continue
        amount = desc.position(extras, pose[extras["control"]])
        axis = Vector(desc.gltf_to_blender_axes(extras["axis"]))
        if extras["kind"] == "slide":
            obj.location = obj.location + axis * amount
        else:
            obj.rotation_mode = "QUATERNION"
            obj.rotation_quaternion = Quaternion(axis, amount) @ obj.rotation_quaternion


def drop_armaments():
    """Leaves the usual armament's part of those the aircraft can carry, as its root names it."""
    usual = {plain(obj["aircraft"]).get("armament") for obj in bpy.data.objects if "aircraft" in obj}
    for obj in [obj for obj in bpy.data.objects if obj.get("armament", next(iter(usual), None)) not in usual]:
        bpy.data.objects.remove(obj)


def bounds(focus=()):
    """Box around the meshes, or around the nodes named in `focus` and their children."""
    bpy.context.view_layer.update()
    missing = [name for name in focus if name not in bpy.data.objects]
    if missing:
        raise SystemExit("no such node to focus on: {}".format(", ".join(missing)))
    chosen = {o for name in focus for o in [bpy.data.objects[name], *bpy.data.objects[name].children_recursive]}
    points = [
        obj.matrix_world @ Vector(corner)
        for obj in bpy.data.objects if obj.type == "MESH" and (not focus or obj in chosen)
        for corner in obj.bound_box
    ]
    low = Vector(min(p[i] for p in points) for i in range(3))
    high = Vector(max(p[i] for p in points) for i in range(3))
    return low, high


def look(direction, up):
    """Camera orientation looking along `direction` with `up` towards the top of the image."""
    forward = Vector(direction).normalized()
    right = forward.cross(Vector(up)).normalized()
    true_up = right.cross(forward)
    return Matrix((right, true_up, -forward)).transposed().to_quaternion()


def place_camera(camera, view, low, high, aspect):
    direction, up, orthographic = VIEWS[view]
    centre, size = (low + high) / 2, high - low
    rotation = look(direction, up)
    camera.rotation_mode = "QUATERNION"
    camera.rotation_quaternion = rotation
    right, top = rotation @ Vector((1, 0, 0)), rotation @ Vector((0, 1, 0))
    corners = [Vector((x, y, z)) - centre for x in (low.x, high.x) for y in (low.y, high.y) for z in (low.z, high.z)]
    width = 2 * max(abs(c.dot(right)) for c in corners)
    height = 2 * max(abs(c.dot(top)) for c in corners)
    distance = size.length * 2.0
    if orthographic:
        camera.data.type = "ORTHO"
        camera.data.ortho_scale = 1.06 * max(width, height * aspect)
    else:
        camera.data.type = "PERSP"
        camera.data.lens = 85
        fov = 2 * math.atan(camera.data.sensor_width / 2 / camera.data.lens)
        distance = 0.8 * max(width, height * aspect) / 2 / math.tan(fov / 2)
    camera.data.clip_end = distance * 4
    camera.location = centre - Vector(direction).normalized() * distance


def setup_scene(args, ground_z):
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = args.samples
    scene.cycles.use_denoising = True
    scene.cycles.seed = 0
    # A fixed count, not one per core: Bazel runs several renders at once
    # and accounts for each by the CPUs its action declares.
    scene.render.threads_mode = "FIXED"
    scene.render.threads = args.threads
    # No metadata: Blender would write the date and the render time into
    # every picture, and the same render would never give the same file.
    # Cycles adds its own timings regardless; drop_png_text removes those.
    for name in dir(scene.render):
        if name.startswith("use_stamp"):
            setattr(scene.render, name, False)
    scene.render.resolution_x, scene.render.resolution_y = args.width, args.height
    if args.format == "webp":
        scene.render.image_settings.file_format = "WEBP"
        scene.render.image_settings.color_mode = "RGB"
        scene.render.image_settings.quality = args.quality
    else:
        scene.render.image_settings.file_format = "PNG"
    scene.view_settings.view_transform = "Standard"

    world = bpy.data.worlds.new("sky")
    world.use_nodes = True
    background = world.node_tree.nodes["Background"]
    background.inputs["Color"].default_value = (0.80, 0.86, 0.95, 1.0)
    background.inputs["Strength"].default_value = 0.55
    scene.world = world

    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 1.6
    sun.data.angle = math.radians(3.0)
    sun.rotation_euler = (math.radians(50), math.radians(-12), math.radians(-35))
    scene.collection.objects.link(sun)

    mesh = bpy.data.meshes.new("ground")
    s = 400.0
    mesh.from_pydata([(-s, -s, ground_z), (s, -s, ground_z), (s, s, ground_z), (-s, s, ground_z)], [], [(0, 1, 2, 3)])
    material = bpy.data.materials.new("ground")
    material.use_nodes = True
    material.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.42, 0.44, 0.42, 1.0)
    material.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.9
    mesh.materials.append(material)
    ground = bpy.data.objects.new("ground", mesh)
    scene.collection.objects.link(ground)

    camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    scene.collection.objects.link(camera)
    scene.camera = camera
    return scene, camera, ground


def stand(roots):
    """Turn the model into its ground attitude and return the height of the ground under it.

    The root record gives the ground's height under the model origin,
    `ground_y`, and the attitude the airframe stands at, `ground_pitch`
    (radians, nose up). Pitching the model about the origin by that much
    makes the ground level at `ground_y * cos(pitch)`.
    """
    if not roots:
        return None
    record = plain(roots[0]["aircraft"])
    pitch = record.get("ground_pitch", 0.0)
    roots[0].matrix_world = Matrix.Rotation(pitch, 4, "X") @ roots[0].matrix_world
    return record["ground_y"] * math.cos(pitch)


def drop_png_text(path):
    """Rewrite the PNG at `path` without its text chunks.

    Cycles writes its render and synchronisation times into every PNG it
    saves (`cycles.ViewLayer.render_time` and so on), whatever the stamp
    settings say. Each chunk carries its own CRC, so the others are kept
    byte for byte; the pixels are untouched. PNG's chunk layout:
    https://www.w3.org/TR/png-3/#5Chunk-layout
    """
    with open(path, "rb") as f:
        data = f.read()
    signature = b"\x89PNG\r\n\x1a\n"
    if not data.startswith(signature):
        raise SystemExit("{}: not a PNG".format(path))
    kept, i = [signature], len(signature)
    while i < len(data):
        length = int.from_bytes(data[i:i + 4], "big")
        end = i + 12 + length
        if data[i + 4:i + 8] not in (b"tEXt", b"zTXt", b"iTXt"):
            kept.append(data[i:end])
        i = end
    with open(path, "wb") as f:
        f.write(b"".join(kept))


def write_sheet(paths, out):
    """The pictures at `paths`, two to a row, as one PNG."""
    import numpy as np

    images = [bpy.data.images.load(os.path.abspath(p)) for p in paths]
    width, height = images[0].size
    rows = (len(images) + 1) // 2
    canvas = np.ones((rows * height, 2 * width, 4), dtype=np.float32)
    for i, image in enumerate(images):
        pixels = np.empty(width * height * 4, dtype=np.float32)
        image.pixels.foreach_get(pixels)
        # Blender's pixel rows run bottom to top.
        bottom = (rows - 1 - i // 2) * height
        left = (i % 2) * width
        canvas[bottom:bottom + height, left:left + width] = pixels.reshape(height, width, 4)
    sheet = bpy.data.images.new("sheet", 2 * width, rows * height, alpha=True)
    sheet.pixels.foreach_set(canvas.ravel())
    sheet.filepath_raw = os.path.abspath(out)
    sheet.file_format = "PNG"
    sheet.save()
    drop_png_text(out)


def main(argv):
    args = parse_args(argv)
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=os.path.abspath(args.model))
    drop_armaments()
    apply_pose({name: float(value) for name, value in args.pose})
    ground_z = stand([obj for obj in bpy.data.objects if "aircraft" in obj])
    low, high = bounds(args.focus)
    if ground_z is None:
        ground_z = low.z
    scene, camera, ground = setup_scene(args, ground_z)
    for view, path in args.view:
        # Seen from below, or straight down, the ground would only hide or flatten the picture.
        ground.hide_render = view in ("below", "top")
        place_camera(camera, view, low, high, args.width / args.height)
        scene.render.filepath = os.path.abspath(path)
        bpy.ops.render.render(write_still=True)
        if args.format == "png":
            drop_png_text(path)
    if args.sheet:
        write_sheet([path for _, path in args.view], args.sheet)


if __name__ == "__main__":
    main(sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else [])
