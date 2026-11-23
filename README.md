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

The simulator is meant to cover the whole earth, so positions and heights
follow geodetic standards, and data in any other reference is converted
when it is built, never used as if it were the same.

- **Positions** are in WGS 84, specifically ITRF2014 at epoch 2010.0, which
  WGS 84 (G2139) matches to centimetres. The simulation runs in its
  earth-centred axes (ECEF).
- **Heights** are above the WGS 84 ellipsoid. Terrain tiles store them and
  the flight model integrates them.
- **Sea level** is the EGM2008 geoid, which lies up to about a hundred
  metres above or below the ellipsoid (32 m below it around San
  Francisco). Altitude, on the altimeter and for air density, is height
  above the geoid. The simulator loads the geoid as
  `assets/geoid/egm2008.geoid`, a 5 arc-minute grid that the build checks
  is within 0.5 m of the published 2.5 arc-minute model everywhere.

Source data is in various datums, and the tile build converts it:

| Source | Datum | Conversion |
|---|---|---|
| USGS 3DEP positions | NAD 83(2011) | Helmert transformation published by the US National Geodetic Survey, about 1.4 m in California |
| USGS 3DEP heights | NAVD 88 | plus GEOID18 gives the NAD 83 ellipsoid height; the same transformation then gives the WGS 84 one |
| ETOPO 2022 positions | WGS 84 | none |
| ETOPO 2022 heights | EGM2008 | plus the EGM2008 geoid height |

One thing follows from this that is true of the real world too: published
US airport elevations are NAVD 88 heights, and the zero of NAVD 88 is
about a metre below the global geoid on the Pacific coast, so the
altimeter reads about a metre less than the published figure there.

Still simplified: gravity is a constant 9.80665 m/s² along the ellipsoid's
normal, the earth's rotation is ignored, and the atmosphere model stops at
the troposphere. The simulator does not use terrain yet: its ground is the
sea, with a placeholder runway where Palo Alto's (KPAO) runway 31 is.

## Terrain tiles

    bazelisk build //assets/terrain:terrain            # every tile, and the index
    bazelisk build //assets/terrain:bay_area_preview   # shaded relief maps, PNG
    bazelisk build //assets/terrain:world_preview

Tiles are a quadtree over latitude and longitude: level 0 is two tiles of
180 degrees, and each level halves the size. A tile is a 257 x 257 grid
whose edge samples are shared with its neighbours. Each sample has a
height and a water fraction, from none to all; where there is water the
height is that of its surface. The file format is described in
`terrain/src/codec.rs`.

Tiles are published in sets. A set is every tile from a list of root tiles
down to a leaf level, and sets may not overlap, so coverage of any shape
and depth is a list of sets: a coarse one for the whole world, regions
below it, finer patches below those. `//assets/terrain:terrain` builds the
index of all sets, `terrain.json`, which says which tiles exist and where
their files are; the build fails if two sets claim the same tile. A new
set's roots belong one level below the leaves of the set above it, so that
every tile has a parent.

There are two sets:

- `world`: the whole earth from level 0 to level 7, about 600 m between
  samples, 43,690 files and 850 MB. From the ETOPO 2022 relief model
  (1.6 GB, pinned in `third_party/noaa_etopo`), which is already in WGS 84
  and EGM2008. It gives the sea floor under the oceans, so the build
  first finds the open ocean, as every cell at or below sea level that
  connects to the open sea, and puts it at sea level. Basins below sea
  level that are cut off from the sea, such as Death Valley, stay dry.
  Lakes are dealt with below.
- `bay_area`: nine root tiles at level 8, one level below the world's
  leaves, cut down to level 13 (about 10 m between samples): 12,285 files
  and 230 MB. From USGS 3DEP elevation data (2.3 GB, pinned in
  `third_party/usgs_3dep`), converted to WGS 84 as described above with
  the geoid models pinned in `third_party/geoids`. 3DEP marks water with a
  height of exactly zero; the tiles put it at sea level. Where 3DEP has no
  data, east of 121 west and out to sea, heights come from ETOPO.

