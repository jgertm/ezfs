//! Air Combat, the game's second mode: a fixed set of floating targets
//! near an airport, shot down with the aircraft's own guns. README.md
//! beside this crate has the rules.
//!
//! - `field`: where the targets float and where the aircraft starts,
//!   from the place, the ground and the world's seed.
//! - `round`: the round itself, `Combat`, and how a frame advances it
//!   (`round::tick`): the guns, the rounds in flight, hits, the score.
//! - `sight`: where the rounds would go if they were fired now.
//!
//! Plain data and pure functions, in simulation time. Nothing here
//! draws or makes a sound.

pub mod field;
pub mod round;
pub mod sight;

pub use round::{BONUS, Combat, Event, Flown, Happened, Kind, Over, PAR, Puff, Shot, Smoke, Target, begin, next_target, rehearse, tick};
