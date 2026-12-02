//! Sound in a native program: none yet. The page's sound is the `sound`
//! crate's synthesiser in an AudioWorklet; a native program would run
//! the same synthesiser on an audio thread (README, "Native").

use crate::platform::Window;

pub struct Audio;

impl Audio {
    pub fn new(_: &Window, _: bool, _: f64) -> Audio {
        Audio
    }

    pub fn set_aircraft(&mut self, _: &sim::Aircraft, _: &str) {}

    pub fn toggle_mute(&mut self) {}

    pub fn frame(&mut self, _: &sound::Inputs, _: bool) {}
}
