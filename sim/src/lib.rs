//! Flight dynamics for a single aircraft. Pure functions over plain data:
//! `step` takes an aircraft, the earth, a state and controls and returns
//! the next state.

pub mod aero;
pub mod aircraft;
pub mod armament;
pub mod atmosphere;
pub mod controls;
pub mod dynamics;
pub mod earth;
pub mod ground;
pub mod jet;
pub mod loading;
pub mod obstacle;
pub mod propulsion;
pub mod section;
pub mod state;
pub mod telemetry;
pub mod vortex;

pub use aircraft::Aircraft;
pub use dynamics::{DT, Rates, rates, step};
pub use ::geodesy;
pub use earth::{Earth, Surface};
pub use geodesy::Geodetic;
pub use state::{Controls, State};
pub use telemetry::{Heard, Powerplant, Telemetry, heard, powerplant, telemetry};
