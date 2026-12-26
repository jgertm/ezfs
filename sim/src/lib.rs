//! Flight dynamics for a single aircraft. Pure functions over plain data:
//! `step` takes an aircraft, the earth, a state and controls and returns
//! the next state.

pub mod aero;
pub mod aircraft;
pub mod armament;
pub mod atmosphere;
pub mod controls;
pub mod convection;
pub mod damage;
pub mod dynamics;
pub mod earth;
pub mod fuel;
pub mod ground;
pub mod gusts;
pub mod helicopter;
pub mod jet;
pub mod turbofan;
pub mod loading;
pub mod mass;
pub mod propulsion;
pub mod section;
pub mod sight;
pub mod solid;
pub mod state;
pub mod steady;
pub mod structure;
pub mod wreck;
pub mod telemetry;
pub mod vortex;
pub mod wind;

pub use aircraft::Aircraft;
pub use damage::{Damage, Part};
pub use dynamics::{DT, Rates, rates, step};
pub use ::geodesy;
pub use earth::{Earth, Surface};
pub use geodesy::Geodetic;
pub use state::{Controls, State};
pub use telemetry::{Heard, Powerplant, Telemetry, heard, powerplant, telemetry};
