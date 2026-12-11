"""What draws the pictures of the gallery and the browser tests.

`--//gallery:renderer` is a build setting with one value for each
renderer, today

- `gpu`: Chrome on a real GPU, on the rented GPU worker, through Bazel's
  remote execution (`tools/keeper/`). `.bazelrc` makes it the default.
- `software`: Chrome on SwiftShader, its software Vulkan, on this
  machine. Needs no GPU, no network and no keeper.

A picture drawn by one renderer is compared only with the references of
the same renderer, `gallery/reference/<renderer>/`, because renderers
differ in their last bits of colour. To add a renderer: add its name to
`RENDERERS`, a `config_setting` for it in `gallery/BUILD.bazel`, its
Chrome flags to `browser/src/lib.rs`, an execution strategy for its
mnemonic to `.bazelrc`, and a set of references.
"""

load("@rules_rust//rust:defs.bzl", "rust_test")
load("//tools/mac_worker:defs.bzl", "mac_test")

RENDERERS = ["gpu", "software"]

RendererInfo = provider(
    doc = "The renderer chosen with --//gallery:renderer.",
    fields = {
        "name": "one of RENDERERS",
        "mnemonic": "the mnemonic of the actions that draw with it: GalleryScene<Name>",
    },
)

def _renderer_impl(ctx):
    name = ctx.build_setting_value
    if name not in RENDERERS:
        fail("--//gallery:renderer=%s: the renderers are %s" % (name, ", ".join(RENDERERS)))
    return RendererInfo(name = name, mnemonic = "GalleryScene" + name.capitalize())

renderer_flag = rule(
    implementation = _renderer_impl,
    build_setting = config.string(flag = True),
    doc = "The build setting --//gallery:renderer.",
)

def by_renderer(make):
    """A select() of `make(renderer)` for each renderer.

    Args:
      make: a function of a renderer's name.

    Returns:
      A select() keyed by the renderer's config_setting.
    """
    return select({"//gallery:renderer_" + name: make(name) for name in RENDERERS})

def renderer_env(env):
    """A test's environment, `env`, with RENDERER set to the renderer.

    A test that drives Chrome reads it with `browser::Renderer::of_test`;
    `browser_test` sets it.

    Args:
      env: the rest of the test's environment.

    Returns:
      A select() of dicts.
    """
    return by_renderer(lambda renderer: dict(env, RENDERER = renderer))

# Runs a test binary and writes its test.xml. With `apart` it runs the
# binary's share of its tests: one test case or more to each of Bazel's
# shards, in the order the binary lists them, or each to the shard
# that names it (`_assign`). Bazel makes the test.xml
# of a test that wrote none in a second action with the test's
# requirements, which waits in the GPU worker's queue a second time.
# Plain sh, which every machine has at /bin/sh, and only its builtins: a
# test's PATH on this machine has no sed. The binary is run from the
# runfiles' root, where Bazel starts a test.
_RUN = """#!/bin/sh
set -u
test=./{test}
run() {{
  if [ {apart} -eq 0 ] || [ -z "${{TEST_TOTAL_SHARDS:-}}" ]; then
    "$test" "$@"
    return
  fi
  : > "$TEST_SHARD_STATUS_FILE"
  listed=$("$test" --list --format terse) || return
  # A test's name has no space in it: the names are kept in one word
  # each, after the arguments the test was given.
  names=
  n=0
  while IFS= read -r line; do
    case "$line" in
      *": test")
        name=${{line%: test}}
        {assign}
        if [ "$shard" -eq "$TEST_SHARD_INDEX" ]; then
          names="$names $name"
        fi
        n=$((n + 1))
        ;;
    esac
  done <<LISTED
$listed
LISTED
  if [ -z "$names" ]; then
    echo "no test of the $n is this shard's"
    return 0
  fi
  "$test" "$@" --exact $names
}}
status=0
run "$@" || status=$?
if [ -n "${{XML_OUTPUT_FILE:-}}" ]; then
  failed=0
  [ "$status" -eq 0 ] || failed=1
  name=${{TEST_TARGET:-test}}
  {{
    echo '<?xml version="1.0" encoding="UTF-8"?>'
    echo '<testsuites>'
    echo "  <testsuite name=\\"$name\\" tests=\\"1\\" failures=\\"$failed\\" errors=\\"0\\">"
    echo "    <testcase name=\\"$name\\" status=\\"run\\">"
    [ "$failed" -eq 0 ] || echo "      <failure message=\\"exited with status $status\\"/>"
    echo '    </testcase>'
    echo '  </testsuite>'
    echo '</testsuites>'
  }} > "$XML_OUTPUT_FILE"
fi
exit "$status"
"""

