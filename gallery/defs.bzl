"""The gallery: fixed views of the world, each drawn by a build action.

A scene is a place, a height above the ground and a heading, with the
flight paused there. Drawing one means starting the dev server and the
pinned headless Chrome, loading the page at the scene's address and
taking its picture: slow where Chrome draws on the CPU, so each scene is
its own action. Bazel then draws scenes side by side, and draws again
only those whose inputs changed.

Beside each picture goes a record of what drawing it took, which a test
holds to the gallery's budget: see `gallery/src/lib.rs`.
"""

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_test")
load(":renderer.bzl", "RendererInfo", "by_renderer")

# The size of the gallery's pictures, pixels.
WIDTH = 1280
HEIGHT = 720

def budget(
        triangles,
        draw_calls,
        shadow_triangles,
        shadow_draw_calls,
        memory_mib,
        bytes_written,
        overdraw,
        fragment_operations,
        shader_operations,
        gpu_ms):
    """The most a scene may take, for `gallery`.

    Each limit is on the field of the same name in a scene's record,
    `<scene>.json`, except the last two.

    Args:
      triangles: triangles a frame draws.
      draw_calls: draw calls a frame issues.
      shadow_triangles: of those triangles, the ones drawn into the
        landmarks' shadow maps.
      shadow_draw_calls: of those draw calls, the same.
      memory_mib: render targets and meshes held on the GPU, MiB.
      bytes_written: bytes of render target a frame's passes write.
      overdraw: how many times over the picture is shaded.
      fragment_operations: shader operations a frame runs.
      shader_operations: the size of the largest fragment shader.
      gpu_ms: the GPU time predicted for any device that has a
        benchmark in perf/, ms. 16.6 is a frame at 60 a second.
    """
    return struct(
        triangles = triangles,
        draw_calls = draw_calls,
        shadow_triangles = shadow_triangles,
        shadow_draw_calls = shadow_draw_calls,
        memory_mib = memory_mib,
        bytes_written = bytes_written,
        overdraw = overdraw,
        fragment_operations = fragment_operations,
        shader_operations = shader_operations,
        gpu_ms = gpu_ms,
    )

# When a scene is, unless it says: a spring morning in California, the
# sun in the south-east and 50 degrees up. Every scene is fixed in time,
# so that it draws the same picture whenever it is drawn.
DATE = "2026-04-20"
TIME = "17:30"

def scene(name, title, about, camera, lat = None, lon = None, agl = None, heading = None, pitch = None, date = DATE, time = TIME, aircraft = None, wind = None, visibility = None, aerosol = None, haze_height = None):
    """Describes a scene, for `gallery`.

    Args:
      name: the picture's file name, without `.png`.
      title: what the scene is called on the gallery page.
      about: what the scene is there to show.
      camera: "chase" or "cockpit".
      lat: latitude, degrees. Without lat and lon, the default start.
      lon: longitude, degrees.
      agl: height above the ground, m.
      heading: true heading, degrees.
      pitch: pitch, degrees up: from the cockpit, where the camera looks.
      date: the date, UTC, as 2026-06-21.
      time: the time of day, UTC, as 05:42.
      aircraft: the aircraft's id in assets/aircraft.json. Without it,
        the first there.
      wind: where the wind blows from, degrees true, and its speed, kt,
        as "270,15". Calm without it.
      visibility: the visibility at sea level, km. 32 without it.
      aerosol: what the haze is, an OPAC type as app/src/start.rs names
        them. Continental average without it.
      haze_height: the haze's scale height, m. 1200 without it.
    """
    return struct(
        name = name,
        title = title,
        about = about,
        camera = camera,
        lat = lat,
        lon = lon,
        agl = agl,
        heading = heading,
        pitch = pitch,
        date = date,
        time = time,
        aircraft = aircraft,
        wind = wind,
        visibility = visibility,
        aerosol = aerosol,
        haze_height = haze_height,
    )

