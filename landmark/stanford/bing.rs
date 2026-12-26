//! Model Bing Concert Hall at Stanford University.
//!
//! The 2020 Santa Clara County lidar gives the plan, the roofs and the drum.
//! `x` and `y` count from a point in the building, across and along the axis
//! of the Main Quad. Heights count from 21.60 m NAVD 88. An ellipse fits the
//! outside of the drum within 0.6 m, and the measured rim is highest at the
//! gap toward the street. Photographs give the glass and the joints:
//! https://commons.wikimedia.org/wiki/File:Bing_concert_hall_at_Stanford_University.JPG
//! https://commons.wikimedia.org/wiki/File:Bing_Concert_Hall_(8477427575).jpg
use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::mesh::{EMBED, material};
use solid::{Row, Solid};
use stanford::{Finish, Rect, SANDSTONE, Storey, Works};
use std::f64::consts::TAU;

const GROUND: f64 = -EMBED;
const SHELL: u8 = material::TOWER_CONCRETE;
const ROOF: u8 = material::LIGHT_MEMBRANE;
/// The slab of the low roof: its underside and its top.
const SLAB: [f64; 2] = [6.5, 7.7];
/// Edge of the slab, anticlockwise from its southwest corner.
const EDGE: [[f64; 2]; 6] = [[-35.5, -45.], [-3., -45.], [3., -44.], [58.1, -25.2], [48.4, 20.8], [-35.5, 20.8]];
/// The glass stands this far inside each side of the slab.
const INSET: [f64; 6] = [4.5, 4.5, 4.5, 4.5, 0.6, 5.5];
/// The drum: its middle, its half axes at two heights, its direction and
/// the height of its roof.
const MIDDLE: DVec2 = DVec2::new(7.95, -6.7);
const AXES: [(f64, [f64; 2]); 2] = [(7.7, [29.3, 20.4]), (17.5, [27.65, 18.55])];
const TILT: f64 = 0.209;
const DECK: f64 = 18.25;
/// Measured height of the rim: degrees anticlockwise from `x`, and m.
const RIM: [[f64; 2]; 12] = [[0., 19.2], [30., 19.1], [60., 18.7], [90., 18.6], [120., 19.1], [150., 20.1], [183., 21.3], [201., 21.4], [231., 20.2], [261., 19.2], [300., 18.6], [360., 19.2]];
/// The wall between the two shells stands back behind this gap, degrees.
const GAP: [f64; 2] = [184., 200.];

fn rim(angle: f64) -> f64 {
    let k = RIM.iter().rposition(|p| p[0] <= angle).unwrap_or(0).min(RIM.len() - 2);
    let ([a, za], [b, zb]) = (RIM[k], RIM[k + 1]);
    za + (zb - za) * ((angle - a) / (b - a)).clamp(0., 1.)
}

/// A point of the drum in a direction from its middle, `inside` m from its
/// face.
fn drum(angle: f64, z: f64, inside: f64) -> DVec2 {
    let ((low, a), (high, b)) = (AXES[0], AXES[1]);
    let t = (z - low) / (high - low);
    let half = [0, 1].map(|k| a[k] + (b[k] - a[k]) * t - inside);
    let turned = DVec2::from_angle(-TILT).rotate(DVec2::from_angle(angle.to_radians()));
    let reach = 1. / ((turned.x / half[0]).powi(2) + (turned.y / half[1]).powi(2)).sqrt();
    MIDDLE + DVec2::from_angle(angle.to_radians()) * reach
}

