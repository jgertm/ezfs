"""The gallery: fixed views of the world, each drawn by a build action.

A scene is a place, a height above the ground and a heading, with the
flight paused there. Drawing one means starting the server and the
pinned headless Chrome, loading the page at the scene's address and
taking its picture. Scenes are drawn a batch to an action, in one
loaded page (`gallery`, below): Bazel draws batches side by side, and
draws again only those with a scene whose inputs changed.

Beside each picture goes a record of what drawing it took, which a test
holds to the gallery's budget and to the record accepted with the
reference: see `gallery/src/lib.rs`.
"""

load("//comparisons:defs.bzl", "picture", "picture_comparison")
load("//tools/rust:defs.bzl", "rust_binary", "rust_test")
load(":browser.bzl", "CHROME_ENV", "chrome_properties")

# The size of the gallery's pictures, pixels.
WIDTH = 1280
HEIGHT = 720

def budget(
        bytes_written,
        overdraw,
        shader_operations,
        march_steps,
        light_steps,
        fragment_work,
        gpu_ms):
    """What every scene is held to, whatever it draws, for `gallery`.

    Each limit is on the field of the same name in a scene's record,
    `<scene>.json`, except the last two. A scene's counts (triangles,
    draws, memory, fragment operations, shadow triangles and draws) are
    held to its accepted record instead (`gallery::GROWTH`), and its
    memory to its device class (`scene(device = ...)`).

    Args:
      bytes_written: bytes of render target a frame's passes write.
      overdraw: how many times over the picture is shaded.
      shader_operations: the size of the largest fragment shader, a
        loop's body once.
      march_steps: the most samples a pixel of the clouds' march may
        take along its ray, on average over the clouds' target.
      light_steps: the same, towards the light.
      fragment_work: the most operations a fragment of any draw runs on
        average, every trip of every loop counted.
      gpu_ms: the GPU time predicted for any device that has a
        benchmark in perf/, ms. 16.6 is a frame at 60 a second.
    """
    return struct(
        bytes_written = bytes_written,
        overdraw = overdraw,
        shader_operations = shader_operations,
        march_steps = march_steps,
        light_steps = light_steps,
        fragment_work = fragment_work,
        gpu_ms = gpu_ms,
    )

# How many scenes are drawn in one action, at most: see `gallery`.
BATCH = 8

# When a scene is, unless it says: a spring morning in California, the
# sun in the south-east and 50 degrees up. Every scene is fixed in time,
# so that it draws the same picture whenever it is drawn.
DATE = "2026-04-20"
TIME = "17:30"

# The comparisons with main that a scene can be in: //comparisons.
COMPARISONS = ["landmarks", "scenes", "weather"]

