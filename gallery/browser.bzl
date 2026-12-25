"""Tests that drive Chrome, which draws on SwiftShader."""

load("//tools/rust:defs.bzl", "rust_test")

# The tags of a test that starts the simulator's page. SwiftShader takes
# 45 to 100 s to the first settled picture, at 160 by 120 pixels too, and
# stalls for 15 to 27 s in it, past the 15 s after which the page says
# that it stopped (web/page.html, `STOPPED_MS`). Such a test
# needs a GPU, which Chrome does not have here (browser/src/lib.rs), so
# //... leaves it out.
NEEDS_GPU = ["manual", "needs-gpu"]

# The environment of an action that starts Chrome and opens only our own
# pages: as root, which it is on BuildBuddy, Chrome then starts without
# its sandbox (`sandbox`, browser/src/lib.rs). Here it keeps it.
CHROME_ENV = {"CHROME_ROOT_WITHOUT_SANDBOX": "1"}

def chrome_properties(cpu, memory, group = ""):
    """The `exec_properties` of a target whose action starts Chrome on BuildBuddy.

    https://www.buildbuddy.io/docs/rbe-platforms has the names.

    Args:
      cpu: how many processors the action uses.
      memory: how much memory it uses, as "4GB".
      group: the execution group of the action: "test" for a test.
    """
    properties = {
        # Chrome's processes share pictures through /dev/shm, which has
        # 64 MB unless told.
        "shm-size": "1g",
        "EstimatedCPU": str(cpu),
        "EstimatedMemory": memory,
    }
    return {(group + "." if group else "") + key: value for key, value in properties.items()}

# Runs a test binary and writes its test.xml. With `apart` it runs the
# binary's share of its tests: one test case or more to each of Bazel's
# shards, in the order the binary lists them, or each to the shard
# that names it (`_assign`). Bazel makes the test.xml
# of a test that wrote none in a second action.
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
    return [
        DefaultInfo(executable = executable, runfiles = runfiles),
        testing.ExecutionInfo(requirements),
        RunEnvironmentInfo(
            environment = test[RunEnvironmentInfo].environment | CHROME_ENV,
            inherited_environment = test[RunEnvironmentInfo].inherited_environment,
        ),
    ]

_browser_test = rule(
    implementation = _browser_test_impl,
    test = True,
    attrs = {
        "test": attr.label(mandatory = True, executable = True, cfg = "target"),
        "apart": attr.bool(doc = "Whether each shard runs its share of the test cases."),
        "assign": attr.string(default = _IN_TURN, doc = "Shell that sets `shard` for the test case `name`."),
    },
)

def browser_test(name, env, size = "medium", tags = [], shard_count = None, apart = None, **kwargs):
    """A Rust test that drives Chrome. `kwargs` are those of `rust_test`.

    Args:
      name: the test.
      env: the test's environment.
      size: the test's size.
      tags: the test's tags.
      shard_count: how many actions the test is run in, if more than one.
        The test shares its work among them itself (`TEST_SHARD_INDEX`).
      apart: how many test cases the binary has, for a test that has
        more than one: each is then run in an action of its own (this
        is its `shard_count`), with its own Chrome. Or a list for each
        action, of the starts of the names of its test cases, as
        `["day::", "memory::"]`: for a test whose cases take unequal
        times, so that each action takes about the same.
      **kwargs: passed to rust_test.
    """
    if apart and shard_count:
        fail("browser_test %s: apart and shard_count: apart sets shard_count" % name)
    # SwiftShader draws on several cores at once.
    cpus = [tag.removeprefix("cpu:") for tag in tags if tag.startswith("cpu:")]
    if not cpus:
        cpus = ["4"]
        tags = tags + ["cpu:4"]
    shards = apart if type(apart) == "list" else None
    apart = len(shards) if shards else apart
    rust_test(
        name = name + "_binary",
        env = env,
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
        exec_properties = chrome_properties(cpus[0], "4GB", group = "test"),
    )
    if "needs-gpu" in tags:
        # Compiled by //..., though not run.
        native.filegroup(
            name = name + "_compiled",
            testonly = True,
            srcs = [":" + name + "_binary"],
        )
