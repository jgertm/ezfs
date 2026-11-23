//! Flight dynamics for a single aircraft. Pure functions over plain data:
//! `step` takes an aircraft, the terrain, a state and controls and returns
//! the next state.

pub mod aero;
pub mod aircraft;
pub mod dynamics;
pub mod geodesy;
pub mod ground;
pub mod state;
pub mod telemetry;

pub use aircraft::Aircraft;
pub use dynamics::{DT, step};
pub use geodesy::{Geodetic, Terrain};
pub use state::{Controls, State};
pub use telemetry::{Telemetry, telemetry};