# A clip of a scene: how long, s, and how many frames a second.
#
# 60 a second because that is what is flown: shimmer and crawling edges
# are a matter of how far the picture moves between two frames, and at
# 30 a second everything moves twice as far, so thin things would
# shimmer in the clip that hold still in flight, or the other way round.
# 3 seconds because a clip is paid for by the frame, in the encoder's
# time on the rented GPU's machine and in bytes brought back from it:
# 180 frames show every fault that repeats, and 180 m of flight is far
# enough for a level of detail to change somewhere in most scenes.
CLIP_SECONDS = 3
CLIP_RATE = 60

# How fast a scene that stands on the ground rolls in its clip, m/s:
# 39 kt, a light single half-way through its take-off roll. A scene in
# the air flies at the page's own speed for a start in the air.
CLIP_ROLL = 20

# The values of --//gallery:own_aircraft: see `own_aircraft_flag`.
OWN_AIRCRAFT = ["drawn", "hidden"]

OwnAircraftInfo = provider(
    doc = "What --//gallery:own_aircraft says.",
    fields = {
        "hidden": "whether the scenes seen from the cockpit are drawn without the aircraft",
        "suffix": "what a clip's file names carry for it, so that the clips of both stay side by side: '' or '.no-aircraft'",
    },
)

def _own_aircraft_impl(ctx):
    value = ctx.build_setting_value
    if value not in OWN_AIRCRAFT:
        fail("--//gallery:own_aircraft=%s: one of %s" % (value, ", ".join(OWN_AIRCRAFT)))
    hidden = value == "hidden"
    return OwnAircraftInfo(hidden = hidden, suffix = ".no-aircraft" if hidden else "")

own_aircraft_flag = rule(
    implementation = _own_aircraft_impl,
    build_setting = config.string(flag = True),
    doc = """The build setting --//gallery:own_aircraft (--own_aircraft).

    `drawn`, the default, draws every scene as the page shows it.
    `hidden` draws the scenes seen from the cockpit without the aircraft
    flown (the page's `hide-aircraft`): no nose and propeller across the
    thing the scene is about, and no shadow of them. A scene seen from
    the chase camera keeps its aircraft, which is its subject. The
    references, the tests and `:accept` are for `drawn` only.""",
)

def _in_mode(query, own_aircraft):
    """A scene's query as --//gallery:own_aircraft has it drawn."""
    if own_aircraft.hidden and "camera=cockpit" in query.split("&"):
        return query + "&hide-aircraft"
    return query

_SCENE_KEYS = ["lat", "lon", "agl", "heading", "pitch", "date", "time", "aircraft", "wind", "visibility", "aerosol", "haze_height"]

def _place(s):
    """The part of a scene's query that says where, when and in what."""
    query = "&camera=" + s.camera
    for key in _SCENE_KEYS:
        value = getattr(s, key)
        if value != None:
            query += "&%s=%s" % (key.replace("_", "-"), value)
    return query

def _clip_query(s):
    """The page's query string for a scene's clip: see app/src/start.rs.

    The scene as its still has it, but in motion: carried straight on
    from where the still stands, at the still's attitude, a sixtieth of
    a second to a frame, with the exposure the first frame settles at.
    Nothing here is per scene: what stands on the ground rolls, what is
    in the air flies.
    """
    query = "?bare&still&driven&carried&hold-exposure&stepped=%d" % CLIP_RATE + _place(s)
    if not s.agl:
        query += "&speed=%d" % CLIP_ROLL
    return query

def _query(s):
    """The page's query string for a scene: see app/src/start.rs."""
    query = "?paused&bare&still&overdraw&camera=" + s.camera
    for key in ["lat", "lon", "agl", "heading", "pitch", "date", "time", "aircraft", "wind", "visibility", "aerosol", "haze_height"]:
        value = getattr(s, key)
        if value != None:
            query += "&%s=%s" % (key.replace("_", "-"), value)
    return query

