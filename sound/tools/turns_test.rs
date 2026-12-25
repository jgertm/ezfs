//! The film of a recording and the simulator by turns, from two tones in
//! place of them: whose turn it is, how loud, and with which picture.

use flights::RATE;
use looks::{ended, level};
use page::{Case, Recorded};
use std::path::PathBuf;
use std::process::Command;
use turns::{TURN, film, turns};

#[allow(dead_code)]
mod flights;
#[allow(dead_code)]
mod looks;
mod turns;

/// The recording's tones and the simulator's, Hz: every moment has its own.
fn tones(real: bool, moment: usize) -> f64 {
    if real { 500.0 + 100.0 * moment as f64 } else { 2000.0 + 100.0 * moment as f64 }
}

fn case(power: &str, place: &str, seconds: f64) -> Case {
    // The simulator's is 26 dB louder.
    let of = |real: bool, size: f64| -> Vec<f32> {
        let at = |i: usize| {
            // Each moment as loud to the ear as the next.
            let f = tones(real, i / (TURN * RATE as usize));
            size * 10f64.powf(-sound::spectrum::a_weight(f) / 20.0) * (std::f64::consts::TAU * f * i as f64 / RATE).sin()
        };
        (0..(seconds * RATE) as usize).map(|i| at(i) as f32).collect()
    };
    let (real, game) = (of(true, 0.05), of(false, 1.0));
    let recorded = Recorded { source: String::new(), recording: ended(&real), synthesizer: ended(&game), look: level(&real).1, there: None, bands: vec![] };
    Case { power: power.into(), place: place.into(), rpm: 0.0, dba: 0.0, clip: ended(&game), look: level(&game).1, recorded: Some(recorded), round: None }
}

#[test]
fn each_moment_is_heard_from_both_at_one_level() {
    let silent = Case { recorded: None, ..case("idle", "cockpit", 6.0) };
    let cases = [case("full", "chase", 6.0), silent, case("idle", "cockpit", 4.0)];
    let turns = turns(&cases);
    let ffmpeg = PathBuf::from(std::env::var("FFMPEG").unwrap());
    let out = PathBuf::from(std::env::var("TEST_TMPDIR").unwrap()).join("by_turns.mp4");
    film(&ffmpeg, &std::fs::read(std::env::var("GLYPHS").unwrap()).unwrap(), "test", looks::ENDED, &turns, &out);

    // Whose turn it is and which moment, as the film should have them.
    let wanted = [(true, 0), (false, 1), (true, 2), (false, 0), (true, 1), (false, 2), (true, 0), (false, 1), (false, 0), (true, 1)];
    let read = |args: &[&str]| {
        let made = Command::new(&ffmpeg).args(["-v", "error", "-i"]).arg(&out).args(args).arg("-").output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        made.stdout
    };
    let sound: Vec<f32> = read(&["-ac", "1", "-ar", "48000", "-f", "f32le"]).chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    // The film's middle pixel at the bottom, once a turn: no letter is there.
    let pixels = read(&["-vf", "crop=2:2:640:700,fps=1", "-pix_fmt", "rgb24", "-f", "rawvideo"]);
    let turn = TURN * RATE as usize;
    assert!((sound.len() as f64 / turn as f64 - wanted.len() as f64).abs() < 0.05, "{} samples", sound.len());
    for (i, (real, moment)) in wanted.into_iter().enumerate() {
        let x = &sound[i * turn + turn / 10..(i + 1) * turn - turn / 10];
        let rms = |x: &[f32]| (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
        let f = tones(real, moment);
        let share = rms(&sound::spectrum::between(x, RATE, f - 40.0, f + 40.0)) / rms(x);
        assert!(share > 0.95, "turn {i}: {share:.2} of it at {f} Hz");
        // As loud to the ear as every other.
        let loud = 20.0 * rms(x).log10() + sound::spectrum::a_weight(f) - 20.0 * looks::CLIP.log10();
        assert!(loud.abs() < 0.7, "turn {i}: {loud:+.2} dB");
        let pixel = &pixels[i * TURN * 12..];
        assert_eq!(pixel[2] > pixel[0], real, "turn {i}: {:?}", &pixel[..3]);
    }
}
