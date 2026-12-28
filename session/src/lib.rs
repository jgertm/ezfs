//! A session of flying: where flights start (`airport`), the whole state
//! of one and how a frame advances it (`flight`), and a pilot who flies
//! it from the keyboard (`pilot`); why one crashed (`cause`) and how that is
//! shown (`ending`); what a load does to the pilot's sight (`eyes`); the airports flights can start at
//! (`index`); what a flight sounds like (`sound`); a flight carried across a reload
//! of the page (`snapshot`); the first-flight tutorial (`tutorial`)
//! and its coach to a runway (`arrival`);
//! a flight taken to another place (`teleport`). Pure functions over plain data, with
//! no browser in them: the page (`app/`) calls `flight::tick` once a
//! frame, and so do the tests here, which fly whole take-offs on the
//! build machine in milliseconds.

pub use airfield::{airport, index};

pub mod arrival;
pub mod auto_rudder;
pub mod rotorcraft;
pub mod cause;
pub mod coach;
pub mod ending;
pub mod eyes;
pub mod flight;
pub mod panel;
pub mod pilot;
pub mod snapshot;
pub mod sound;
pub mod trimming;
pub mod tutorial;

pub mod actions;
pub mod autopilot;
pub mod autothrottle;
pub mod flaps_up;
pub mod fms;
pub mod head;
pub mod level_trim;
pub mod look;
pub mod observer;
pub mod stall;
pub mod stops;
pub mod teleport;
