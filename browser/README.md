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