/// Part of the drum, from one angle to another, with its rim.
fn shell(w: &mut Works, [from, to]: [f64; 2], inside: f64, top: impl Fn(f64) -> f64) {
    let step = if w.finest() { 6. } else if w.relief() { 9. } else { 15. };
    let count = ((to - from) / step).ceil() as usize;
    let angle = |i: usize| from + (to - from) * i as f64 / count as f64;
    let turn = |a: f64| a.rem_euclid(360.);
    for i in 0..count {
        let ends = [turn(angle(i)), turn(angle(i + 1))];
        let foot = SLAB[1] - 0.3;
        let at = |a: f64, z: f64, inside: f64| {
            let p = drum(a, z, inside);
            w.at(p.x, p.y, z)
        };
        let tops = ends.map(&top);
        let along = i as f64 * TAU * 24. / count as f64;
        let rows = [0., 1.].map(|t| Row { ends: [0, 1].map(|k| at(ends[k], foot + (tops[k] - foot) * t, inside)), normal: None, along: t * 12. });
        let wide = rows[0].ends[0].distance(rows[0].ends[1]);
        // The rim shows its inner face over the roof.
        let rim = [at(ends[0], tops[0], inside), at(ends[1], tops[1], inside), at(ends[0], tops[0], inside + 0.5), at(ends[1], tops[1], inside + 0.5)];
        let inner = [at(ends[1], DECK - 0.1, inside + 0.5), at(ends[0], DECK - 0.1, inside + 0.5), rim[3], rim[2]];
        let deck = [at(ends[0], DECK, inside + 0.4), at(ends[1], DECK, inside + 0.4)];
        let centre = w.at(MIDDLE.x, MIDDLE.y, DECK);
        w.out.patch(&rows, SHELL, [along, along + wide]);
        w.face(rim, DVec3::Z, SHELL);
        w.face(inner, inner[0] - inner[1] + (centre - inner[0]), SHELL);
        w.face([deck[0], deck[1], centre, centre], DVec3::Z, ROOF);
    }
    // The two ends of a shell show its thickness.
    if w.relief() && to - from < 359. {
        for (a, side) in [(from, -1.), (to, 1.)] {
            let a = turn(a);
            let corner = |z: f64, inside: f64| {
                let p = drum(a, z, inside);
                w.at(p.x, p.y, z)
            };
            let z = [SLAB[1] - 0.3, top(a)];
            let face = [corner(z[0], inside), corner(z[0], inside + 2.6), corner(z[1], inside), corner(z[1], inside + 2.6)];
            let out = DVec2::from_angle(a.to_radians()).perp() * side;
            w.face(face, out.extend(0.), SHELL);
        }
    }
}

/// A level face from six corners in order.
fn six(w: &mut Works, p: [DVec2; 6], z: f64, out: DVec3, material: u8) {
    for [a, b, c, d] in [[0, 1, 5, 4], [1, 2, 4, 3]] {
        w.face([p[a], p[b], p[c], p[d]].map(|p| w.at(p.x, p.y, z)), out, material);
    }
}

fn hall(out: &mut Solid) {
    let w = &mut Works { out, datum: 0.2, finish: Finish { wall: SHELL, windows: material::TOWER_SLITS, arcade: material::TOWER_OPENINGS, ..SANDSTONE } };
    let edge = EDGE.map(DVec2::from);
    six(w, edge, SLAB[1], DVec3::Z, ROOF);
    // Move each side of the slab inward, then find the new corners.
    let sides: Vec<_> = (0..6)
        .map(|i| {
            let along = (edge[(i + 1) % 6] - edge[i]).normalize();
            (edge[i] + along.perp() * INSET[i], along)
        })
        .collect();
    let glass: [DVec2; 6] = std::array::from_fn(|i| {
        let ((p, a), (q, b)) = (sides[(i + 5) % 6], sides[i]);
        p + a * ((q - p).perp_dot(b) / a.perp_dot(b))
    });
    for i in 0..6 {
        let (a, b, j) = (edge[i], edge[(i + 1) % 6], (i + 1) % 6);
        w.wall(a, b, SLAB[0], SLAB[1], SHELL);
        let length = glass[i].distance(glass[j]);
        w.wall(glass[i], glass[j], GROUND, 0.2, material::CONCRETE);
        if i == 4 {
            w.wall(glass[i], glass[j], 0.2, SLAB[0], SHELL);
        } else {
            w.bays(glass[i], glass[j], 0.2, SLAB[0], material::CAMPUS_CURTAIN, [(length / 1.8).round().max(1.), 1.]);
        }
    }
    if w.relief() {
        six(w, edge, SLAB[0], DVec3::NEG_Z, SHELL);
    }
    // The rooms behind the stage, the service yard and the plant on the roof.
    let blank = |top: f64| [Storey(GROUND, top, SHELL, 0.)];
    w.flat(Rect(-8., 40.6, 15., 28.6), &blank(8.1), 7.75, ROOF);
    w.flat(Rect(-30., -10.6, 17.5, 32.), &blank(8.8), 7.75, ROOF);
    for (plan, top) in [(Rect(-6.6, 1.6, 9., 26.), 11.4), (Rect(9.4, 21., 14.8, 20.2), 11.5), (Rect(24.7, 37., 15.8, 20.2), 10.7)] {
        w.block(plan, SLAB[1], top, SHELL);
    }
    // The screen round the plant.
    for plan in [Rect(1.6, 37.6, 25.6, 26.), Rect(37.2, 37.6, 13.6, 25.6)] {
        w.block(plan, SLAB[1], 11.4, SHELL);
    }
    w.block(Rect(3.2, 20.6, 30., 38.), 3.6, 4.2, SHELL);
    if w.relief() {
        shell(w, [GAP[1], GAP[0] + 360.], 0., rim);
        shell(w, [GAP[0] - 3., GAP[1] + 3.], 2.5, |_| 18.8);
    } else {
        shell(w, [0., 360.], 0., rim);
    }
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), hall)
}
