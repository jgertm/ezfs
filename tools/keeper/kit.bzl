"""The keeper's kit: see kit/main.rs."""

def _resources(_os, _inputs):
    return {"cpu": 4, "memory": 4096}

def _kit_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".tar.gz")
    server = ctx.attr._server[DefaultInfo].files_to_run
    args = ctx.actions.args()
    args.add("--server", server.executable)
    args.add("--plain-server", ctx.file._plain_server)
    args.add("--chrome", ctx.file._chrome)
    args.add("--libs-root", ctx.file._libs_root)
    args.add("--script", ctx.file._script)
    args.add("--query", ctx.attr.query)
    args.add("--out", out)
    ctx.actions.run(
        executable = ctx.executable._make,
        arguments = [args],
        # The server comes with the site it serves among its runfiles.
        tools = [server],
        inputs = depset(
            [ctx.file._plain_server, ctx.file._chrome, ctx.file._libs_root, ctx.file._script],
            transitive = [ctx.attr._chrome_files.files, ctx.attr._libs.files],
        ),
        outputs = [out],
        mnemonic = "KeeperKit",
        progress_message = "Making the keeper's kit %{label}",
        # Chrome talks to the server over the loopback interface.
        execution_requirements = {"requires-network": "1"},
        # Chrome's software rasteriser uses several cores at once.
        resource_set = _resources,
    )
    return [DefaultInfo(files = depset([out]))]

kit = rule(
    implementation = _kit_impl,
    doc = "A gzip tar of what times the scene page on a rented host.",
    attrs = {
        "query": attr.string(mandatory = True, doc = "The scene's query."),
        "_make": attr.label(default = "//tools/keeper:make_kit", executable = True, cfg = "exec"),
        "_script": attr.label(default = "//tools/keeper:kit/probe.sh", allow_single_file = True),
        "_chrome": attr.label(default = "@chrome//:headless_shell", allow_single_file = True),
        "_chrome_files": attr.label(default = "@chrome//:files"),
        "_libs_root": attr.label(default = "@chrome//:libs_root", allow_single_file = True),
        "_libs": attr.label(default = "@chrome//:libs"),
        "_plain_server": attr.label(default = "//server:portable", allow_single_file = True),
        # The scene server and its site, as the gallery's draws have them.
        "_server": attr.label(default = "//server:stage", executable = True, cfg = "target"),
    },
)
