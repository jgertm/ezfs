# Build aircraft with Blender

1. Build the aircraft model.

   ```sh
   bazelisk build //assets/aircraft/c172sp
   ```

2. Build the preview images.

   ```sh
   bazelisk build //assets/aircraft/c172sp:c172sp_preview_deflected
   ```

## Input and output

An aircraft script implements `build(airframe)`. It returns named parts, pivots, meshes, and articulation records.
Keep model scripts independent of `bpy`. See the [description format](ezfs_blender/description.py) and [geometry functions](ezfs_blender/geometry.py).
Transport aircraft share the [transport parts](ezfs_blender/transport.py): the fuselage, the flight deck, the wing, the tail, the fan, and the gear.

The `blender_model` rule calls the script and exports a binary glTF file.
The exporter sets outward normals and single-sided materials.
The `blender_render` rule poses the model and writes named views as PNG files.
Use `focus` for a close view of selected nodes. Use `sheet` for a single image of all views.

## Build environment

The [pins](pins.bzl) identify the Blender archives for Linux x86-64 and for a Mac with Apple silicon.
They also identify the libraries that Linux needs.
The action uses the host C library and dynamic loader. Cycles renders on the CPU.
The [rules](defs.bzl) declare the number of CPUs for each render.
The image writer removes timing metadata so repeated builds give identical bytes.

Add a platform archive to `BLENDER_ARCHIVES` to support another host.
Update the version and checksums together for a release change.