def _picture_impl(ctx):
    png, counts = ctx.outputs.png, ctx.outputs.counts
    server = ctx.attr._server[DefaultInfo].files_to_run
    renderer = ctx.attr._renderer[RendererInfo]
    args = ctx.actions.args()
    args.add("--server", server.executable)
    args.add("--query", _in_mode(ctx.attr.query, ctx.attr._own_aircraft[OwnAircraftInfo]))
    args.add("--renderer", renderer.name)
    args.add("--width", WIDTH)
    args.add("--height", HEIGHT)
    args.add("--out", png)
    args.add("--counts", counts)
    ctx.actions.run(
        executable = ctx.executable._draw,
        arguments = [args],
        # The server comes with the site it serves among its runfiles.
        tools = [server],
        outputs = [png, counts],
        # Each renderer has its own mnemonic, which .bazelrc gives its
        # own strategy: GallerySceneSoftware runs here, sandboxed, and
        # GallerySceneGpu only on the GPU worker. The renderer is on the
        # command line, so the two are different actions and never
        # stand in for each other in a cache.
        mnemonic = renderer.mnemonic,
        progress_message = "Drawing %{label} (" + renderer.name + ")",
        # Chrome talks to the server over the loopback interface.
        execution_requirements = {"requires-network": "1"},
        # Chrome's software rasteriser uses several cores at once. A
        # remote action takes nothing here.
        resource_set = _resources if renderer.name == "software" else None,
    )
    return [DefaultInfo(files = depset([png, counts]))]

# What is held to the references: the gpu renderer, with the aircraft drawn.
_REFERENCES_ONLY = select({
    "//gallery:references_kept": [],
    "//conditions:default": ["@platforms//:incompatible"],
})

def _resources(_os, _inputs):
    return {"cpu": 4, "memory": 4096}

_picture = rule(
    implementation = _picture_impl,
    doc = "Draws a scene: its picture, and the counts of what drawing it took.",
    attrs = {
        "png": attr.output(mandatory = True),
        "counts": attr.output(mandatory = True),
        "query": attr.string(mandatory = True),
        "_draw": attr.label(default = "//gallery:draw", executable = True, cfg = "exec"),
        "_own_aircraft": attr.label(default = "//gallery:own_aircraft"),
        "_renderer": attr.label(default = "//gallery:renderer"),
        # The server and the site `bazel run //server` serves, with the
        # terrain in packs: a hundred input files rather than 56,000.
        "_server": attr.label(default = "//server:packed", executable = True, cfg = "target"),
    },
)

# How a clip is encoded, by the encoder of the Chrome that draws it
# (WebCodecs; gallery/src/film.js): VP9, profile 0, at quantiser 0,
# which is lossless, in a WebM file. It is the one encoding that Chrome
# offers which loses nothing of what the encoder is given, and it plays
# both in Chromium and in Safari. README, "Clips", has what there was to
# choose from, what was measured, and what 4:2:0 costs.
#
# `realtime` is the encoder's own word for not looking ahead over
# frames to come; it does not wait for a clock, and at quantiser 0
# looking ahead could only make the file smaller, not better.
CLIP_CODEC = "vp09.00.40.08"
CLIP_CONTAINER = "V_VP9"
CLIP_QUANTIZER = 0
CLIP_LATENCY = "realtime"

