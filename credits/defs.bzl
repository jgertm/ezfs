"""The credits the page shows, gathered by the build: README, "Credits".

`credits` writes one JSON file from

- the credit records of the source modules, `credits.toml` beside each
  module's pins under `third_party/` (gather.py has the format), and
- the third-party crates linked into the page: an aspect walks the
  dependencies of the page's wasm, as it is configured for wasm32, and
  takes the `Cargo.toml` of every crate that crate_universe made a
  repository for; the name, version and licence are read from there.
  Procedural macros and build scripts are not linked and not followed.
"""

CrateManifests = provider(
    doc = "The Cargo.toml of each third-party crate a target links.",
    fields = {"manifests": "depset of Files"},
)

def _crate_manifests_impl(target, ctx):
    transitive = [
        dep[CrateManifests].manifests
        for dep in getattr(ctx.rule.attr, "deps", [])
        if CrateManifests in dep
    ]
    direct = []

    # crate_universe tags what it generates, and gives each crate its
    # whole source tree, the manifest included, as compile_data.
    if ctx.rule.kind == "rust_library" and "cargo-bazel" in ctx.rule.attr.tags:
        root = target.label.workspace_root + "/Cargo.toml"
        direct = [f for f in ctx.rule.files.compile_data if f.path == root]
        if len(direct) != 1:
            fail("{} has no Cargo.toml at its root to read its licence from".format(target.label))
    return [CrateManifests(manifests = depset(direct, transitive = transitive))]

crate_manifests = aspect(
    implementation = _crate_manifests_impl,
    attr_aspects = ["deps"],
)

def _wasm_transition_impl(_settings, _attr):
    # The platform rust_wasm_bindgen builds the page's wasm for, so that
    # the crates are the ones it links.
    return {"//command_line_option:platforms": str(Label("@rules_rust//rust/platform:wasm32"))}

_wasm_transition = transition(
    implementation = _wasm_transition_impl,
    inputs = [],
    outputs = ["//command_line_option:platforms"],
)

def _module(file):
    """The name of the module a credit record is in."""
    return file.owner.repo_name.split("+")[0]

def _credits_impl(ctx):
    out = ctx.actions.declare_file(ctx.attr.out)
    binaries = ctx.attr.binary if type(ctx.attr.binary) == "list" else [ctx.attr.binary]
    manifests = depset(transitive = [binary[CrateManifests].manifests for binary in binaries])
    args = ctx.actions.args()
    args.use_param_file("@%s", use_always = True)
    args.set_param_file_format("multiline")
    args.add("--out", out)
    for record in ctx.files.sources:
        args.add("--source", "{}={}".format(_module(record), record.path))
    args.add_all(manifests, before_each = "--crate")
    ctx.actions.run(
        executable = ctx.executable._gather,
        arguments = [args],
        inputs = depset(ctx.files.sources, transitive = [manifests]),
        outputs = [out],
        mnemonic = "Credits",
        progress_message = "Gathering the credits",
    )
    return [DefaultInfo(files = depset([out]))]

credits = rule(
    implementation = _credits_impl,
    attrs = {
        "sources": attr.label_list(
            doc = "The credit record of each source module: `@<module>//:credits.toml`.",
            allow_files = [".toml"],
            mandatory = True,
        ),
        "binary": attr.label(
            doc = "The page's wasm: the crates it links are credited.",
            aspects = [crate_manifests],
            cfg = _wasm_transition,
            mandatory = True,
        ),
        "out": attr.string(mandatory = True),
        "_gather": attr.label(
            default = "//credits:gather",
            executable = True,
            cfg = "exec",
        ),
    },
)

native_credits = rule(
    implementation = _credits_impl,
    doc = """The credits of the native program (README, "Native"): the same
    sources, and the crates the program links for this machine, as the
    Deck's download carries them.""",
    attrs = {
        "sources": attr.label_list(allow_files = [".toml"], mandatory = True),
        "binary": attr.label(
            doc = "The native program: the crates it links are credited.",
            aspects = [crate_manifests],
            mandatory = True,
        ),
        "out": attr.string(mandatory = True),
        "_gather": attr.label(
            default = "//credits:gather",
            executable = True,
            cfg = "exec",
        ),
    },
)
