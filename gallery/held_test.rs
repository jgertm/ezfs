//! The clouds held in flight: a scene filmed as drawn and filmed as the
//! truth (`cloud-truth`, marched by brute force, one turn's rays alone)
//! stay as near each other at the clip's end as at its start. The
//! clouds drawn are what the march keeps from frame to frame; if what
//! it keeps is not the clouds there now (a field that moves with the
//! camera, a history that averages different fields), the picture
//! drifts from the truth as the camera flies, which the eye sees as the
//! cumulus washing out.
//!
//! Each clip's frames `HELD_FRAMES` (gallery/defs.bzl) as pictures, by
//! `PLAIN` and `TRUTH`, the clips' files.

use std::{env, fs};

/// The frames' pictures among a clip's files, in order.
fn frames(var: &str) -> Vec<(String, Vec<[u8; 3]>)> {
    let mut files: Vec<String> = env::var(var)
        .unwrap_or_else(|_| panic!("{var}, set by the build"))
        .split_whitespace()
        .filter(|f| f.ends_with(".png") && !f.ends_with(".frames.png"))
        .map(String::from)
        .collect();
    files.sort();
    files.into_iter().map(|f| {
        let (_, rgb) = gallery::pixels(&fs::read(&f).unwrap_or_else(|e| panic!("{f}: {e}"))).unwrap_or_else(|e| panic!("{f}: {e}"));
        (f, rgb)
    }).collect()
}

/// Rec. 709's luma, levels of 255.
fn luma(p: [u8; 3]) -> f64 {
    0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64
}

/// The most the picture may be from the truth at any frame, mean
/// |luma| over the picture, levels. The march has noise and coarser
/// steps than the truth. At south-bay-cumulus the last frame is 4.02
/// levels from the truth, because the truth integrates more exactly
/// than the march. The limit has a small margin over that.
const APART: f64 = 4.1;
/// The most that may grow over the clip, levels: 0.15 there.
const GROWS: f64 = 0.75;
/// The most the picture's mean may be from the truth's, levels: the
/// clouds as bright and as thick, on the whole; 0.6 there.
const SHIFTED: f64 = 1.5;

#[test]
fn the_clouds_hold_to_the_truth_in_flight() {
    let (plain, truth) = (frames("PLAIN"), frames("TRUTH"));
    assert!(plain.len() >= 2 && plain.len() == truth.len(), "{} frames against {}", plain.len(), truth.len());
    let mut gaps = Vec::new();
    for ((pf, p), (tf, t)) in plain.iter().zip(&truth) {
        assert_eq!(p.len(), t.len(), "{pf} against {tf}");
        let n = p.len() as f64;
        let apart = p.iter().zip(t).map(|(a, b)| (luma(*a) - luma(*b)).abs()).sum::<f64>() / n;
        let shift = (p.iter().map(|a| luma(*a)).sum::<f64>() - t.iter().map(|b| luma(*b)).sum::<f64>()) / n;
        println!("{pf}: {apart:.2} levels from the truth, its mean {shift:+.2}");
        assert!(apart <= APART, "{pf}: {apart:.2} levels from the truth, more than {APART}");
        assert!(shift.abs() <= SHIFTED, "{pf}: its mean {shift:+.2} levels from the truth's, more than {SHIFTED}");
        gaps.push(apart);
    }
    let grew = gaps.last().unwrap() - gaps[0];
    assert!(grew <= GROWS, "the gap from the truth grew by {grew:.2} levels over the clip ({gaps:.2?}), more than {GROWS}");
}
