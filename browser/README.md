# Browser tests

A browser test drives the shipped page in a pinned browser. It runs on the rented GPU worker by default.
See the [build rules](../CLAUDE.md#running) for the worker and the software renderer.

| Term | Meaning |
|---|---|
| Browser engine | The WebGPU implementation and the shader compiler of a browser. |
| Smoke test | A short test that the page starts, draws, flies, and opens its pause menu. |

## Browsers

| Browser | Driver | WebGPU | Shader compiler | Renderers |
|---|---|---|---|---|
| Chrome 158 (`third_party/chrome`) | `Chrome`, DevTools protocol | Dawn | Tint | `gpu`, `software` |
| Firefox 162 (`third_party/firefox`) | `Firefox`, WebDriver BiDi | wgpu | naga | `gpu` only |

A test that runs in more than one browser uses the `Page` trait.
Firefox has no software adapter, so its test runs only on the GPU worker.
Only `//app:firefox_smoke_test` carries Firefox. Other browser tests send only Chrome to the worker.

## Smoke tests

`page::starts` in `app/tests/page.rs` holds the checks that each browser engine must pass.

| Test | Browser | Checks |
|---|---|---|
| `//app:smoke_test` | Chrome | Keys, touch, gamepad, clicks, links, address, reload, storage, pointer lock, and `page::starts` |
| `//app:firefox_smoke_test` | Firefox | `page::starts`, and the GPU memory that Firefox holds |

Both tests are in `bazelisk test //...`.

1. Run `bazelisk test //app:smoke_test //app:firefox_smoke_test`.
2. Add `--test_output=all --test_arg=--nocapture` to show the adapter and the GPU memory.
3. Set `--test_env=FIREFOX_LOG=1` to show the standard error of Firefox.

## Worker load

Each Chrome on the GPU worker prints one line when it ends: `The worker while this Chrome ran`.
The line shows the load of the worker container during that Chrome, in total and in the worst second.

| Part | Meaning |
|---|---|
| `CPUs busy` | CPU time that the container used, divided by the elapsed time |
| `tasks waited for a CPU` | Share of the time in which a task was ready and had no CPU |
| `for the disk` | Share of the time in which a task waited for the disk |
| `for memory` | Share of the time in which a task waited for memory |
| `stopped by the CPU quota` | Share of the time in which the kernel stopped the container |
| `threads blocked in the kernel` | Largest number of threads in state `D`, with the three most frequent thread names |

Use `--test_output=all --test_arg=--nocapture` to show the line for a test that passes.
Read the line first when a test is slow on the worker. A page that is slow with idle CPUs waits for a different resource.
`//app:ready_test` also prints the frames and the fetched files for each second before the flight is ready.

## Limits

The GPU worker runs Linux. Firefox on Linux draws on Vulkan, and Firefox on a Mac draws on Metal.
The smoke test thus cannot find a fault of the Metal back end of naga or of the Metal compiler.
`//render:render_test` writes each draw's shaders with the Metal back end of naga, with the options that Firefox uses.
It also finds two faults that the Metal compiler refuses (`packed_casts` and `packed_constants` in `render/src/gpu.rs`):

- A bit cast of a packed vector.
- A module-scope constant that holds a packed vector.

A packed vector is a `vec3f` member of a struct with less than 16 bytes after it.
The Metal compiler is not on Linux, so other faults of that compiler are not found.
Safari has no test, because Safari runs only on macOS.

Firefox needs free host-visible memory on the GPU.
An NVIDIA driver gives this memory from the BAR1 window, which is 256 MiB for all processes on the GPU.
Firefox refuses memory when the processes hold 120 MiB of the window.
The page then reports `Not enough memory left`, reports an invalid buffer, or stops.
`Firefox::launch` reads the window with `nvidia-smi -q`.
It fails before Firefox starts if the window has less than 32 MiB for Firefox, and it names the processes.
The scheduler of the worker does not count the window.
The Firefox test and each native test thus declare `HOST_VISIBLE_MIB` (`gallery/renderer.bzl`).
A worker with 8 GiB then runs one of them at a time. A worker with more memory can run more, and the check can fail there.
Use `ezfs-native --vulkan-memory 30` on the worker to print the memory budgets of the driver.
