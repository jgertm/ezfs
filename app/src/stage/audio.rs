//! No sound in the native scene program (`//app:stage_native`):
//! `app/src/native/audio.rs` is the native program's.

use crate::platform::Window;

pub struct Audio;

pub const FILM_RATE: u32 = 48_000;

impl Audio {
    pub fn new(_: &Window, _: bool, _: f64) -> Audio {
        Audio
    }

    pub fn set_aircraft(&mut self, _: &sim::Aircraft, _: &str) {}

    pub fn toggle_mute(&mut self) {}

    pub fn listen(&mut self, samples: usize) -> Vec<f32> {
        vec![0.0; samples]
    }

    pub fn on(&self) -> bool {
        false
    }

    pub fn frame(&mut self, _: &sound::Inputs, _: Option<&(sound::Inputs, f64)>, _: f64, _: bool) {}
}
