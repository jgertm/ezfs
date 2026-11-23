import bpy, sys, argparse
p = argparse.ArgumentParser(); p.add_argument("--model"); p.add_argument("--airframe"); p.add_argument("--out")
a = p.parse_args(sys.argv[sys.argv.index("--") + 1:])
bpy.ops.mesh.primitive_cube_add()
bpy.ops.export_scene.gltf(filepath=a.out, export_format="GLB")
