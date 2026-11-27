"""Rules that run the pinned Blender headless on Python scripts.

`blender_model` turns a model description written in Python into a glTF
binary; `blender_render` renders views of a built model to PNG. Both are
ordinary build actions: Blender is a compiler here, and no `.blend` file
is ever checked in. See README.md in this directory.
"""

load("@blender//:info.bzl", "BLENDER_EXECUTABLE", "BLENDER_LIBRARY_DIR")

_BLENDER_ATTRS = {
    "_blender": attr.label(
        default = Label("@blender//:" + BLENDER_EXECUTABLE),
        allow_single_file = True,
        cfg = "exec",
    ),
    "_blender_files": attr.label(
        default = Label("@blender//:files"),
        cfg = "exec",
    ),
    "_library": attr.label(
        default = Label("//tools/blender:library"),
    ),
}

# Threads for each render, and the CPUs its action declares, so that
# Bazel's scheduler counts a render as what it uses: left to itself,
# Cycles starts a thread per core for every render, and a build running
# nine of them on a 40-core machine had nearly 800 threads on it. Measured on
# the 172's `_preview` (five views, 1280 by 800, 24 samples), wall time
# and CPU time: 4 threads 140 s and 530 s, 8 threads 77 s and 560 s,
# 16 threads 46 s and 610 s. Eight keeps nearly all of the work of four
# and halves the wait. The pictures are the same, byte for byte,
# whatever the count (render_model.py).
RENDER_THREADS = 8

def _render_resources(_os, _inputs_size):
    return {"cpu": RENDER_THREADS}

def _run_blender(ctx, script, arguments, inputs, outputs, mnemonic, progress_message, resource_set = None):
    """Runs `script` inside Blender with `arguments` after the `--`."""
    blender = ctx.file._blender
    root = blender.path[:-len(BLENDER_EXECUTABLE)]
    env = {
        # Inputs are read-only; do not try to cache bytecode next to them.
        "PYTHONDONTWRITEBYTECODE": "1",
        # Blender looks for user configuration under $HOME; give it nothing.
        "HOME": ".",
    }
    if BLENDER_LIBRARY_DIR:
        env["LD_LIBRARY_PATH"] = root + BLENDER_LIBRARY_DIR

    args = ctx.actions.args()
    args.add_all([
        "--background",
        "--factory-startup",
        "-noaudio",
        "--python-exit-code",
        "1",
        "--python",
        script,
        "--",
    ])
    ctx.actions.run(
        executable = blender,
        arguments = [args, arguments],
        inputs = depset(
            [script] + inputs,
            transitive = [ctx.attr._blender_files[DefaultInfo].files, ctx.attr._library[DefaultInfo].files],
        ),
        outputs = outputs,
        env = env,
        mnemonic = mnemonic,
        progress_message = progress_message,
        resource_set = resource_set,
    )

def _blender_model_impl(ctx):
    out = ctx.outputs.out
    arguments = ctx.actions.args()
    arguments.add("--model", ctx.file.model)
    arguments.add("--airframe", ctx.file.airframe)
    arguments.add("--out", out)
    _run_blender(
        ctx,
        script = ctx.file._build_model,
        arguments = arguments,
        inputs = [ctx.file.model, ctx.file.airframe] + ctx.files.srcs,
        outputs = [out],
        mnemonic = "BlenderModel",
        progress_message = "Building model %{output}",
    )
    return [DefaultInfo(files = depset([out]))]

blender_model = rule(
    implementation = _blender_model_impl,
    doc = """Builds a glTF binary from a model description.

`model` is a Python file defining `build(airframe) -> dict`, a pure
function from the parsed `airframe` TOML to the plain-data description
documented in tools/blender/README.md. It may import the modules in
`srcs` and the shared `flightsim_blender` library.""",
    attrs = _BLENDER_ATTRS | {
        "model": attr.label(mandatory = True, allow_single_file = [".py"]),
        "airframe": attr.label(mandatory = True, allow_single_file = [".toml"]),
        "srcs": attr.label_list(allow_files = [".py"], doc = "Python modules `model` imports, from its own directory."),
        "out": attr.output(mandatory = True, doc = "The `.glb` to write."),
        "_build_model": attr.label(default = Label("//tools/blender:build_model.py"), allow_single_file = True),
    },
)

def _blender_render_impl(ctx):
    if ctx.attr.sheet and ctx.attr.format != "png":
        fail("a sheet is made of PNGs")
    outs = {view: ctx.actions.declare_file("{}_{}.{}".format(ctx.label.name, view, ctx.attr.format)) for view in ctx.attr.views}
    arguments = ctx.actions.args()
    sheet = []
    if ctx.attr.sheet:
        sheet = [ctx.actions.declare_file(ctx.label.name + ".png")]
        arguments.add("--sheet", sheet[0])
    arguments.add("--model", ctx.file.model)
    arguments.add("--width", ctx.attr.width)
    arguments.add("--height", ctx.attr.height)
    arguments.add("--samples", ctx.attr.samples)
    arguments.add("--format", ctx.attr.format)
    arguments.add("--quality", ctx.attr.quality)
    arguments.add("--threads", RENDER_THREADS)
    arguments.add_all(ctx.attr.focus, before_each = "--focus")
    for name, value in ctx.attr.pose.items():
        arguments.add("--pose", "{}={}".format(name, value))
    for view, out in outs.items():
        arguments.add("--view", "{}={}".format(view, out.path))
    _run_blender(
        ctx,
        script = ctx.file._render_model,
        arguments = arguments,
        inputs = [ctx.file.model],
        outputs = list(outs.values()) + sheet,
        mnemonic = "BlenderRender",
        progress_message = "Rendering %{label}",
        resource_set = _render_resources,
    )
    return [DefaultInfo(files = depset(sheet or outs.values()))]

blender_render = rule(
    implementation = _blender_render_impl,
    doc = """Renders views of a built `.glb` to `<name>_<view>.png` (or `.webp`).

With `sheet`, the views are also laid out two to a row in one picture,
`<name>.png`, which is then the rule's only default output.

The model is read back from the glTF file, so the picture shows what a
loader will get, not what the authoring script meant.""",
    attrs = _BLENDER_ATTRS | {
        "model": attr.label(mandatory = True, allow_single_file = [".glb"]),
        "views": attr.string_list(
            default = ["quarter", "side", "top", "front"],
            doc = "Any of quarter, rear_quarter, side, top, front, below.",
        ),
        "focus": attr.string_list(
            doc = "Node names. The pictures frame these nodes and their children instead of the whole model.",
        ),
        "pose": attr.string_dict(
            doc = "Control name to position in [-1, 1] (0 to 1 for one-sided controls), applied through the articulation data in the file.",
        ),
        "width": attr.int(default = 1280),
        "height": attr.int(default = 800),
        "samples": attr.int(default = 24, doc = "Cycles samples per pixel."),
        "format": attr.string(default = "png", values = ["png", "webp"], doc = "PNG, lossless, for looking at the model; WebP, lossy, for a picture a page shows."),
        "quality": attr.int(default = 80, doc = "WebP's quality, 0 to 100."),
        "sheet": attr.bool(default = False, doc = "Also write the views as one picture, two to a row, in the order given."),
        "_render_model": attr.label(default = Label("//tools/blender:render_model.py"), allow_single_file = True),
    },
)