def scene(name, title, about, camera = "cockpit", lat = None, lon = None, agl = None, heading = None, pitch = None, bank = None, sway = None, speed = None, date = DATE, time = TIME, aircraft = None, wind = None, visibility = None, aerosol = None, haze_height = None, draw_aircraft = False, clouds = None, marine = None, turn = None, native = False, rpm = None, device = None, gear = None, chase = None, airport = None, runway = None, fight = None, compared = "scenes"):
    """Describes a scene, for `gallery`.

    Args:
      name: the picture's file name, without `.png`.
      title: what the scene is called on the gallery page.
      about: what the scene is there to show.
      camera: "cockpit" or "chase".
      lat: latitude, degrees. Without lat and lon, the default start.
      lon: longitude, degrees.
      agl: height above the ground, m.
      heading: true heading, degrees.
      pitch: pitch, degrees up: from the cockpit, where the camera looks.
      bank: bank, degrees right wing down: from the cockpit, the view
        rolls with it.
      sway: how fast the clip pitches up and banks right, degrees a
        second, as "6.67,20": for a clip of the view pitched and rolled.
        Steady without it. The still does not sway.
      speed: how fast the clip flies, m/s: for a clip that must cover
        more ground in its three seconds. The page's own without it.
      date: the date, UTC, as 2026-06-21.
      time: the time of day, UTC, as 05:42.
      aircraft: the aircraft's id in assets/aircraft/aircraft.json. Without it,
        the first there.
      wind: where the wind blows from, degrees true, and its speed, kt,
        as "270,15". Calm without it.
      visibility: the visibility at sea level, km. 32 without it.
      aerosol: what the haze is, an OPAC type as app/src/start.rs names
        them. Continental average without it.
      haze_height: the haze's scale height, m. 1200 without it.
      draw_aircraft: whether the aircraft flown is drawn. A scene is of
        the world unless it says otherwise, and the aircraft is left out
        of it (the page's `hide-aircraft`): no nose and propeller across
        the middle from the cockpit, no aircraft in front of the chase
        camera, and no shadow of either. True for a scene that is about
        the aircraft itself.
      clouds: layers of cloud as a METAR's groups, heights in hundreds
        of feet above sea level, `+` between them, as
        "SCT035CU+BKN080SC/095". None without it.
      marine: the marine layer: "summer", or its inversion and the
        thickness of its deck, m, as "427,300". None without it.
      native: drawn at the user's canvas (`NATIVE_WIDTH` by
        `NATIVE_HEIGHT`) rather than the gallery's, its reference too, and
        held to `gallery`'s `native_budget`: for what only that many
        pixels show, as a small runway's lights from 5 km.
      turn: how fast the clip turns, degrees a second to the right,
        about the vertical, the view with it: for a clip of the camera
        turning. Straight on without it. The still does not turn.
      device: the smallest device class the scene is made for, by its
        name in `render::memory::TARGETS`: its GPU memory is the most the
        scene may hold. "steam-deck" without it, "mac" for a `native`
        scene.
      rpm: the propeller's speed, rev/min, and in the clip how fast it
        grows, as the page's `rpm` takes them ("1995", "1,2.5"): for a
        scene of the propeller at a speed, or spooling up. The flight's
        own (idle on the ground, governed in the air) without it.
      gear: "up" for a scene in the air with the gear retracted. Down
        without it.
      chase: the chase camera's place, as "yaw,pitch" or
        "yaw,pitch,distance,lens" (the page's `chase`), with "fit" as the
        distance to fill the picture. Straight behind without it.
      airport: the airport, by its identifier, with `runway`. For a round
        of Air Combat, which starts over it: no lat and lon then.
      runway: the runway's end.
      fight: a round of Air Combat after this many seconds straight on
        with the guns firing (the page's `fight`). No round without it.
      compared: which comparison with main has the scene, a key of
        `COMPARISONS`: "landmarks" for a scene about a landmark, "weather"
        for one about the weather.
    """
    if compared not in COMPARISONS:
        fail("%s: compared = %s: one of %s" % (name, compared, COMPARISONS))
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
        bank = bank,
        sway = sway,
        speed = speed,
        date = date,
        time = time,
        aircraft = aircraft,
        wind = wind,
        visibility = visibility,
        aerosol = aerosol,
        haze_height = haze_height,
        draw_aircraft = draw_aircraft,
        clouds = clouds,
        marine = marine,
        turn = turn,
        native = native,
        rpm = rpm,
        device = device or ("mac" if native else "steam-deck"),
        gear = gear,
        chase = chase,
        airport = airport,
        runway = runway,
        fight = fight,
        compared = compared,
    )

# A clip of a scene: how long, s, and how many frames a second.
#
# 60 a second because that is what is flown: shimmer and crawling edges
# are a matter of how far the picture moves between two frames, and at
# 30 a second everything moves twice as far, so thin things would
# shimmer in the clip that hold still in flight, or the other way round.
# 3 seconds because a clip is paid for by the frame, in drawing and
# encoding it:
# 180 frames show every fault that repeats, and 180 m of flight is far
# enough for a level of detail to change somewhere in most scenes.
CLIP_SECONDS = 3
CLIP_RATE = 60

# How fast a scene that stands on the ground rolls in its clip, m/s:
# 39 kt, a light single half-way through its take-off roll. A scene in
# the air flies at the page's own speed for a start in the air.
CLIP_ROLL = 20

_SCENE_KEYS = ["lat", "lon", "agl", "heading", "pitch", "bank", "speed", "date", "time", "aircraft", "wind", "visibility", "aerosol", "haze_height", "clouds", "marine", "rpm", "gear", "chase", "airport", "runway"]

def _place(s):
    """The part of a scene's query that says where, when and in what."""
    query = "&camera=" + s.camera
    for key in _SCENE_KEYS:
        value = getattr(s, key)
        if value != None:
            query += "&%s=%s" % (key.replace("_", "-"), value)
    if s.fight != None:
        query += "&mode=combat&fight=%s" % s.fight
    if not s.draw_aircraft:
        query += "&hide-aircraft"
    return query

def _clip_query(s):
    """The page's query string for a scene's clip: see app/src/start.rs.

    The scene as its still has it, but in motion: carried straight on
    from where the still stands, at the still's attitude, a sixtieth of
    a second to a frame, with the exposure the first frame settles at.
    What stands on the ground rolls, what is in the air flies, and a
    scene with a turn turns.
    """
    query = "?bare&still&driven&carried&hold-exposure&stepped=%d" % CLIP_RATE + _place(s)
    if not s.agl:
        query += "&speed=%d" % CLIP_ROLL
    if s.turn:
        query += "&turn=%s" % s.turn
    if s.sway:
        query += "&sway=%s" % s.sway
    return query

