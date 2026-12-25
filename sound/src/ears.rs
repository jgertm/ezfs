//! All that is heard in one output: the aircraft's own sound, and that of
//! another one near it. The other's comes through the air as a gun's does,
//! and thus through the canopy to a listener inside. While there is none,
//! it costs nothing.

use crate::{Synth, Voices, Volume};

/// The most samples at a time.
const BLOCK: usize = 256;

/// How long the other one's sound takes to come and go, s: no click where
/// one becomes the nearest.
const COMES: f64 = 0.06;

/// Another aircraft: its voices for the same listener outside, and how much
/// of them is heard, 0 to 1.
#[derive(Clone, Copy, Default)]
pub struct Other {
    pub voices: Voices,
    pub level: f64,
}

pub struct Ears {
    own: Box<Synth>,
    other: Box<Synth>,
    volume: Volume,
    rate: f64,
    /// How much of the other one is heard now.
    level: f64,
}

impl Ears {
    pub fn new(rate: f64) -> Ears {
        Ears { own: Box::new(Synth::new(rate)), other: Box::new(Synth::new(rate)), volume: Volume::new(rate), rate, level: 0.0 }
    }

    /// Makes output, heading for these voices and this volume.
    pub fn render(&mut self, own: &Voices, other: &Other, volume: f64, out: &mut [f32]) {
        for out in out.chunks_mut(BLOCK) {
            let mut outside = [0.0; BLOCK];
            let follow = 1.0 - (-(out.len() as f64) / (COMES * self.rate)).exp();
            let next = self.level + follow * (other.level - self.level);
            let next = if other.level == 0.0 && next < 1e-4 { 0.0 } else { next };
            let outside = if self.level > 0.0 || next > 0.0 {
                let outside = &mut outside[..out.len()];
                self.other.render(&other.voices, outside);
                let step = (next - self.level) / outside.len() as f64;
                for (n, o) in outside.iter_mut().enumerate() {
                    *o *= (self.level + step * (n + 1) as f64) as f32;
                }
                &*outside
            } else {
                &[]
            };
            self.level = next;
            self.own.render_in(own, outside, out);
            self.volume.apply(out, volume);
        }
    }
}