def _clip_impl(ctx):
    own_aircraft = ctx.attr._own_aircraft[OwnAircraftInfo]
    stem = "%s%s.clip" % (ctx.attr.scene, own_aircraft.suffix)
    video = ctx.actions.declare_file(stem + ".webm")
    record = ctx.actions.declare_file(stem + ".json")
    server = ctx.attr._server[DefaultInfo].files_to_run
    renderer = ctx.attr._renderer[RendererInfo]
    args = ctx.actions.args()
    args.add("--server", server.executable)
    args.add("--query", _in_mode(ctx.attr.query, own_aircraft))
    args.add("--renderer", renderer.name)
    args.add("--width", WIDTH)
    args.add("--height", HEIGHT)
    args.add("--frames", CLIP_SECONDS * CLIP_RATE)
    args.add("--rate", CLIP_RATE)
    args.add("--codec", CLIP_CODEC)
    args.add("--container", CLIP_CONTAINER)
    args.add("--quantizer", CLIP_QUANTIZER)
    args.add("--latency", CLIP_LATENCY)
    args.add("--video", video)
    args.add("--record", record)
    ctx.actions.run(
        executable = ctx.executable._film,
        arguments = [args],
        tools = [server],
        outputs = [video, record],
        # The mnemonic of the stills, and so their strategy: under the
        # gpu renderer a clip is filmed on the GPU worker, by the page,
        # the server and the Chrome that draw the stills there, and
        # nothing else goes there for it: Chrome encodes.
        mnemonic = renderer.mnemonic,
        progress_message = "Filming %{label} (" + renderer.name + ")",
        execution_requirements = {"requires-network": "1"},
        resource_set = _resources if renderer.name == "software" else None,
    )
    return [DefaultInfo(files = depset([video, record]))]

_clip = rule(
    implementation = _clip_impl,
    doc = """Films a scene in motion: its clip, `<scene>.clip.webm`, and the record of how much it changes from frame to frame, `<scene>.clip.json` (`gallery::Temporal`).

    Under --//gallery:own_aircraft=hidden both are `<scene>.no-aircraft.clip.*`.

    One action, the same kind as a still's. The page that draws the
    frames encodes them and makes the file: no frame leaves the browser
    and there is no other encoder.""",
    attrs = {
        "scene": attr.string(mandatory = True),
        "query": attr.string(mandatory = True),
        "_film": attr.label(default = "//gallery:film", executable = True, cfg = "exec"),
        "_own_aircraft": attr.label(default = "//gallery:own_aircraft"),
        "_renderer": attr.label(default = "//gallery:renderer"),
        "_server": attr.label(default = "//server:packed", executable = True, cfg = "target"),
    },
)

def _record_impl(ctx):
    args = ctx.actions.args()
    args.add("--counts", ctx.file.counts)
    args.add_all(ctx.files.perf, before_each = "--perf")
    args.add("--out", ctx.outputs.out)
    ctx.actions.run(
        executable = ctx.executable._record,
        arguments = [args],
        inputs = [ctx.file.counts] + ctx.files.perf,
        outputs = [ctx.outputs.out],
        mnemonic = "GalleryRecord",
        progress_message = "Recording %{label}",
    )
    return [DefaultInfo(files = depset([ctx.outputs.out]))]

_record = rule(
    implementation = _record_impl,
    doc = "Writes a scene's record: its counts, and what they come to on each benchmarked device.",
    attrs = {
        "counts": attr.label(mandatory = True, allow_single_file = True),
        "out": attr.output(mandatory = True),
        # The benchmarks there are. A new one changes the records
        # without anything being drawn again.
        "perf": attr.label(default = "//perf:measurements"),
        "_record": attr.label(default = "//gallery:record", executable = True, cfg = "exec"),
    },
)

def _scenes_impl(ctx):
    out = ctx.actions.declare_file("scenes.json")
    scenes = [
        {"name": name, "title": title, "query": query}
        for name, title, query in zip(ctx.attr.names, ctx.attr.titles, ctx.attr.queries)
    ]
    ctx.actions.write(out, json.encode_indent({"width": WIDTH, "height": HEIGHT, "scenes": scenes}) + "\n")
    return [DefaultInfo(files = depset([out]))]

