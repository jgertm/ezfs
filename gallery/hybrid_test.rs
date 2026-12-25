//! The hybrid scene (`samples=hybrid`, the default) against the scene
//! with four samples a pixel (`samples=4`), at night, at a skyline, a
//! shore and a lattice of wires, drawn each way at the user's canvas
//! (`:hybrid_tested_4`, `:hybrid_tested_hybrid`).
//!
//! The hybrid scene draws far buildings with one sample by design
//! (`render::gpu::FAR_PIXEL`). The test holds that apart in two checks:
//!
//! 1. The hybrid scene with its far buildings drawn with four samples
//!    (`buildings=farthin`, `:hybrid_tested_farthin`) must be nearly the
//!    four-sample scene, pixel by pixel and as a whole. A whole that has
//!    moved is an exposure that has: the meter reads what the lights add.
//! 2. The far buildings with one sample may change only the far
//!    buildings and what is beside them: the same buildings' triangles drawn, a small
//!    share of pixels, and the whole not moved, so not the exposure.

use std::{env, fs};

/// The share of pixels that may differ (`gallery::CHANNEL_TOLERANCE`):
/// the solid surfaces' edges, drawn with one sample a pixel and smoothed
/// after, and the lights, each blurred over a pixel's middle rather than
/// over four samples, differ a little at night.
const SHARE: f64 = 0.01;

/// Scenes whose share of different pixels may be larger, and why. At
/// sutro-tower the share is 0.0141: dense trees and houses near the
/// horizon are smaller than a pixel, so one sample and four samples
/// differ there. The limit has a small margin over that.
const SHARES: [(&str, f64); 1] = [("sutro-tower", 0.016)];

/// How far the mean of a channel may move, of 255.
const SHIFT: f64 = 0.5;

/// Scenes whose mean may move further, of 255, and why. At
/// kpao-runway-night the hybrid is brighter by 0.41: the wingtip lights'
/// glare lies over the wing tips, where four samples cut a visible
/// light's glare pixel by pixel with the scene's depth. Glare is in the
/// eye, not in the world, so nothing in front of the light hides it
/// there: the hybrid is right and four samples wrong (README, "What is
/// still simplified").
const SHIFTS: [(&str, f64); 1] = [("kpao-runway-night", 1.0)];

/// The share of pixels that the far buildings with one sample may change:
/// by day their specks are averaged with the pixels beside them (hybrid.wgsl,
/// `averaged`), and so softer than four samples draw them. Downtown changes
/// 0.0053.
const FAR_SHARE: f64 = 0.006;

/// Scenes where the far buildings may change more pixels, and why: they
/// hold more far buildings. The Golden Gate's has the city along the
/// horizon, 0.0082, and Sutro Tower's the houses to the horizon, 0.0173.
/// The limits have a small margin over those.
const FAR_SHARES: [(&str, f64); 2] = [("golden-gate", 0.0095), ("sutro-tower", 0.019)];

/// How far the far buildings with one sample may move the mean of a
/// channel, of 255: the gallery's limit for the same picture
/// (`gallery::Difference::same`), so that the exposure stays where it is.
const FAR_SHIFT: f64 = 0.1;

/// The limit of `scene` in `limits`, or `default`.
fn limit(limits: &[(&str, f64)], scene: &str, default: f64) -> f64 {
    limits.iter().find(|(name, _)| *name == scene).map_or(default, |(_, limit)| *limit)
}

/// The triangles of every buildings' draw in the scene's passes: the
/// buildings drawn, wherever the hybrid scene draws them.
fn buildings_triangles(counts: &str) -> u64 {
    let drawn: gallery::Drawn = serde_json::from_slice(&fs::read(counts).expect("the counts")).expect("counts");
    drawn.counts.draws.iter().filter(|d| d.name.starts_with("buildings") && d.pass.starts_with("scene")).map(|d| d.triangles).sum()
}

fn picture(file: &str) -> Vec<u8> {
    fs::read(file).unwrap_or_else(|e| panic!("{file}: {e}"))
}

#[test]
fn the_hybrid_scene_is_the_four_sample_scene() {
    let scenes = env::var("SCENES").expect("SCENES is set by the build");
    let mut failures = Vec::new();
    for scene in scenes.split(',') {
        let file = |samples: &str, kind: &str| format!("gallery/tested{samples}/{scene}.{kind}");
        let (four, far_thin, hybrid) = (picture(&file("4", "png")), picture(&file("farthin", "png")), picture(&file("hybrid", "png")));

        // 1. Everything but the far buildings, as four samples draw it.
        let difference = gallery::difference(&four, &far_thin).expect("pictures of a size");
        println!("{scene}, far buildings with four samples against four samples: {difference}");
        let (share, shift) = (limit(&SHARES, scene, SHARE), limit(&SHIFTS, scene, SHIFT));
        if difference.share > share || difference.shift.iter().any(|s| s.abs() > shift) {
            failures.push(format!("{scene}, against four samples: {difference}; allows {share} of pixels and a mean moved {shift}"));
        }

        // 2. The far buildings with one sample: what that alone changes.
        let difference = gallery::difference(&far_thin, &hybrid).expect("pictures of a size");
        println!("{scene}, far buildings with one sample against four: {difference}");
        let share = limit(&FAR_SHARES, scene, FAR_SHARE);
        if difference.share > share || difference.shift.iter().any(|s| s.abs() > FAR_SHIFT) {
            failures.push(format!("{scene}, far buildings with one sample: {difference}; allows {share} of pixels and a mean moved {FAR_SHIFT}"));
        }
        let (thin, one) = (buildings_triangles(&file("farthin", "counts.json")), buildings_triangles(&file("hybrid", "counts.json")));
        if thin != one {
            failures.push(format!("{scene}: the far buildings with one sample draw {one} buildings' triangles, with four {thin}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
