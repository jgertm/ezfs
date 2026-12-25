//! Recorded flights: what an aircraft sent of its own flight, as ADS-B
//! receivers wrote it down, made into a path that can be flown. Pure
//! functions over plain data; nothing here asks a server for anything.
//! README.md has the steps and their limits.

pub mod archive;
pub mod chain;
pub mod fetch;
pub mod legs;
pub mod link;
pub mod path;
pub mod trace;
pub mod weather;

/// One foot, one knot and one foot a minute, in SI units.
pub const FOOT: f64 = 0.3048;
pub const KNOT: f64 = 1852.0 / 3600.0;
pub const FOOT_A_MINUTE: f64 = FOOT / 60.0;

/// The seconds of a UTC day.
pub const DAY: f64 = 86_400.0;
