"""The public site's release, laid out for Cloudflare: deploy/src/release.rs.

The site is what `//server:opt` serves, taken from its runfiles as the
Steam Deck bundle takes it (deck/bundle.bzl): every file at the path it
is served at, and the tars. The tool writes the Worker's static assets
(`<name>/apex/`) and `<name>/release.json`, which lists them and every
object of the data bucket with where its bytes are in the site.
"""

def _release_impl(ctx):
    server = ctx.attr.server[DefaultInfo]
    executable = server.files_to_run.executable
    tars = {f.short_path: True for f in ctx.files.tars}
    files = []
    tar_inputs = []
    for file in server.default_runfiles.files.to_list():
        if file == executable or file.short_path.startswith("../"):
            continue
        entry = {"short": file.short_path, "src": file.path}
        if file.short_path in tars:
            tar_inputs.append(entry)
        else:
            files.append(entry)
    inputs = ctx.actions.declare_file(ctx.label.name + "/inputs.json")
    ctx.actions.write(inputs, json.encode({"files": files, "tars": tar_inputs}))
    apex = ctx.actions.declare_directory(ctx.label.name + "/apex")
    out = ctx.actions.declare_file(ctx.label.name + "/release.json")
    index = [f for f in ctx.files.index if f.basename == "index.html"][0]
    build = [f for f in ctx.files.index if f.basename == "build.txt"][0]
    deck = []
    deck_args = []
    if ctx.attr.deck:
        deck = ctx.files.deck
        deck_args = ["--deck", deck[0].path, "--deck-short", deck[0].short_path]
    ctx.actions.run(
        executable = ctx.executable._tool,
        arguments = [
            "release",
            "--inputs",
            inputs.path,
            "--index",
            index.path,
            "--build",
            build.path,
            "--robots",
            ctx.file.robots.path,
            "--data-origin",
            ctx.attr.data_origin,
            "--apex",
            apex.path,
            "--out",
            out.path,
        ] + deck_args,
        inputs = depset([inputs, index, build, ctx.file.robots] + deck, transitive = [server.default_runfiles.files]),
        outputs = [apex, out],
        mnemonic = "WebRelease",
        progress_message = "Laying out the public site %{output}",
        # Reads the whole site, gigabytes, to hash it; makes tens of
        # megabytes. Not sent to a worker.
        execution_requirements = {"no-remote": "1"},
        # On every core (laps::parallel).
        resource_set = _cores,
    )
    return [DefaultInfo(files = depset([out, apex]), runfiles = ctx.runfiles(files = [out, apex] + deck))]

def _cores(_os, _inputs):
    return {"cpu": 8}

release = rule(
    implementation = _release_impl,
    doc = "The public site: the Worker's static assets and release.json.",
    attrs = {
        "server": attr.label(mandatory = True, executable = True, cfg = "target", doc = "The server whose site is released: //server:opt."),
        "tars": attr.label(mandatory = True, doc = "The tars among its files: //web:terrain_tars."),
        "index": attr.label(mandatory = True, doc = "The page stamped with the build of the -c opt code: //web:index_opt."),
        "robots": attr.label(mandatory = True, allow_single_file = True),
        "data_origin": attr.string(mandatory = True, doc = "Where the page fetches what it asks for by digest."),
        "deck": attr.label(doc = "The Deck's download (//deck:download): its site's files at deck/, its chunks objects."),
        "_tool": attr.label(default = "//deploy:lay_out", executable = True, cfg = "exec"),
    },
)