# Sets `shard` for the test case `name`, the n-th listed: each in turn.
_IN_TURN = "shard=$((n % TEST_TOTAL_SHARDS))"

def _assign(name, shards):
    """Sets `shard` for the test case `name`: the shard that names it.

    `shards` has a list for each shard: the starts of the names of its
    test cases, as `day::`. A case that no shard names fails the test.
    """
    arms = ["%s) shard=%d ;;" % ("|".join([start + "*" for start in starts]), n) for n, starts in enumerate(shards)]
    arms.append("*) echo \"$name is in no shard of %s: add it to apart\"; return 1 ;;" % name)
    return "case \"$name\" in " + " ".join(arms) + " esac"

def _runner(ctx, test, apart, assign = _IN_TURN):
    """The script of `_RUN` for `test`, as the rule's executable."""
    executable = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.write(
        output = executable,
        content = _RUN.format(test = test[DefaultInfo].files_to_run.executable.short_path, apart = 1 if apart else 0, assign = assign),
        is_executable = True,
    )
    return executable

def _browser_test_impl(ctx):
    test = ctx.attr.test
    executable = _runner(ctx, test, ctx.attr.apart, ctx.attr.assign)
    runfiles = ctx.runfiles(files = [executable, test[DefaultInfo].files_to_run.executable]).merge(test[DefaultInfo].default_runfiles)
    # Chrome talks to the server over the loopback interface.
    requirements = {"requires-network": ""}
    if ctx.attr._renderer[RendererInfo].name == "gpu":
        # The way to the GPU worker. Bazel chooses a test's strategy by
        # its mnemonic, TestRunner for every test, and by its execution
        # requirements. .bazelrc's gpu_worker config tries `sandboxed`
        # first and `remote` second; `sandboxed` declines a test that
        # may not be sandboxed, so this one goes to the worker and every
        # other test stays here. Outside that config Bazel runs it here,
        # where the gpu renderer refuses to start (browser/src/lib.rs).
        requirements["no-sandbox"] = "1"
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        testing.ExecutionInfo(requirements),
        test[RunEnvironmentInfo],
    ]

_browser_test = rule(
    implementation = _browser_test_impl,
    test = True,
    attrs = {
        "test": attr.label(mandatory = True, executable = True, cfg = "target"),
        "apart": attr.bool(doc = "Whether each shard runs its share of the test cases."),
        "assign": attr.string(default = _IN_TURN, doc = "Shell that sets `shard` for the test case `name`."),
        "_renderer": attr.label(default = "//gallery:renderer"),
    },
)

def _native_test_impl(ctx):
    test = ctx.attr.test
    executable = _runner(ctx, test, False)
    runfiles = ctx.runfiles(files = [executable, test[DefaultInfo].files_to_run.executable]).merge(test[DefaultInfo].default_runfiles)
    requirements = {}
    if ctx.attr._renderer[RendererInfo].name == "gpu":
        # To the GPU worker, as a browser_test goes (`_browser_test_impl`).
        requirements["no-sandbox"] = "1"
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        testing.ExecutionInfo(requirements),
        test[RunEnvironmentInfo],
    ]

_native_test = rule(
    implementation = _native_test_impl,
    test = True,
    attrs = {
        "test": attr.label(mandatory = True, executable = True, cfg = "target"),
        "_renderer": attr.label(default = "//gallery:renderer"),
    },
)