def _query(s):
    """The page's query string for a scene: see app/src/start.rs."""
    return "?paused&bare&still&overdraw" + _place(s)

def _drawn(s, added = ""):
    """A scene as a picture of a comparison: `added` is more of its query."""
    return picture(
        query = "?paused&bare&still" + _place(s) + added,
        # The page's default aircraft, if it is in the picture.
        aircraft = s.aircraft or ("c172sp" if s.draw_aircraft else None),
        width = NATIVE_WIDTH if s.native else WIDTH,
        height = NATIVE_HEIGHT if s.native else HEIGHT,
    )

# The views of a drawing, and the underside: the chase camera's yaw and pitch, degrees.
# With no pitch the camera is 15.3 degrees above the aircraft
# (`CHASE_ABOVE`, app/src/scene.rs).
_VIEWS = {
    "side": "90,-15.3",
    "top": "0,74.7",
    "front": "180,-15.3",
    "quarter": "140,0",
    "below": "0,-105.3",
}

# The aircraft fills the picture, through a long lens from far back.
_VIEWS_LENS = ",fit,17"

def aircraft_comparison(name, aircraft, model, **kwargs):
    """The model of an aircraft and the same views of each: what aircraft_model compares.

    Args:
      name: the comparison's name.
      aircraft: the aircraft's id.
      model: its glTF file.
      **kwargs: as `picture_comparison` has them.
    """
    def view(name, camera, added = "", **place):
        return _drawn(scene(name = name, title = name, about = "", camera = camera, aircraft = aircraft, draw_aircraft = True, **place), added)

    picture_comparison(
        name = name,
        files = [model],
        pictures = {
            # On Palo Alto's runway 31, where a flight starts.
            "chase": view("chase", "chase"),
            "cockpit_day": view("cockpit_day", "cockpit"),
            "cockpit_night": view("cockpit_night", "cockpit", date = "2026-06-15", time = "07:00"),
            # Over the south bay in a turn, from ahead of the right wing.
            "in_flight": view("in_flight", "chase", lat = 37.47, lon = -122.10, agl = 600, heading = 318, bank = 20, gear = "up", chase = "140,10"),
        } | {
            # In level flight with only sky around and the softboxes of a studio, the propeller stopped and the gear up.
            key: view(key, "chase", "&terrain=sky&lights=off", lat = 37.2, lon = -128, agl = 1000, heading = 318, rpm = 0, gear = "up", chase = camera + _VIEWS_LENS)
            for key, camera in _VIEWS.items()
        },
        **kwargs
    )

def _picture_impl(ctx):
    pngs, counts = ctx.outputs.pngs, ctx.outputs.counts
    server = ctx.attr._server[DefaultInfo].files_to_run
    args = ctx.actions.args()
    args.add("--server", server.executable)
    args.add("--width", ctx.attr.width or WIDTH)
    args.add("--height", ctx.attr.height or HEIGHT)
    for query, png, count in zip(ctx.attr.queries, pngs, counts):
        args.add("--query", query)
        args.add("--out", png)
        args.add("--counts", count)
    ctx.actions.run(
        executable = ctx.executable._draw,
        arguments = [args],
        # The server comes with the site it serves among its runfiles.
        tools = [server],
        outputs = pngs + counts,
        mnemonic = "GalleryScene",
        progress_message = "Drawing %{label}, " + str(len(pngs)) + " scenes",
        # Chrome talks to the server over the loopback interface.
        env = CHROME_ENV,
        execution_requirements = {"requires-network": "1"},
        # Chrome's software rasteriser uses several cores at once.
        resource_set = _resources,
    )
    return [DefaultInfo(files = depset(pngs + counts))]

def _resources(_os, _inputs):
    # A clip of ten frames used 8.4 GB at most, with the files it read.
    return {"cpu": 4, "memory": 8192}

# The same on BuildBuddy.
_CHROME = chrome_properties(4, "8GB")

_draws = rule(
    implementation = _picture_impl,
    doc = """Draws scenes, one after another in one page: each one's picture,
    and the counts of what drawing it took.""",
    attrs = {
        "pngs": attr.output_list(mandatory = True),
        "counts": attr.output_list(mandatory = True),
        "queries": attr.string_list(mandatory = True),
        # The pictures' size, pixels: the gallery's unless given.
        "width": attr.int(default = 0),
        "height": attr.int(default = 0),
        "_draw": attr.label(default = "//gallery:draw", executable = True, cfg = "exec"),
        # The server and the site `bazel run //server` serves, with the
        # terrain in packs: a hundred input files rather than 56,000.
        "_server": attr.label(default = "//server:stage", executable = True, cfg = "target"),
    },
)

