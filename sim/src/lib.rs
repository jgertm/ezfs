//! Flight dynamics for a single aircraft. Pure functions over plain data:
//! `step` takes an aircraft, a state and controls and returns the next state.

pub mod aero;
pub mod aircraft;
pub mod dynamics;
pub mod ground;
pub mod state;
pub mod telemetry;

pub use aircraft::Aircraft;
pub use dynamics::{DT, advance, step};
pub use state::{Controls, State};
pub use telemetry::{Telemetry, telemetry};