A set is built in blocks, one action each, and the files of a block live
in one directory under `bazel-bin/assets/terrain`:
`<set>_<block level>_<x>_<y>/<level>/<x>/<y>.ter`. The world's blocks are
at level 3, and its three levels above that are in
`world_top_0_<x>_<y>`.

ETOPO also gives the bed, not the surface, of a few lakes, and nothing in
it says which. The build settles that with Natural Earth's lake outlines
(pinned in `third_party/natural_earth`): inside an outline the model
should be level at its lowest. A lake that is not must have its surface
height in `assets/terrain/lake_surfaces.toml`, with a source, and its
basin is filled to that height; otherwise the build fails and names the
lake. The table holds the Great Lakes, Lake Baikal, the Caspian Sea,
Baker Lake and two sea-level lagoons.

Water is marked where the sources say there is water: the open ocean and
the lakes in that table for ETOPO, and everything 3DEP marks. A lake that
ETOPO has at its surface is at the right height but not marked as water,
because nothing in ETOPO says it is one.

What the lake check cannot catch: a lake with no outline, which means small ones
and, as it turned out, the Caspian, which is in the table by hand; and a
lake whose bed is itself flat, which looks like a surface and is wrong by
the lake's depth. Two valley reservoirs are listed as left alone without
having been checked.

## Layout

| Path | What |
|---|---|
| `sim/` | Flight model: pure functions over plain data, no browser dependencies |
| `geodesy/` | The ellipsoid, coordinate conversions and reference frame transformations |
| `terrain/` | Terrain tile and geoid model formats; Bazel rules for building them |
| `tiler/` | Build tool that cuts elevation data into tiles and builds the geoid model |
| `render/` | wgpu renderer and WGSL shaders |
| `app/` | Browser entry point: input, HUD, hot reload |
| `server/` | Dev server |
| `assets/aircraft/` | Aircraft definitions: flight model coefficients and shape |
| `assets/terrain/` | The tile sets and their index |
| `assets/geoid/` | The sea-level model |
| `third_party/usgs_3dep/` | Bazel module declaring the source elevation downloads |
| `third_party/geoids/` | Bazel module declaring the geoid model downloads |
| `third_party/noaa_etopo/` | Bazel module declaring the global relief model download |
| `third_party/natural_earth/` | Bazel module declaring the lake outline download |
| `assets/aircraft/c172sp/` | Cessna 172S: sourced airframe data, a model built by Blender, handbook performance data |
| `tools/blender/` | Pinned Blender and the rules that run it on Python model scripts |
| `tools/aircraft/` | Checks for built models and reference data |

## Aircraft models

Aircraft shapes are Python, built into glTF by a pinned Blender that Bazel
downloads; nothing is modelled by hand. `assets/aircraft/README.md` has
the conventions (frames, units, part names, how control surfaces are
described), `tools/blender/README.md` how the build works.

    bazelisk build //assets/aircraft/c172sp:c172sp_preview   # look at it
    bazelisk test //assets/aircraft/...

The renderer does not load these models yet; it still draws boxes.

## Conventions

- **No deferred correctness.** The simulator is meant to become world-wide
  and to fly many kinds of aircraft, supersonic ones included. A shortcut
  that is only right for one region or one flight regime, such as treating
  two datums as the same, is fixed when it is found, not noted for later.
  What remains simplified is listed under World.
- **Command lines.** Every binary parses its arguments with a command-line
  library: `clap` in Rust. No hand-written argument parsing.
- **Builds.** Everything is a Bazel target, data included. Source data is
  downloaded by Bazel, pinned by checksum, and never committed.

`Cargo.toml` files exist for dependency resolution and rust-analyzer. After
changing dependencies, repin with `CARGO_BAZEL_REPIN=1 bazelisk build //...`.