def _picture_rule(**kwargs):
    _draws(exec_properties = _CHROME, **kwargs)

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

# The frames of a clip a `held_to_truth` test compares: its first, every second
# and its last.
HELD_FRAMES = [0, 60, 120, 179]

# The frames of a clip that are also written as pictures, by number, 0
# the first: `--//gallery:clip_frames=0,90,179`, which `//gallery:clips
# -- --frames` and `--at` set. None unless asked for.
ClipFramesInfo = provider(doc = "Frames of a clip to write as pictures.", fields = ["frames"])

def _clip_frames_impl(ctx):
    frames = sorted({int(n): None for n in ctx.build_setting_value if n}.keys())
    for n in frames:
        if n < 0:
            fail("negative clip frame %d" % n)
    return [ClipFramesInfo(frames = frames)]

clip_frames_flag = rule(
    implementation = _clip_frames_impl,
    build_setting = config.string_list(flag = True),
)

ClipTiming = provider(fields = ["seconds", "rate"])

def _clip_timing_impl(ctx):
    seconds, rate = [int(n) for n in ctx.build_setting_value.split(",")]
    if seconds < 1 or rate < 10 or rate > 1000:
        fail("clip timing requires positive seconds and 10 to 1000 frames per second")
    return [ClipTiming(seconds = seconds, rate = rate)]

clip_timing_flag = rule(implementation = _clip_timing_impl, build_setting = config.string(flag = True))

def _clip_impl(ctx):
    timing = ctx.attr._timing[ClipTiming]
    count = timing.seconds * timing.rate
    stem = ctx.attr.scene + (ctx.attr.stem or ".clip")
    video = ctx.actions.declare_file(stem + ".webm")
    record = ctx.actions.declare_file(stem + ".json")
    frames = ctx.attr.frames or ctx.attr._frames[ClipFramesInfo].frames
    if frames and max(frames) >= count:
        fail("frame outside clip of %d frames" % count)
    stills = [ctx.actions.declare_file("%s.%s.png" % (stem, ("00" + str(n))[-3:] if n < 1000 else str(n))) for n in frames]
    server = ctx.attr._server[DefaultInfo].files_to_run
    args = ctx.actions.args()
    args.add("--server", server.executable)
    args.add("--query", ctx.attr.query.replace("stepped=%d" % CLIP_RATE, "stepped=%d" % timing.rate))
    args.add("--width", WIDTH)
    args.add("--height", HEIGHT)
    args.add("--frames", count)
    args.add("--rate", timing.rate)
    args.add("--codec", CLIP_CODEC)
    args.add("--container", CLIP_CONTAINER)
    args.add("--quantizer", CLIP_QUANTIZER)
    args.add("--latency", CLIP_LATENCY)
    args.add("--video", video)
    args.add("--record", record)
    for n, still in zip(frames, stills):
        args.add("--still=%d=%s" % (n, still.path))
    ctx.actions.run(
        executable = ctx.executable._film,
        arguments = [args],
        tools = [server],
        outputs = [video, record] + stills,
        mnemonic = "GalleryScene",
        progress_message = "Filming %{label}",
        env = CHROME_ENV,
        execution_requirements = {"requires-network": "1"},
        resource_set = _resources,
    )
    if not stills:
        return [DefaultInfo(files = depset([video, record]))]

    # The frames on one sheet, to look at together.
    sheet = ctx.actions.declare_file(stem + ".frames.png")
    args = ctx.actions.args()
    args.add("--out", sheet)
    args.add_all(stills)
    ctx.actions.run(
        executable = ctx.executable._sheet,
        arguments = [args],
        inputs = stills,
        outputs = [sheet],
        mnemonic = "ClipSheet",
        progress_message = "Putting the frames of %{label} on a sheet",
    )
    return [DefaultInfo(files = depset([video, record] + stills + [sheet]))]

