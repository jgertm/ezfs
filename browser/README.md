# Browser tests

A browser test drives the shipped page in a pinned headless Chrome (`third_party/chrome`).
Chrome draws on SwiftShader, a software Vulkan. 
| Test | Runs in `bazelisk test //...` |
|---|---|
| Tests of a shader, of the deployment Worker, and of pages without the simulator | Yes |
| Tests that start the simulator, with the tag `needs-gpu` | No |

SwiftShader needs 45 to 100 seconds for the first settled picture of the simulator, with stalls of 15 to 27 seconds.
The page reports a failure after 15 seconds without a frame.
A test that starts the simulator thus needs a GPU. Give it `tags = NEEDS_GPU`. No machine runs these tests now.

- Use a [headless test](../app/headless/README.md) for a behaviour that does not need a browser.
- Declare the test with `browser_test` from `gallery/browser.bzl`. With `--config=rbe`, the test runs on BuildBuddy, [without the sandbox of Chrome](../tools/buildbuddy/README.md#remote-execution). On this machine, Chrome keeps its sandbox.
- Declare the processors of the test with `tags = ["cpu:8"]`. The default is 4.

Chrome ends when the process that started it ends, also after a signal. `//browser:ends_test` checks this.
After a signal, the scratch folder `ezfs-chrome-<pid>-<n>` stays in the temporary folder.

`//app:smoke_test` is the smoke test of the shipped page, with the tag `needs-gpu`. It checks that the page starts, draws, flies, and opens its pause menu.
It also checks keys, touch, gamepad, clicks, links, address, reload, storage, and pointer lock.

## Find the cause of a failure

1. Add `--test_output=all --test_arg=--nocapture` to show the output of a test that passes.
2. Set `--test_env=CHROME_LOG=1` to show the standard error of Chrome.
3. Set `--test_env=CHROME_TRACE_SECONDS=60` to write a startup trace to the test outputs.

`//app:ready_test` prints the frames and the fetched files for each second before the flight is ready.

## Sandbox

Chrome needs unprivileged user namespaces for its sandbox. Ubuntu 23.10 and later block them for most programs.
Chrome then ends with "No usable sandbox", and the test names the setting.

1. Read the setting with `sysctl kernel.apparmor_restrict_unprivileged_userns`. The value 1 blocks the user namespaces.
2. To permit them until the next start of the system, run `sudo sysctl kernel.apparmor_restrict_unprivileged_userns=0`.

This permits them for all programs, which removes one protection of the system.
Do not start Chrome without its sandbox. To omit the tests that need Chrome, see the [contributor guide](../CONTRIBUTING.md#tests).

## Limits

Chrome uses Dawn and Tint for WebGPU. No test runs in Firefox, which uses wgpu and naga, or in Safari.
`//render:render_test` writes each draw's shaders with the Metal back end of naga, with the options that Firefox uses on a Mac.
It also finds two faults that the Metal compiler refuses (`packed_casts` and `packed_constants` in `render/src/gpu.rs`):

- A bit cast of a packed vector.
- A module-scope constant that holds a packed vector.

A packed vector is a `vec3f` member of a struct with less than 16 bytes after it.
The Metal compiler is not on Linux, so other faults of that compiler are not found.
