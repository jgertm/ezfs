//! Air Combat, the game's second mode: floating targets
//! near an airport and waves of enemy aircraft, shot down with the aircraft's own guns. README.md
//! beside this crate has the rules.
//!
//! - `field`: where the targets float and where the aircraft starts,
//!   from the place, the ground and the world's seed.
//! - `round`: the round itself, `Combat`, and how a frame advances it
//!   (`round::tick`): the guns, the rounds in flight, hits, the score.
//! - `enemy`: an enemy aircraft and the pilot who flies it.
//! - `health`: what the enemies' rounds do to the player, and how it heals.
//! - `heard`: what a listener hears of it.
//! - `look`: what one aircraft sees of another.
//! - `radar`: where a target is from the aircraft, and which way it goes.
//! - `sight`: where the rounds would go if they were fired now.
//!
//! Plain data and pure functions, in simulation time. Nothing here
//! draws, or makes samples.

pub mod enemy;
pub mod field;
pub mod health;
pub mod heard;
pub mod look;
pub mod radar;
pub mod round;
pub mod sight;

pub use heard::{Listener, heard, passing};
pub use round::{BONUS, Combat, Event, Flown, Happened, Kind, Over, PAR, Puff, Shot, Smoke, Sweep, Target, Wound, begin, duel, fights, next_target, outward, rehearse, suffered, tick};
