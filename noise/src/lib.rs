//! Everything random in the world, as pure functions of where and when.
//!
//! Two players at the same place at the same time see the same world,
//! and nothing of it is stored: a random value is
//! `hash(world seed, stream, place, time)`, worked out when it is
//! wanted. There are no random number generators here and there may be
//! none anywhere else: nothing keeps a seed that advances. The README's
//! "Randomness" has the rules; in short:
//!
//! - **One world.** `WORLD_SEED`, a constant.
//! - **Streams.** Each use of randomness has a `Stream` of its own in
//!   the table in `stream.rs`, and gets its `Key` from it.
//! - **Place** is a `Point` of a lattice fixed to the earth: `volume`,
//!   `surface` and `layered` give an ECEF position's lattice
//!   coordinates, and `Point::new` its cell.
//! - **Time** is UTC, in whole-numbered epochs: `epochs`, `blended`,
//!   `advected`, or as a lattice axis with `timed`.
//! - **The hash** is XXH32 of whole numbers, `xxh32`: the same bits on
//!   every CPU and, in `render/shaders/noise.wgsl`, every GPU.
//! - **Fields** between lattice points are `value` and `gradient` noise
//!   and `fractal` sums of them, on two, three or four axes.
//!
//! ```
//! use noise::{Point, TURBULENCE, fractal, gradient, volume};
//! # let ecef = glam::DVec3::new(-2.7e6, -4.3e6, 3.85e6);
//! // Four octaves of gradient noise in cells 300 m across.
//! let gust = fractal(gradient, TURBULENCE.key(), Point::new(volume(ecef, 300.0)), 4, 0.5);
//! # assert!(gust.abs() < 1.1);
//! ```
//!
//! No browser, no GPU: the flight model uses this as the renderer does.

mod field;
mod hash;
mod lattice;
mod stream;
mod time;

pub use field::{fractal, gradient, value};
pub use hash::xxh32;
pub use lattice::{Point, layered, surface, timed, volume};
pub use stream::{
    HOUSE_FORM, CONTAINER_STORAGE, BUILDING_LOOK, BUILDING_MATERIALS, BUILDING_WINDOWS, CLOUD_COVER, CLOUD_SHAPE, ENGINE_SOUND, GROUND_DETAIL, Key, LIGHT_PHASE, STREAMS, Stream, TURBULENCE, TURBINE_PHASE, WAVE_PHASE, VEGETATION, WORLD_SEED, wgsl,
};
pub use time::{Epoch, advected, blended, epochs};