# What an action that draws holds of the GPU's memory at most, MiB, when
# it does not say (`gpu_mib`): a page at the gallery's size holds 350 to
# 790 MiB in its Chrome's GPU process, and the driver holds a quarter
# more than it counts to a process.
GPU_MIB = 1024

# What an action says it holds when it takes much of the GPU's
# host-visible memory, MiB: more than half of what the smallest worker
# shares out (7808 MiB of a GPU of 8 GiB, tools/keeper/src/setup.sh), so
# that the scheduler runs one such action at a time there, and two on a
# GPU of 12 GiB. It is not what the action holds of the GPU's memory.
#
# An NVIDIA driver gives host-visible memory of the GPU from the BAR1
# window, 256 MiB for all processes, and the scheduler does not count
# it. Firefox's WebGPU refuses memory when 120 MiB of the window is
# held (browser/src/firefox.rs, `BAR1_MOST`). Measured on the worker,
# 2026-12-11, over the 16 to 27 MiB that four Chrome actions hold: a
# Firefox with the page 24 MiB, //native:drawn_test 45 MiB,
# //native:panel_test 16 MiB. A Firefox beside two programs, or two
# beside one, has no room; a Firefox beside one program has.
HOST_VISIBLE_MIB = 4000

def gpu_properties(gpu_mib):
    """The execution properties of an action that holds `gpu_mib` MiB of
    the GPU's memory at most. The worker's scheduler takes that from the
    memory it has while the action runs, and holds an action back while
    the rest is less (tools/keeper/src/nativelink.json5): an action
    never runs out of memory because of the actions beside it.
    `browser` fails a test whose Chromes hold more than it said
    (`EZFS_GPU_MIB`)."""
    return {"gpu_mib": str(gpu_mib)}

def native_test(name, env, size = "medium", tags = [], gpu_mib = HOST_VISIBLE_MIB, **kwargs):
    """A Rust test that runs the native program (//native), drawing with
    the renderer of --//gallery:renderer: under `gpu` on the GPU worker's
    own Vulkan driver, the third kind of action that goes there, which
    the user allowed on 2026-12-02 (README, "The GPU worker"); under
    `software` here, on SwiftShader. Never on the bench worker or the
    Mac: the shared pool only.

    The action carries what its runfiles are, and nothing else: the
    test's `data`. `kwargs` are those of `rust_test`.

    Args:
      name: the test.
      env: the test's environment.
      size: the test's size.
      tags: the test's tags.
      gpu_mib: the GPU memory the test holds at most, MiB (`gpu_properties`);
        `HOST_VISIBLE_MIB` by default, for the program's host-visible memory.
      **kwargs: passed to rust_test.
    """
    rust_test(
        name = name + "_binary",
        env = renderer_env(env),
        tags = ["manual"],
        **kwargs
    )
    _native_test(
        name = name,
        test = ":" + name + "_binary",
        size = size,
        tags = tags,
        exec_properties = gpu_properties(gpu_mib),
    )

POOLS = ["shared", "bench", "mac"]

# A test for the Mac names the server it starts as any other does; built
# for the Mac it is `//server:portable`, without the site, which comes
# beside it built here (tools/mac_worker/defs.bzl): for each server, the
# site it serves.
_MAC_SERVERS = {
    "//server:packed": ["//web:packed_site", "//web:terrain_tars"],
    "//server": ["//web:packed_site", "//web:terrain_tars", "//web:bench_scenes"],
}