_films = rule(
    implementation = _clip_impl,
    doc = """Films a scene in motion: its clip, `<scene>.clip.webm`, and the record of how much it changes from frame to frame, and how fast the GPU drew it, `<scene>.clip.json` (`gallery::Filmed`).

    One action, the same kind as a still's. The page that draws the
    frames encodes them and makes the file: no frame leaves the browser
    and there is no other encoder.""",
    attrs = {
        "scene": attr.string(mandatory = True),
        "query": attr.string(mandatory = True),
        # What follows the scene's name in the files' names: `.clip`
        # unless given.
        "stem": attr.string(default = ""),
        # The frames written as pictures, whatever
        # `--//gallery:clip_frames` says: for a test that reads them.
        "frames": attr.int_list(),
        "_film": attr.label(default = "//gallery:film", executable = True, cfg = "exec"),
        "_timing": attr.label(default = "//gallery:clip_timing"),
        "_frames": attr.label(default = "//gallery:clip_frames"),
        "_sheet": attr.label(default = "//gallery:sheet", executable = True, cfg = "exec"),
        "_server": attr.label(default = "//server:stage", executable = True, cfg = "target"),
    },
)

def _clip_rule(**kwargs):
    _films(exec_properties = _CHROME, **kwargs)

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
<title>ezfs gallery</title>
<style>
  body { margin: 0 auto; padding: 24px 16px; max-width: 1280px; background: #14181d; color: #dfe5ea; font: 15px/1.5 system-ui, sans-serif; }
  figure { margin: 0 0 40px; }
  img { display: block; width: 100%; height: auto; border-radius: 4px; }
  figcaption { margin-top: 8px; color: #aab4be; }
  figcaption b { color: #fff; }
  code { color: #7d8a96; }
</style>
<h1>ezfs gallery</h1>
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

# The user's canvas, pixels: the MacBook Pro's 14-inch display at its
# native 3024 by 1964 less the browser's own bars.
NATIVE_WIDTH = 3024
NATIVE_HEIGHT = 1724

def gallery(name, scenes, budget, native_budget = None, samples_compared = [], sequences = {}, hybrid_tested = [], hybrid_steps = {}, clip_steps = {}, picture_steps = {}, held_to_truth = {}):
    """Declares the gallery.

    For each scene `s`: `:s` draws it (`s.png`) and records what that
    took (`s.json`), and `:s_test` fails when the picture no longer
    matches its reference, `reference/s.png`, or the record is over
    `budget`, over its device's memory, or a count grew by more than
    `gallery::GROWTH` over the accepted record, `reference/s.json`. All are `manual`: a
    picture is minutes of the CPU. `:accept` copies what was drawn into
    the references, with a page to look at it all, and `:compare`
    puts what has changed beside its reference. `:<name>_scenes` lists
    the scenes for the benchmark page.

    `:s.clip` films the scene in motion, to look at (`s.clip.webm`), and
    measures how much it changes from frame to frame and how fast the GPU drew it (`s.clip.json`),
    and with `--//gallery:clip_frames` writes those frames as pictures (`s.clip.<n>.png`) and
    on one sheet (`s.clip.frames.png`);
    `:<name>_clips` is every scene's, and `:clips` builds those asked
    for and says where they are. None of them is built unless asked for.

    Args:
      name: prefix of `<name>_pictures`, a filegroup of every picture,
        every record and the page.
      scenes: `scene(...)` values.
      budget: a `budget(...)` value, which every scene is held to.
      native_budget: what differs from `budget` for the scenes drawn at
        the user's canvas (`scene(native = True)`), as a dict of its
        fields: what grows with the pixels. They are drawn in one action.
      sequences: pages of scenes set one after another, as a batch sets
        them, for what one scene leaves behind for the next: `{name:
        (scene names, what each scene's query adds)}`, each drawn by
        `:sequence_<name>` into `sequence_<name>/<k>-<scene>.png`.
        `manual`.
      samples_compared: names of scenes drawn at the user's canvas with
        the scene's four samples a pixel and with one (`samples=1`), to
        look at what multisampling buys at 220 pixels an inch:
        `:samples_4` and `:samples_1`, `native4/<s>.png` and
        `native1/<s>.png`, and the hybrid scene (`samples=hybrid`),
        `:samples_hybrid`, with its buildings in its solid pass too,
        `:samples_hybridsolid`; and filmed each way, `:<s>.clip1`,
        `:<s>.cliphybrid` and `:<s>.cliphybridsolid`. `manual`.
      hybrid_tested: names of scenes drawn at the user's canvas with four
        samples and in the hybrid scene for `:hybrid_test`, all of a way
        in one action, `:hybrid_tested_4` and `:hybrid_tested_hybrid`
        (`tested4/<s>.png`, `testedhybrid/<s>.png`).
      clip_steps: scene to {name: setting}, each filmed as
        `:<scene>.clip<name>`, `manual`.
      picture_steps: scene to {name: setting}, each drawn as
        `:steps_<scene>_<name>`, `manual`.
      held_to_truth: scene to the setting of its truth
        (`cloud-truth=on&cloud-history=off`): `:<scene>_held_test`
        films the scene as drawn and as the truth and fails when it
        drifts from the truth in flight (held_test.rs).
    """

    def draw(picture):
        _record(
            name = picture + "_record",
            counts = picture + ".counts.json",
            out = picture + ".json",
            tags = ["manual"],
        )
        native.filegroup(
            name = picture,
            srcs = [picture + ".png", picture + ".json"],
            tags = ["manual"],
        )

    def check(picture, reference, budget = budget):
        """`reference`: the reference picture and record, those there are."""
        rust_test(
            name = picture + "_test",
            size = "small",
            srcs = ["compare_test.rs"],
            crate_name = "compare_test",
            data = [picture + ".png", picture + ".json", "//render:devices"] + reference,
            env = {
                "PICTURE": "$(rootpath %s.png)" % picture,
                "RECORD": "$(rootpath %s.json)" % picture,
                "REFERENCE": "$(rootpath %s)" % reference[0] if reference else "",
                "REFERENCE_RECORD": "$(rootpath %s)" % reference[1] if len(reference) > 1 else "",
                "BUDGET": json.encode(budget),
                "DEVICES": "$(rootpath //render:devices)",
            },
            # Drawing the picture is minutes of the CPU.
            tags = ["manual"],
            deps = [
                ":gallery",
                "@crates//:serde_json",
            ],
        )

    def references(name):
        png = "reference/%s.png" % name
        record = "reference/%s.json" % name
        found = native.glob([png, record], allow_empty = True)
        return [path for path in [png, record] if path in found]

    # Scenes are drawn in batches, each batch one action: one Chrome and
    # one loaded page, the scenes set in it one after another
    # (gallery/src/draw.rs), which starts Chrome, compiles the page and
    # creates its pipelines once. The price is that a
    # scene whose query changes has its batch drawn again, not itself
    # alone; any change to the page draws every scene again either way.
    # A batch is of one aircraft, which the page does not change in
    # place, and of neighbours in the list, which are often of one
    # place and share its terrain.
    batches = []
    for s in [s for s in scenes if not s.native]:
        if not batches or len(batches[-1]) == BATCH or batches[-1][0].aircraft != s.aircraft:
            batches.append([])
        batches[-1].append(s)
    for n, batch in enumerate(batches):
        _picture_rule(
            name = "%s_drawn_%d" % (name, n),
            queries = [_query(s) for s in batch],
            pngs = [s.name + ".png" for s in batch],
            counts = [s.name + ".counts.json" for s in batch],
            tags = ["manual"],
        )

    # The comparisons with main: one action a scene, on the Deck.
    for compared in COMPARISONS:
        picture_comparison(
            name = compared + "_comparison",
            pictures = {s.name: _drawn(s) for s in scenes if s.compared == compared},
        )

    natives = [s for s in scenes if s.native]
    held = {k: getattr(budget, k) for k in dir(budget) if k not in ("to_json", "to_proto")}
    native_budget = struct(**(held | (native_budget or {})))
    if natives:
        _picture_rule(
            name = "%s_drawn_native" % name,
            queries = [_query(s) for s in natives],
            pngs = [s.name + ".png" for s in natives],
            counts = [s.name + ".counts.json" for s in natives],
            width = NATIVE_WIDTH,
            height = NATIVE_HEIGHT,
            tags = ["manual"],
        )

    for s in scenes:
        draw(s.name)
        limits = native_budget if s.native else budget
        limits = struct(device = s.device, **{k: getattr(limits, k) for k in dir(limits) if k not in ("to_json", "to_proto")})
        check(s.name, references(s.name), limits)

        # The scene in motion, to look at. Built only when asked for:
        # `manual` keeps it out of //... and out of every test.
        _clip_rule(
            name = s.name + ".clip",
            scene = s.name,
            query = _clip_query(s),
            tags = ["manual"],
        )

    by_name = {s.name: s for s in scenes}
    for sequence, (names, added) in sequences.items():
        _picture_rule(
            name = "sequence_" + sequence,
            queries = [_query(by_name[n]) + added for n in names],
            pngs = ["sequence_%s/%d-%s.png" % (sequence, k, n) for k, n in enumerate(names)],
            counts = ["sequence_%s/%d-%s.counts.json" % (sequence, k, n) for k, n in enumerate(names)],
            tags = ["manual"],
        )

    compared = [s for s in scenes if s.name in samples_compared]
    # Each way of sampling compared, by the name its pictures and clips
    # take, and what it adds to a scene's query.
    sampled = {"4": "&samples=4", "1": "&samples=1", "hybrid": "&samples=hybrid", "hybridsolid": "&samples=hybrid&buildings=solid"}
    for samples, query in sampled.items():
        # A scene an action.
        for s in compared:
            _picture_rule(
                name = "samples_%s_%s" % (samples, s.name),
                queries = [_query(s).replace("&overdraw", "") + query],
                pngs = ["native%s/%s.png" % (samples, s.name)],
                counts = ["native%s/%s.counts.json" % (samples, s.name)],
                width = NATIVE_WIDTH,
                height = NATIVE_HEIGHT,
                tags = ["manual"],
            )
        native.filegroup(
            name = "samples_" + samples,
            srcs = ["samples_%s_%s" % (samples, s.name) for s in compared],
            tags = ["manual"],
        )
    tested = [s for s in scenes if s.name in hybrid_tested]
    for samples in ["4", "hybrid"]:
        _picture_rule(
            name = "hybrid_tested_" + samples,
            queries = [_query(s).replace("&overdraw", "") + sampled[samples] for s in tested],
            pngs = ["tested%s/%s.png" % (samples, s.name) for s in tested],
            counts = ["tested%s/%s.counts.json" % (samples, s.name) for s in tested],
            width = NATIVE_WIDTH,
            height = NATIVE_HEIGHT,
            tags = ["manual"],
        )
    # The hybrid scene with a setting at `hybrid_tested`'s scenes:
    # `hybrid_steps` maps a name to a setting, each drawn as
    # `:hybrid_tested_<name>` (`tested<name>/<scene>.png`), and
    # `bazelisk run //gallery:hybrid_<name>` sets it against the
    # four-sample pictures as `:hybrid_test` does, and against the hybrid
    # scene's (gallery/src/switched.rs). `manual`.
    for step, setting in hybrid_steps.items():
        _picture_rule(
            name = "hybrid_tested_" + step,
            queries = [_query(s).replace("&overdraw", "") + sampled["hybrid"] + "&" + setting for s in tested],
            pngs = ["tested%s/%s.png" % (step, s.name) for s in tested],
            counts = ["tested%s/%s.counts.json" % (step, s.name) for s in tested],
            width = NATIVE_WIDTH,
            height = NATIVE_HEIGHT,
            tags = ["manual"],
        )
        for against in ["4", "hybrid"]:
            rust_binary(
                name = "hybrid_%s_against_%s" % (step, against),
                srcs = ["src/switched.rs"],
                crate_root = "src/switched.rs",
                args = ["--switch", "tested" + step, "--against", "tested" + against, "$(rootpaths :hybrid_tested_%s)" % against, "$(rootpaths :hybrid_tested_%s)" % step],
                data = [":hybrid_tested_" + against, ":hybrid_tested_" + step],
                tags = ["manual"],
                deps = [
                    ":gallery",
                    "//perf",
                    "@crates//:clap",
                    "@crates//:png",
                    "@crates//:serde_json",
                ],
            )

    # Pictures of scenes with a setting, the still as the gallery has it:
    # `picture_steps` maps a scene to {name: setting}, each drawn as
    # `:steps_<scene>_<name>` (`steps/<scene>.<name>.png`). `manual`.
    for s in scenes:
        for step, setting in picture_steps.get(s.name, {}).items():
            _picture_rule(
                name = "steps_%s_%s" % (s.name, step),
                queries = [_query(s).replace("&overdraw", "") + "&" + setting],
                pngs = ["steps/%s.%s.png" % (s.name, step)],
                counts = ["steps/%s.%s.counts.json" % (s.name, step)],
                width = WIDTH,
                height = HEIGHT,
                tags = ["manual"],
            )
    # Clips of scenes with a setting, to find what moves in them:
    # `clip_steps` maps a scene to {name: setting}, each filmed as
    # `:<scene>.clip<name>`. `manual`.
    for s in scenes:
        for step, setting in clip_steps.get(s.name, {}).items():
            _clip_rule(
                name = s.name + ".clip" + step,
                scene = s.name,
                stem = ".clip" + step,
                query = _clip_query(s) + "&" + setting,
                tags = ["manual"],
            )
    # The clouds held in flight: `held_to_truth` maps a scene to the setting of
    # its truth (`cloud-truth`), and `:<scene>_held_test` films both and
    # fails when the scene drifts from the truth as it flies
    # (held_test.rs).
    for s in scenes:
        if s.name not in held_to_truth:
            continue
        for stem, setting in [(".clipheld", ""), (".clipheldtruth", "&" + held_to_truth[s.name])]:
            _clip_rule(
                name = s.name + stem,
                scene = s.name,
                stem = stem,
                query = _clip_query(s) + setting,
                frames = HELD_FRAMES,
                tags = ["manual"],
            )
        rust_test(
            name = s.name + "_held_test",
            srcs = ["held_test.rs"],
            crate_root = "held_test.rs",
            data = [s.name + ".clipheld", s.name + ".clipheldtruth"],
            env = {
                "PLAIN": "$(rootpaths %s.clipheld)" % s.name,
                "TRUTH": "$(rootpaths %s.clipheldtruth)" % s.name,
            },
            size = "small",
            # Filming the clips is minutes of the CPU.
            tags = ["manual"],
            deps = [":gallery"],
        )
    for s in compared:
        for samples in ["1", "hybrid", "hybridsolid"]:
            _clip_rule(
                name = s.name + ".clip" + samples,
                scene = s.name,
                stem = ".clip" + samples,
                query = _clip_query(s) + sampled[samples],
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
        args = [
            "--all",
            "//gallery:%s_clips" % name,
            "--clip-frames=%d" % (CLIP_SECONDS * CLIP_RATE),
            "--rate=%d" % CLIP_RATE,
        ] + ["--scene=" + s.name for s in scenes],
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
        tags = ["manual"],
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
        args = ["$(rootpaths :%s_pictures)" % name],
        data = [":%s_pictures" % name],
        tags = ["manual"],
        deps = [
            ":gallery",
            "@crates//:clap",
            "@crates//:serde_json",
        ],
    )
    rust_binary(
        name = "compare",
        srcs = ["src/compare.rs"],
        args = ["$(rootpaths :%s_pictures)" % name],
        data = [":%s_pictures" % name],
        tags = ["manual"],
        deps = [
            ":gallery",
            "@crates//:clap",
        ],
    )

def switched(views, switches, prefix = "switched"):
    """Timing switches against the scene without them (README, "Timing switches").

    For each switch, and for `off`, none set, `:switched_<switch>_drawn`
    draws every view in one page at the gallery's size, counted:
    `switched/<switch>/<view>.png` and `.counts.json`; and
    `:switched_<switch>_native_drawn` each at the user's canvas, a view
    an action (seven in one page took longer than a picture may):
    `switched_native/...`. `bazelisk run //gallery:switched_<switch>`, or
    `//gallery:switched_<switch>_native`, then says, view by view, how
    the picture differs from `off` and what each draw of the scene
    shaded either way (gallery/src/switched.rs). All `manual`.

    Args:
      views: {name: the page's query}, as the user flies them.
      switches: {name: what the switch adds to the query}.
      prefix: what the targets' names and the pictures' directories
        begin with, for a second set of views and switches.
    """
    for way, setting in [("off", "")] + list(switches.items()):
        _picture_rule(
            name = "%s_%s_drawn" % (prefix, way),
            queries = [query + "&still&overdraw" + setting for query in views.values()],
            pngs = ["%s/%s/%s.png" % (prefix, way, view) for view in views],
            counts = ["%s/%s/%s.counts.json" % (prefix, way, view) for view in views],
            tags = ["manual"],
        )
        for view, query in views.items():
            _picture_rule(
                name = "%s_%s_native_%s" % (prefix, way, view),
                queries = [query + "&still&overdraw" + setting],
                pngs = ["%s_native/%s/%s.png" % (prefix, way, view)],
                counts = ["%s_native/%s/%s.counts.json" % (prefix, way, view)],
                width = NATIVE_WIDTH,
                height = NATIVE_HEIGHT,
                tags = ["manual"],
            )
        native.filegroup(
            name = "%s_%s_native_drawn" % (prefix, way),
            srcs = ["%s_%s_native_%s" % (prefix, way, view) for view in views],
            tags = ["manual"],
        )
    for way in switches:
        for suffix in ["", "_native"]:
            rust_binary(
                name = "%s_%s%s" % (prefix, way, suffix),
                srcs = ["src/switched.rs"],
                crate_root = "src/switched.rs",
                args = ["--switch", way, "$(rootpaths :%s_off%s_drawn)" % (prefix, suffix), "$(rootpaths :%s_%s%s_drawn)" % (prefix, way, suffix)] + (["$(rootpaths :%s_control%s_drawn)" % (prefix, suffix)] if "control" in switches and way != "control" else []),
                data = [":%s_off%s_drawn" % (prefix, suffix), ":%s_%s%s_drawn" % (prefix, way, suffix)] + ([":%s_control%s_drawn" % (prefix, suffix)] if "control" in switches and way != "control" else []),
                tags = ["manual"],
                deps = [
                    ":gallery",
                    "//perf",
                    "@crates//:clap",
                    "@crates//:png",
                    "@crates//:serde_json",
                ],
            )