_scenes = rule(
    implementation = _scenes_impl,
    doc = """Lists the scenes for the benchmark page, web/bench.html, as scenes.json:

    {"width": 1280, "height": 720,              the size of the pictures
     "scenes": [{"name": "kpao-runway",         as in gallery/BUILD.bazel
                 "title": "...",
                 "query": "?paused&..."}]}      the page's query string
    """,
    attrs = {
        "names": attr.string_list(mandatory = True),
        "titles": attr.string_list(mandatory = True),
        "queries": attr.string_list(mandatory = True),
    },
)

def _escape(text):
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")

_PAGE = """<!doctype html>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>flightsim gallery</title>
<style>
  body { margin: 0 auto; padding: 24px 16px; max-width: 1280px; background: #14181d; color: #dfe5ea; font: 15px/1.5 system-ui, sans-serif; }
  figure { margin: 0 0 40px; }
  img { display: block; width: 100%; height: auto; border-radius: 4px; }
  figcaption { margin-top: 8px; color: #aab4be; }
  figcaption b { color: #fff; }
  code { color: #7d8a96; }
</style>
<h1>flightsim gallery</h1>
<p>The scenes of <code>gallery/BUILD.bazel</code>, as accepted with <code>bazelisk run //gallery:accept</code>.</p>
"""

_FIGURE = """<figure id="{name}">
  <a href="{name}.png"><img src="{name}.png" width="1280" height="720" alt="{title}" loading="lazy"></a>
  <figcaption><b>{title}</b> &nbsp;<code>{name}</code><br>{about}</figcaption>
</figure>
"""

def _index_impl(ctx):
    out = ctx.actions.declare_file("index.html")
    figures = [
        _FIGURE.format(name = _escape(name), title = _escape(title), about = _escape(about))
        for name, title, about in zip(ctx.attr.names, ctx.attr.titles, ctx.attr.abouts)
    ]
    ctx.actions.write(out, _PAGE + "".join(figures))
    return [DefaultInfo(files = depset([out]))]

_index = rule(
    implementation = _index_impl,
    doc = "A page showing every scene's picture, to sit beside them.",
    attrs = {
        "names": attr.string_list(mandatory = True),
        "titles": attr.string_list(mandatory = True),
        "abouts": attr.string_list(mandatory = True),
    },
)

