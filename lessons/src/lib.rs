//! Lessons in basic fighter manoeuvres: short ones, each flown against an
//! enemy that makes the situation the manoeuvre is for. README.md beside
//! this crate has the list.
//!
//! - `limits`: what the aircraft can do, from its own model.
//! - `situation`: where the two aircraft are to each other.
//! - `script`: what the enemy does.
//! - `plan`: the lessons as data, step by step.
//! - `guide`: where to fly to now, and what is drawn of it in the world.
//! - `coach`: what of height, airspeed and nose is off, and what to do.
//! - `broke`: how the player flew the break turn.
//! - `run`: a lesson under way, a frame at a time.
//! - `words`: what the learner reads, from `lessons.md`.
//!
//! Plain data and pure functions. Units are SI.

pub mod broke;
pub mod coach;
pub mod guide;
pub mod limits;
pub mod plan;
pub mod run;
pub mod script;
pub mod situation;
pub mod words;

pub use plan::{LESSONS, Lesson, Step};
pub use run::{Run, advance, begin, told};
