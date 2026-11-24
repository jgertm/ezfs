"""The gallery: fixed views of the world, each drawn by a build action.

A scene is a place, a height above the ground and a heading, with the
flight paused there. Drawing one means starting the dev server and the
pinned headless Chrome, loading the page at the scene's address and
taking its picture: slow where Chrome draws on the CPU, so each scene is
its own action. Bazel then draws scenes side by side, and draws again
only those whose inputs changed.
"""

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_test")

def scene(name, title, about, camera, lat = None, lon = None, agl = None, heading = None):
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
    )

def _query(s):
    """The page's query string for a scene: see app/src/start.rs."""
    query = "?paused&bare&still&camera=" + s.camera
    for key in ["lat", "lon", "agl", "heading"]:
        value = getattr(s, key)
        if value != None:
            query += "&%s=%s" % (key, value)
    return query

def _picture_impl(ctx):
    png, stats = ctx.outputs.png, ctx.outputs.stats
    server = ctx.attr._server[DefaultInfo].files_to_run
    args = ctx.actions.args()
    args.add("--server", server.executable)
    args.add("--query", ctx.attr.query)
    args.add("--graphics", ctx.attr.graphics)
    args.add("--out", png)
    args.add("--stats", stats)
    ctx.actions.run(
        executable = ctx.executable._draw,
        arguments = [args],
        # The server comes with the site it serves among its runfiles.
        tools = [server],
        outputs = [png, stats],
        mnemonic = "GalleryScene",
        progress_message = "Drawing %{label}",
        # Chrome talks to the server over the loopback interface.
        execution_requirements = {"requires-network": "1"},
        # Chrome's software rasteriser uses several cores at once.
        resource_set = _resources,
    )
    return [DefaultInfo(files = depset([png, stats]))]

def _resources(_os, _inputs):
    return {"cpu": 4, "memory": 4096}

_picture = rule(
    implementation = _picture_impl,
    doc = "Draws a scene: its picture, and a record of what drawing it took.",
    attrs = {
        "png": attr.output(mandatory = True),
        "stats": attr.output(mandatory = True),
        "query": attr.string(mandatory = True),
        "graphics": attr.string(default = "webgpu", values = ["webgpu", "webgl2"]),
        "_draw": attr.label(default = "//gallery:draw", executable = True, cfg = "exec"),
        # The server and the site are the ones `bazel run //server` serves.
        "_server": attr.label(default = "//server", executable = True, cfg = "target"),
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

def gallery(name, scenes, webgl2 = []):
    """Declares the gallery.

    For each scene `s`: `:s` draws it (`s.png`, `s.json`), and `:s_test`
    fails when the picture no longer matches `reference/s.png`. For each
    scene named in `webgl2`, `:s_webgl2` draws it in a browser with only
    WebGL2 and `:s_webgl2_test` fails when that differs from what WebGPU
    drew. `:accept` copies what was drawn into `reference/`, with a page
    to look at it all.

    Args:
      name: prefix of `<name>_pictures`, a filegroup of every picture
        and the page.
      scenes: `scene(...)` values.
      webgl2: names of the scenes to draw on WebGL2 as well.
    """

    def draw(picture, query, graphics):
        _picture(
            name = picture,
            query = query,
            graphics = graphics,
            png = picture + ".png",
            stats = picture + ".json",
        )

    def check(picture, backend, reference):
        rust_test(
            name = picture + "_test",
            size = "small",
            srcs = ["compare_test.rs"],
            crate_name = "compare_test",
            data = [picture + ".png", picture + ".json"] + reference,
            edition = "2024",
            env = {
                "PICTURE": "$(rootpath %s.png)" % picture,
                "STATS": "$(rootpath %s.json)" % picture,
                "BACKEND": backend,
                "REFERENCE": "$(rootpath %s)" % reference[0] if reference else "",
            },
            deps = [
                ":gallery",
                "@crates//:serde_json",
            ],
        )

    for s in scenes:
        draw(s.name, _query(s), "webgpu")
        check(s.name, "WebGPU", native.glob(["reference/%s.png" % s.name], allow_empty = True))
        if s.name in webgl2:
            draw(s.name + "_webgl2", _query(s), "webgl2")
            check(s.name + "_webgl2", "WebGL2", [s.name + ".png"])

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
    rust_binary(
        name = "accept",
        srcs = ["src/accept.rs"],
        args = ["$(rootpaths :%s_pictures)" % name],
        data = [":%s_pictures" % name],
        edition = "2024",
        deps = ["@crates//:clap"],
    )
