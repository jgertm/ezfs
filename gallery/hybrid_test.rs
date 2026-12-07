//! The hybrid scene (`samples=hybrid`, the default) against the scene
//! with four samples a pixel (`samples=4`), at night, at a skyline, a
//! shore and a lattice of wires: drawn each way at the user's canvas
//! (`:hybrid_tested_4`, `:hybrid_tested_hybrid`), the two pictures
//! must be nearly the same, pixel by pixel and as a whole. A whole that
//! has moved is an exposure that has: the meter reads what the lights
//! add, and on 2026-12-01 the hybrid's thin pass, which could not keep
//! the lights' cores where the meter finds them, left kpao-runway-night's
//! sky a quarter as bright.

use std::{env, fs};

/// The share of pixels that may differ (`gallery::CHANNEL_TOLERANCE`):
/// the solid surfaces' edges, drawn with one sample a pixel and smoothed
/// after, and the lights, each blurred over a pixel's middle rather than
/// over four samples, differ a little at night.
const SHARE: f64 = 0.01;

/// Scenes whose share of different pixels may be larger, and why. At
/// sutro-tower the share is 0.0144: dense trees and houses near the
/// horizon are smaller than a pixel, so one sample and four samples
/// differ there. The limit has a small margin over that.
const SHARES: [(&str, f64); 1] = [("sutro-tower", 0.016)];

/// How far the mean of a channel may move, of 255.
const SHIFT: f64 = 0.5;

/// Scenes whose mean may move further, of 255, and why. At
/// kpao-runway-night the hybrid is brighter by 0.57: the wingtip lights'
/// glare lies over the wing tips, where four samples cut a visible
/// light's glare pixel by pixel with the scene's depth. Glare is in the
/// eye, not in the world, so nothing in front of the light hides it
/// there: the hybrid is right and four samples wrong (README, "What is
/// still simplified").
const SHIFTS: [(&str, f64); 1] = [("kpao-runway-night", 1.0)];

#[test]
fn the_hybrid_scene_is_the_four_sample_scene() {
    let pairs = env::var("PAIRS").expect("PAIRS is set by the build");
    let mut failures = Vec::new();
    for pair in pairs.split(';') {
        let (four, hybrid) = pair.split_once(',').expect("two pictures");
        let difference = gallery::difference(&fs::read(four).expect("the four-sample picture"), &fs::read(hybrid).expect("the hybrid picture"))
            .expect("pictures of a size");
        println!("{hybrid} against {four}: {difference}");
        let shift = SHIFTS.iter().find(|(scene, _)| hybrid.ends_with(&format!("/{scene}.png"))).map_or(SHIFT, |(_, shift)| *shift);
        let share = SHARES.iter().find(|(scene, _)| hybrid.ends_with(&format!("/{scene}.png"))).map_or(SHARE, |(_, share)| *share);
        if difference.share > share || difference.shift.iter().any(|s| s.abs() > shift) {
            failures.push(format!("{hybrid} against {four}: {difference}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
