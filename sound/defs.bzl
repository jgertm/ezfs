"""The synthesiser as a wasm module of its own for the page's AudioWorklet, and recordings to compare it with."""

def _wasm32_impl(_settings, _attr):
    return {"//command_line_option:platforms": str(Label("@rules_rust//rust/platform:wasm32"))}

_wasm32 = transition(
    implementation = _wasm32_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _wasm_module_impl(ctx):
    built = [f for f in ctx.attr.library[0][DefaultInfo].files.to_list() if f.extension == "wasm"]
    if len(built) != 1:
        fail("{} should build one .wasm, not {}".format(ctx.attr.library.label, built))
    out = ctx.actions.declare_file(ctx.attr.out)
    ctx.actions.symlink(output = out, target_file = built[0])
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles(files = [out]))]

wasm_module = rule(
    implementation = _wasm_module_impl,
    doc = "A rust_shared_library built for wasm32, at `out`: a module with no JavaScript glue.",
    attrs = {
        "library": attr.label(mandatory = True, cfg = _wasm32),
        "out": attr.string(mandatory = True),
        "_allowlist_function_transition": attr.label(default = "@bazel_tools//tools/allowlists/function_transition_allowlist"),
    },
)

def recordings(name, videos):
    """`<name>/<video>.audio`, the sound of each YouTube video, and the filegroup `name` of all.

    Each is one action, whose key is the video alone: it is fetched once, and
    comes from the cache from then on. YouTube makes a file anew at times, so
    it has no checksum. A video that is gone fails the build: use another.

    Args:
      name: the filegroup's name.
      videos: the videos' identifiers.
    """
    for video in videos:
        native.genrule(
            name = "{}_{}".format(name, video),
            outs = ["{}/{}.audio".format(name, video)],
            # Opus, which each video has: others are many times as large.
            cmd = " ".join([
                "HOME=$$(mktemp -d)",
                "$(execpath @multitool//tools/yt-dlp)",
                "--js-runtimes deno:$(execpath @multitool//tools/deno)",
                "--quiet",
                "--format 'bestaudio[acodec=opus]'",
                "--output $@",
                "'https://www.youtube.com/watch?v={}'".format(video),
            ]),
            message = "Fetching the sound of YouTube's " + video,
            tags = ["manual", "requires-network"],
            tools = [
                "@multitool//tools/deno",
                "@multitool//tools/yt-dlp",
            ],
        )
    native.filegroup(
        name = name,
        srcs = ["{}/{}.audio".format(name, video) for video in videos],
        tags = ["manual"],
    )
