//! What `compare` and `guns` share: a sound's third octaves, its picture and
//! its clip for the page, all at one A-weighted level.

use base64::Engine;
use crate::flights::{RATE, spectrogram};
use page::{BANDS, Clip, Look, centre};
use sound::spectrum::a_weight;

/// The A-weighted level the clips are brought to, of full scale.
pub const CLIP: f64 = 0.08;

/// Where a recording and the synthesizer beside it end, Hz: past it a
/// camera's and a video's own sound is most of it. And their samples a second.
pub const END: f64 = 10_000.0;
pub const THIN: usize = 2;
pub const ENDED: u32 = RATE as u32 / THIN as u32;

/// The power in each third octave, and the A-weighted power.
pub fn spectrum(x: &[f32]) -> ([f64; BANDS], f64) {
    const N: usize = 1 << 15;
    let (mut bands, mut weighted) = ([0.0; BANDS], 0.0);
    let frames: Vec<_> = (0..).map(|k| k * N / 2).take_while(|a| a + N <= x.len()).collect();
    for a in &frames {
        for (k, p) in sound::spectrum::power(&x[*a..a + N]).iter().enumerate().skip(1) {
            let f = k as f64 * RATE / N as f64;
            weighted += p * 10f64.powf(a_weight(f) / 10.0) / frames.len() as f64;
            let i = (3.0 * (f / 1000.0).log2()).round() + 16.0;
            if (0.0..BANDS as f64).contains(&i) {
                bands[i as usize] += p / frames.len() as f64;
            }
        }
    }
    (bands, weighted)
}

/// What brings a sound to `CLIP`, and its picture.
pub fn level(x: &[f32]) -> (f64, Look) {
    let (bands, weighted) = spectrum(x);
    let gain = CLIP / weighted.sqrt().max(1e-12);
    // As pressure, at 90 dB(A).
    let shown: Vec<f32> = x.iter().take((SHOWN * RATE) as usize).map(|v| v * (gain * 0.632 / CLIP) as f32).collect();
    let mut png = Vec::new();
    spectrogram(&mut png, &shown, WINDOW, 1024, 300).expect("the spectrogram");
    let look = Look {
        spectrogram: base64::engine::general_purpose::STANDARD.encode(png),
        seconds: shown.len() as f64 / RATE,
        // To a hundredth: more would only make the file longer.
        bands: bands.iter().map(|p| (1000.0 * (p / weighted).max(1e-9).log10()).round() / 100.0).collect(),
    };
    (gain, look)
}

pub fn amplified(x: &[f32], gain: f64) -> Vec<f32> {
    x.iter().take((SHOWN * RATE) as usize).map(|v| sound::synth::limit(*v as f64 * gain) as f32).collect()
}

/// A sound to `END`, at `CLIP`.
pub fn ended(x: &[f32]) -> Clip {
    let x = sound::spectrum::between(&x[..x.len().min((SHOWN * RATE) as usize)], RATE, 0.0, END);
    let gain = CLIP / spectrum(&x).1.sqrt().max(1e-12);
    thinned(&x, |_| gain)
}

/// A flight past a camera to `END`, all of it, at `CLIP` from second to second:
/// a camera follows the level as the aircraft comes and goes.
pub fn passing(x: &[f32]) -> Clip {
    let x = sound::spectrum::between(x, RATE, 0.0, END);
    let gains: Vec<f64> = x.chunks_exact(RATE as usize).map(|x| CLIP / spectrum(x).1.sqrt().max(1e-12)).collect();
    thinned(&x, |i| {
        let at = (i as f64 / RATE - 0.5).clamp(0.0, gains.len() as f64 - 1.0);
        let [a, b] = [at as usize, at.ceil() as usize].map(|k| gains[k].ln());
        (a + at.fract() * (b - a)).exp()
    })
}

fn thinned(x: &[f32], gain: impl Fn(usize) -> f64) -> Clip {
    let made: Vec<f32> = x.iter().enumerate().step_by(THIN).map(|(i, x)| sound::synth::limit(f64::from(*x) * gain(i)) as f32).collect();
    Clip::new(ENDED, &made)
}

/// How far apart two spectra are over 50 Hz to 5 kHz: the root mean
/// square of the bands' differences, dB, their mean taken out.
pub fn apart(a: &[f64], b: &[f64]) -> f64 {
    let d: Vec<f64> = (0..BANDS).filter(|i| (45.0..5500.0).contains(&centre(*i))).map(|i| a[i].max(-50.0) - b[i].max(-50.0)).collect();
    let mean = d.iter().sum::<f64>() / d.len() as f64;
    (d.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / d.len() as f64).sqrt()
}

/// The spectrogram's window, samples: 5.9 Hz, to part a radial's orders.
pub const WINDOW: usize = 8192;

/// The longest part of a clip that is kept, s.
pub const SHOWN: f64 = 6.0;
