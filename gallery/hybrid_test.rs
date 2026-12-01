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

/// How far the mean of a channel may move, of 255.
const SHIFT: f64 = 0.5;

#[test]
fn the_hybrid_scene_is_the_four_sample_scene() {
    let pairs = env::var("PAIRS").expect("PAIRS is set by the build");
    let mut failures = Vec::new();
    for pair in pairs.split(';') {
        let (four, hybrid) = pair.split_once(',').expect("two pictures");
        let difference = gallery::difference(&fs::read(four).expect("the four-sample picture"), &fs::read(hybrid).expect("the hybrid picture"))
            .expect("pictures of a size");
        println!("{hybrid} against {four}: {difference}");
        if difference.share > SHARE || difference.shift.iter().any(|s| s.abs() > SHIFT) {
            failures.push(format!("{hybrid} against {four}: {difference}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
