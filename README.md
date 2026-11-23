<img src="assets/icon.svg" width="64" height="64" alt="">

# flightsim

A flight simulator that runs in the browser. Rust compiled to WebAssembly,
drawn with wgpu (WebGPU, falling back to WebGL2), built with Bazel.

## Running

The only prerequisite is [bazelisk](https://github.com/bazelbuild/bazelisk);
the Rust and C toolchains are downloaded by Bazel.

    tools/ibazel run //server     # dev server with hot reload, port 8765
    bazelisk test //...           # scripted flights through the flight model

`tools/ibazel run //server -- 9000` picks another port. The server listens
on all interfaces.

## Hot reload

`tools/ibazel` rebuilds on every save and tells the server, which tells
the browser what changed:

| Change | Effect |
|---|---|
| `assets/aircraft/*.toml` | swapped into the running flight |
| `render/shaders/*.wgsl` | pipelines rebuilt; errors shown on the page |
| Rust code, `index.html` | page reloads and the flight resumes where it was |

Builds with `-c opt` embed the assets and leave hot reload out.

## World

The earth is the WGS84 ellipsoid, and the simulation runs in earth-centred
coordinates with heights above the ellipsoid treated as above sea level.
There is no terrain yet: the ground is the bare ellipsoid, with a
placeholder runway where Palo Alto's (KPAO) runway 31 is.

## Layout

| Path | What |
|---|---|
| `sim/` | Flight model: pure functions over plain data, no browser dependencies |
| `render/` | wgpu renderer and WGSL shaders |
| `app/` | Browser entry point: input, HUD, hot reload |
| `server/` | Dev server |
| `assets/aircraft/` | Aircraft definitions: flight model coefficients and shape |

`Cargo.toml` files exist for dependency resolution and rust-analyzer. After
changing dependencies, repin with `CARGO_BAZEL_REPIN=1 bazelisk build //...`.
