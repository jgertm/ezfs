//! Deterministic noise for the simulator and the renderer.
//!
//! Each stream has a stable identifier and version. Its key combines these values with the world seed.
//! Use `volume`, `surface`, or `layered` for spatial coordinates. Use `epochs` for fields that change with time.
//! See the crate README for the coordinate system and CPU/GPU contract.
//!
//! ```
//! use noise::{Point, TURBULENCE, fractal, gradient, volume};
//! # let ecef = glam::DVec3::new(-2.7e6, -4.3e6, 3.85e6);
//! // Four octaves of gradient noise in cells 300 m across.
//! let gust = fractal(gradient, TURBULENCE.key(), Point::new(volume(ecef, 300.0)), 4, 0.5);
//! # assert!(gust.abs() < 1.1);
//! ```
//!
//! The flight model can use this crate without a browser or GPU.

mod field;
mod hash;
mod lattice;
mod stream;
mod time;

pub use field::{fractal, gradient, value};
pub use hash::xxh32;
pub use lattice::{Point, layered, surface, timed, volume};
pub use stream::{
    HOUSE_FORM, CONTAINER_STORAGE, BUILDING_LOOK, BUILDING_MATERIALS, BUILDING_WINDOWS, CLOUD_COVER, CLOUD_SHAPE, COMBAT_FIELD, COMBAT_LOOK, COMBAT_PILOT, ENGINE_MISSES, ENGINE_SOUND, GROUND_COVER, GROUND_DETAIL, GUN_DISPERSION, GUN_RATE, INDUSTRIAL_SITE, Key, LEARNER, LESSON_START, LIGHT_COLOUR, LIGHT_PHASE, PARKED_AIRCRAFT, RAIN_DROPS, STREAMS, Stream, TURBULENCE, TRAFFIC, TURBINE_PHASE, WAVE_PHASE, VEGETATION, WORLD_SEED, wgsl,
};
pub use time::{Epoch, advected, blended, epochs};