def gallery(name, scenes, budget):
    """Declares the gallery.

    For each scene `s`: `:s` draws it (`s.png`) with the renderer of
    `--//gallery:renderer` and records what that took (`s.json`), and
    `:s_test` fails when the picture no longer matches that renderer's
    reference, `reference/<renderer>/s.png`, or the record is over
    `budget`. `:accept` copies what was drawn into the
    renderer's references, with a page to look at it all, and `:compare`
    puts what has changed beside its reference. `:<name>_scenes` lists
    the scenes for the benchmark page.

    `:s.clip` films the scene in motion, to look at (`s.clip.webm`), and
    measures how much it changes from frame to frame (`s.clip.json`);
    `:<name>_clips` is every scene's, and `:clips` builds those asked
    for and says where they are. None of them is built unless asked for.

    Args:
      name: prefix of `<name>_pictures`, a filegroup of every picture,
        every record and the page.
      scenes: `scene(...)` values.
      budget: a `budget(...)` value, which every scene is held to.
    """

    def draw(picture, query):
        _picture(
            name = picture + "_drawn",
            query = query,
            png = picture + ".png",
            counts = picture + ".counts.json",
        )
        _record(
            name = picture + "_record",
            counts = picture + ".counts.json",
            out = picture + ".json",
        )
        native.filegroup(
            name = picture,
            srcs = [picture + ".png", picture + ".json"],
        )

    def check(picture, reference):
        """`reference` is a function of the renderer: the reference
        picture and record, if there are any."""
        rust_test(
            name = picture + "_test",
            size = "small",
            srcs = ["compare_test.rs"],
            crate_name = "compare_test",
            data = [picture + ".png", picture + ".json"] + by_renderer(reference),
            edition = "2024",
            env = by_renderer(lambda renderer: {
                "PICTURE": "$(rootpath %s.png)" % picture,
                "RECORD": "$(rootpath %s.json)" % picture,
                "RENDERER": renderer,
                "REFERENCE": "$(rootpath %s)" % reference(renderer)[0] if reference(renderer) else "",
                "REFERENCE_RECORD": "$(rootpath %s)" % reference(renderer)[1] if len(reference(renderer)) > 1 else "",
                "BUDGET": json.encode(budget),
            }),
            # Only the gpu renderer's references are kept up (CLAUDE.md),
            # so under `software` the comparison is left out of `//...`,
            # as a `manual` test would be. A tag cannot depend on a flag;
            # an incompatible target is what Bazel has for that.
            # Likewise under --//gallery:own_aircraft=hidden, whose
            # pictures are of other scenes than the references.
            target_compatible_with = _REFERENCES_ONLY,
            deps = [
                ":gallery",
                "@crates//:serde_json",
            ],
        )

    def references(name):
        def of(renderer):
            png = "reference/%s/%s.png" % (renderer, name)
            record = "reference/%s/%s.json" % (renderer, name)
            found = native.glob([png, record], allow_empty = True)
            return [png, record] if png in found and record in found else [png] if png in found else []

        return of

    for s in scenes:
        draw(s.name, _query(s))
        check(s.name, references(s.name))

        # The scene in motion, to look at. Built only when asked for:
        # `manual` keeps it out of //... and out of every test.
        _clip(
            name = s.name + ".clip",
            scene = s.name,
            query = _clip_query(s),
            tags = ["manual"],
        )

    native.filegroup(
        name = name + "_clips",
        srcs = [s.name + ".clip" for s in scenes],
        tags = ["manual"],
    )
    rust_binary(
        name = "clips",
        srcs = ["src/clips.rs"],
        args = by_renderer(lambda renderer: ["--renderer", renderer]) + select({
            "//gallery:own_aircraft_" + value: ["--own-aircraft", value]
            for value in OWN_AIRCRAFT
        }) + ["--all", "//gallery:%s_clips" % name] + ["--scene=" + s.name for s in scenes],
        edition = "2024",
        deps = [
            ":gallery",
            "@crates//:clap",
            "@crates//:serde_json",
        ],
    )

    _index(
        name = name + "_index",
        names = [s.name for s in scenes],
        titles = [s.title for s in scenes],
        abouts = [s.about for s in scenes],
    )
    native.filegroup(
        name = name + "_pictures",
        srcs = [":" + s.name for s in scenes] + [":" + name + "_index"],
    )
    _scenes(
        name = name + "_scenes",
        names = [s.name for s in scenes],
        titles = [s.title for s in scenes],
        queries = [_query(s) for s in scenes],
        visibility = ["//visibility:public"],
    )
    rust_binary(
        name = "accept",
        srcs = ["src/accept.rs"],
        args = by_renderer(lambda renderer: ["--renderer", renderer, "$(rootpaths :%s_pictures)" % name]),
        data = [":%s_pictures" % name],
        edition = "2024",
        # The references are of the scenes with the aircraft drawn, and
        # so are the counts in their records: neither is accepted from
        # --//gallery:own_aircraft=hidden.
        target_compatible_with = select({
            "//gallery:own_aircraft_drawn": [],
            "//conditions:default": ["@platforms//:incompatible"],
        }),
        deps = [
            ":gallery",
            "@crates//:clap",
            "@crates//:serde_json",
        ],
    )
    rust_binary(
        name = "compare",
        srcs = ["src/compare.rs"],
        args = by_renderer(lambda renderer: ["--renderer", renderer, "$(rootpaths :%s_pictures)" % name]),
        data = [":%s_pictures" % name],
        edition = "2024",
        deps = [
            ":gallery",
            "@crates//:clap",
        ],
    )
