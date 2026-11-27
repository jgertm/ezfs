# Blender as a build step

Aircraft models are written in Python and built by Blender, headless, as
ordinary Bazel actions. No `.blend` file is checked in.

    bazelisk build //assets/aircraft/c172sp            # the .glb
    bazelisk build //assets/aircraft/c172sp:c172sp_preview

## The pinned Blender

`pins.bzl` names one Blender release (4.5 LTS) with the SHA-256 of its
archive. The `blender` module extension in `repo.bzl` downloads it into
the `@blender` repository; nothing is taken from the machine.

The official Linux build is linked against a few X11 and OpenGL client
libraries even when it never opens a window, and not every machine has
them (NixOS has none). They are pinned too, as Debian packages from
snapshot.debian.org, unpacked next to Blender and put on
`LD_LIBRARY_PATH` for the action. The only things still taken from the
host are the C library and the dynamic loader.

Only `linux-x86_64` is pinned so far. To add a platform, add its archive
to `BLENDER_ARCHIVES`; to move to another release, change the version and
hashes. Rendering uses Cycles on the CPU, so no GPU is needed.

Each render runs on a fixed number of threads, `RENDER_THREADS` in
`defs.bzl`, and its action declares as many CPUs, so that Bazel runs
only as many renders at once as the machine has room for. The count
does not change the picture: Cycles' samples are seeded per pixel, and
the files are the same byte for byte at any count, because
`render_model.py` turns off Blender's metadata stamps and drops the
render timings Cycles writes into every PNG.

## Rules

`defs.bzl` has two rules; `//assets:aircraft/aircraft.bzl` wraps them in
one macro per aircraft.

| Rule | Does |
|---|---|
| `blender_model` | Runs `build_model.py`: calls `build(airframe)` in a model script and exports the description it returns as a glTF binary |
| `blender_render` | Runs `render_model.py`: reads a `.glb` back, poses it through its articulation records, stands it in its ground attitude (`ground_pitch`) and renders named views to PNG; with `sheet`, also all of them on one picture. `focus` frames the listed nodes instead of the whole model, for a close look at one part |

Both scripts take their arguments after Blender's `--` and parse them
with argparse; run either with `--help` to see them.

## Model descriptions

A model script is a pure function from data to data. It never touches
`bpy`: it returns a description (`flightsim_blender/description.py`
documents the shape) made of named parts, each with a pivot, meshes,
and for a moving part an articulation record. `flightsim_blender/
geometry.py` has the building blocks, also pure: aerofoil sections,
lifting surfaces that can be cut into a fixed part and a control surface
that meet exactly, lofted bodies with rows of points pinned to given
heights, bodies of revolution.

`build_model.py` is the only place a description meets Blender. It makes
one object per part, recomputes normals so that every closed piece faces
outwards, marks sharp edges and exports. Materials are single sided,
which the simulator's renderer relies on.

The output is reproducible: building twice gives the same bytes.