def _mac_browser_test(name, env, size, tags, shard_count, apart, data, **kwargs):
    """`browser_test` for the Mac: its program and server built for the
    Mac, the rest for here; see tools/mac_worker/defs.bzl."""
    programs = []
    here = []
    for label in data:
        if label in _MAC_SERVERS:
            programs.append("//server:portable")
            here.extend(_MAC_SERVERS[label])
            env = {key: value.replace("$(rootpath %s)" % label, "$(rootpath //server:portable)") for key, value in env.items()}
            env["SITE_TARS"] = "$(rootpaths //web:terrain_tars)"
        else:
            here.append(label)
    rust_test(
        name = name + "_binary",
        env = renderer_env({}),
        tags = ["manual"],
        **kwargs
    )
    mac_test(
        name = name,
        test = ":" + name + "_binary",
        programs = programs,
        data = here,
        env = env,
        size = size,
        # Nothing in //... needs the Mac.
        tags = depset(tags + ["manual"]).to_list(),
        shard_count = apart or shard_count,
        apart_script = _RUN.replace("{apart}", "1").replace("{assign}", _IN_TURN) if apart else "",
    )

def browser_test(name, env, size = "medium", tags = [], pool = "shared", shard_count = None, apart = None, gpu_mib = GPU_MIB, **kwargs):
    """A Rust test that drives Chrome, with the renderer of --//gallery:renderer.

    Under `gpu` it runs on the GPU worker. `kwargs` are those of
    `rust_test`; `env` gains RENDERER, which `browser::Renderer::of_test`
    reads.

    A test for the user's Mac says `pool = "mac"`: built for the Mac,
    run there, with `--config=mac`, and `manual` (README, "The Mac
    worker"; tools/mac_worker/defs.bzl).

    A timing run says `pool = "bench"`: it runs on the bench worker, a
    machine of its own that runs one action at a time, and only with
    `--config=bench`, which sends the build's remote work there
    (tools/keeper/src/pool.rs). Bazel cannot route one action of a build
    to another executor, nor does it show the keeper an action's
    execution properties before its inputs are uploaded, so the pool is
    the build's, and the test holds itself to it: on the shared worker it
    fails at once and says to add the flag, and anything else on the
    bench worker fails the same way (`browser::check_pool`).

    Args:
      name: the test.
      env: the test's environment.
      size: the test's size.
      tags: the test's tags.
      pool: "shared", or "bench" for a timing run.
      shard_count: how many actions the test is run in, if more than one.
        The test shares its work among them itself (`TEST_SHARD_INDEX`).
      apart: how many test cases the binary has, for a test that has
        more than one: each is then run in an action of its own (this
        is its `shard_count`), with its own Chrome. Or a list for each
        action, of the starts of the names of its test cases, as
        `["day::", "memory::"]`: for a test whose cases take unequal
        times, so that each action takes about the same.
      gpu_mib: the GPU memory one action of the test holds at most, MiB
        (`gpu_properties`): 1.3 times what the Chromes of its largest
        action hold together, as `--test_env=EZFS_GPU_PEAK=1
        --test_arg=--nocapture` prints for each.
      **kwargs: passed to rust_test.
    """
    if apart and shard_count:
        fail("browser_test %s: apart and shard_count: apart sets shard_count" % name)
    if pool not in POOLS:
        fail("browser_test %s: pool = %r: the pools are %s" % (name, pool, ", ".join(POOLS)))
    shards = apart if type(apart) == "list" else None
    apart = len(shards) if shards else apart
    if pool == "mac":
        if shards:
            fail("browser_test %s: a Mac test's cases go to its actions in turn" % name)
        _mac_browser_test(name, env, size, tags, shard_count, apart, kwargs.pop("data", []), **kwargs)
        return
    if pool != "shared":
        env = dict(env, EZFS_POOL_WANTED = pool)
    env = dict(env, EZFS_GPU_MIB = str(gpu_mib))
    rust_test(
        name = name + "_binary",
        env = renderer_env(env),
        # Run through :name, not by itself.
        tags = ["manual"],
        **kwargs
    )
    _browser_test(
        name = name,
        test = ":" + name + "_binary",
        size = size,
        tags = tags,
        shard_count = apart or shard_count,
        apart = bool(apart),
        assign = _assign(name, shards) if shards else _IN_TURN,
        exec_properties = gpu_properties(gpu_mib),
    )
