//! Container gantries. Frame dimensions are medians of the surveyed fleet.
//! The portal, waterside mast and triangular backstay follow figure 8 of
//! the Port of Oakland Outer Harbor PIDP narrative (2024). The ship boom
//! pivots separately from the runway, and each crane has its own attitude.
use super::members;
use glam::DVec3;
use landmark_format::mesh::{Model, material};

pub struct Frame {
    pub width: f64,
    pub gauge: f64,
    pub portal: f64,
    pub boom_depth: f64,
    pub runway: f64,
    pub mast: f64,
    pub back: f64,
    pub leg: f64,
    pub jib_width: f64,
    pub depth: f64,
}

pub fn frame(model: &mut Model, f: &Frame) {
    let o = model.origin;
    let point = |x, y, z| o + DVec3::new(x, y, z);
    let tolerance = model.tolerance as f64;
    let mut beam = members(model, DVec3::X, DVec3::Z, f.leg, material::AVIATION_WHITE);
    // At long range keep the open gap under the portal and a single
    // profile of the trolley runway and the mast and backstay above it.
    let offsets = if tolerance >= f.jib_width {
        vec![0.]
    } else {
        vec![-0.5, 0.5]
    };
    for &side in &offsets {
        let foot = side * (f.width - f.leg);
        let x = side * f.jib_width;
        for y in [0., f.gauge] {
            beam(point(foot, y, 0.), point(x, y, f.runway), f.leg, f.leg);
        }
        if tolerance < f.jib_width {
            let z = f.portal + f.leg / 2.;
            let shoulder = foot + (x - foot) * z / f.runway;
            beam(
                point(shoulder, 0., z),
                point(shoulder, f.gauge, z),
                f.leg,
                f.leg,
            );
            beam(
                point(shoulder, 0., z),
                point(x, f.gauge, f.runway),
                f.leg,
                f.leg,
            );
        }
        beam(
            point(x, 0., f.runway),
            point(x, f.back, f.runway),
            f.leg,
            f.depth,
        );
        beam(point(x, 0., f.runway), point(x, 0., f.mast), f.leg, f.leg);
        beam(
            point(x, 0., f.mast),
            point(x, f.gauge, f.runway),
            f.leg,
            f.leg,
        );
    }
    if offsets.len() == 2 {
        for y in [0., f.gauge] {
            beam(
                point(-f.jib_width / 2., y, f.runway),
                point(f.jib_width / 2., y, f.runway),
                f.leg,
                f.depth,
            );
        }
        beam(
            point(-f.jib_width / 2., 0., f.mast),
            point(f.jib_width / 2., 0., f.mast),
            f.leg,
            f.leg,
        );
    }
}

/// The boom's two box girders use this single closed
/// section with their measured translations, rotations and cross sections.
pub fn member(model: &mut Model, length: f64) {
    let o = model.origin;
    let mut beam = members(model, DVec3::X, DVec3::Z, 0., material::AVIATION_WHITE);
    beam(o, o + DVec3::Y * length, 1., 1.);
}
