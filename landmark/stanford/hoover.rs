//! Model Hoover Tower at Stanford University.
//!
//! The 2020 Santa Clara County lidar gives each radius, setback and height.
//! It gives them from the axis of the tower, along its faces, m NAVD 88.
//! The university gives the height of the finial, 285 ft, which the lidar
//! returns miss: https://architectplanning.stanford.edu/hoover-tower
//! Photographs give the openings and the pinnacles:
//! https://commons.wikimedia.org/wiki/File:Hoover_Tower_2023_01.jpg
//! https://commons.wikimedia.org/wiki/File:Hoover_Tower,_Stanford,_California_01.jpg
use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::mesh::{EMBED, material};
use solid::Solid;
use stanford::{Rect, SANDSTONE, SQUARE, TILE, Works};

const CONCRETE: u8 = material::TOWER_CONCRETE;
const LIT: u8 = material::TOWER_FLOODLIT;
const OPENINGS: u8 = material::TOWER_OPENINGS;
const SLITS: u8 = material::TOWER_SLITS;

/// Median height of the ground returns about the building, m NAVD 88.
const DATUM: f64 = 25.8;
/// 285 ft above the lowest ground at the walls, 25.2 m NAVD 88.
const TIP: f64 = 25.2 + 285. * 0.3048;
/// The shaft: height and half width at each end.
const SHAFT: [[f64; 2]; 2] = [[42., 8.42], [82.3, 8.12]];
/// Depth of the recessed strips.
const RECESS: f64 = 0.4;
/// Sides of the piers across a face.
const PIERS: [[f64; 2]; 4] = [[-8.5, -5.9], [-3.3, -1.3], [1.3, 3.3], [5.9, 8.5]];
/// Height of the slope at the top of a recess.
const HEAD: f64 = 81.;

fn square(half: f64) -> Rect {
    Rect(-half, half, -half, half)
}

fn tower(out: &mut Solid) {
    let mut w = Works { out, datum: DATUM, finish: SANDSTONE };
    let ground = DATUM - EMBED;
    // The base: two storeys of small windows, and a clerestory.
    let base = |storeys: f64, pitch: f64| move |l: f64| (SLITS, [(l / pitch).round(), storeys]);
    w.plain(square(18.7), ground, 27.4, CONCRETE);
    w.walls(square(18.7), 27.4, 31.2, SQUARE, base(1., 2.6));
    w.plain(square(18.7), 31.2, 32.1, CONCRETE);
    w.floor(square(18.7), 32.1, CONCRETE);
    w.walls(square(12.7), 32.1, 34.6, SQUARE, base(1., 2.1));
    w.plain(square(12.7), 34.6, 35.4, CONCRETE);
    w.floor(square(12.7), 35.4, CONCRETE);
    // The entrance pavilion with its eight-sided roof.
    w.block(Rect(-6.9, 6.9, 9., 23.), ground, 37.3, CONCRETE);
    let hall = DVec2::new(0., 14.5);
    w.turned(hall, &[[5., 37.3], [5., 39.]], [22.5, 382.5], 8, CONCRETE, None);
    w.turned(hall, &[[5.3, 39.], [0., 41.2]], [22.5, 382.5], 8, TILE, None);
    // The plinth and its sloped shoulder.
    w.plain(square(9.05), 35.4, 39.4, CONCRETE);
    let relief = w.relief();
    for quarter in 0..4 {
        let turn = DVec2::from_angle(f64::from(quarter) * std::f64::consts::FRAC_PI_2);
        // `s` goes from left to right along the face, seen from outside.
        let place = |s: f64, half: f64, z: f64| {
            let p = turn.rotate(DVec2::new(s, -half));
            DVec3::new(p.x, p.y, z - DATUM)
        };
        let away = turn.rotate(DVec2::NEG_Y).extend(0.);
        let half = |z: f64| {
            let [a, b] = SHAFT;
            a[1] + (b[1] - a[1]) * ((z - a[0]) / (b[0] - a[0])).clamp(0., 1.)
        };
        w.face([place(-9.05, 9.05, 39.4), place(9.05, 9.05, 39.4), place(-half(42.), half(42.), 42.), place(half(42.), half(42.), 42.)], away, CONCRETE);
        let mut strip = |a: f64, b: f64, back: f64, low: f64, high: f64, finish: u8, bays: Option<[f64; 2]>| {
            let side = |s: f64, z: f64| if s.abs() > 8. { s.signum() * half(z) } else { s };
            let corner = |s: f64, z: f64| place(side(s, z), half(z) - back, z);
            let corners = [corner(a, low), corner(b, low), corner(a, high), corner(b, high)];
            match bays {
                Some(bays) => w.panes(corners, away, finish, bays),
                None => w.face(corners, away, finish),
            }
        };
        if relief {
            for [a, b] in PIERS {
                strip(a, b, 0., 42., HEAD, CONCRETE, None);
            }
            for (k, pair) in PIERS.windows(2).enumerate() {
                let (a, b) = (pair[0][1], pair[1][0]);
                strip(a, b, RECESS, 42., 45.5, CONCRETE, None);
                // One slit on each floor of the stacks, in the middle strip.
                let finish = if k == 1 { SLITS } else { CONCRETE };
                strip(a, b, RECESS, 45.5, 76.5, finish, (k == 1).then_some([1., 8.]));
                strip(a, b, RECESS, 76.5, 80.2, OPENINGS, Some([2., 1.]));
                strip(a, b, RECESS, 80.2, HEAD, CONCRETE, None);
            }
        } else {
            strip(-8.5, 8.5, 0., 42., 76.5, CONCRETE, None);
            strip(-8.5, 8.5, 0., 76.5, 80.2, OPENINGS, Some([8., 1.]));
            strip(-8.5, 8.5, 0., 80.2, HEAD, CONCRETE, None);
        }
        strip(-8.5, 8.5, 0., HEAD, 83.1, CONCRETE, None);
        if relief {
            // The sides, the head and the foot of each recess.
            for pair in PIERS.windows(2) {
                let (a, b) = (pair[0][1], pair[1][0]);
                let along = turn.rotate(DVec2::X).extend(0.);
                for (s, facing) in [(a, along), (b, -along)] {
                    let line = |back: f64, z: f64| place(s, half(z) - back, z);
                    w.face([line(0., 42.), line(RECESS, 42.), line(0., HEAD), line(RECESS, HEAD)], facing, CONCRETE);
                }
                let sill = |z: f64| [place(a, half(z) - RECESS, z), place(b, half(z) - RECESS, z), place(a, half(z), z), place(b, half(z), z)];
                w.face(sill(42.), DVec3::Z, CONCRETE);
                w.face(sill(HEAD), DVec3::NEG_Z, CONCRETE);
            }
        }
    }
    // The terrace behind its parapet, and the pinnacles on its corners.
    w.floor(square(8.12), 82.3, CONCRETE);
    for (x, y) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
        let at = DVec2::new(x, y) * 7.05;
        if w.out.tolerance < 4. {
            let base = Rect(at.x - 0.95, at.x + 0.95, at.y - 0.95, at.y + 0.95);
            w.plain(base, 82.3, 85.6, LIT);
            w.turned(at, &[[0.95 * std::f64::consts::SQRT_2, 85.6], [0., 89.2]], [45., 405.], 4, LIT, None);
        }
    }
    let eight = [22.5, 382.5];
    let axis = DVec2::ZERO;
    // Radius to a corner of an octagon from the distance to its side.
    let corner = |side: f64| side / (std::f64::consts::PI / 8.).cos();
    w.turned(axis, &[[corner(7.9), 82.3], [corner(7.75), 85.3]], eight, 8, LIT, None);
    if relief {
        // Eight round piers in four pairs stand about the carillon.
        w.turned(axis, &[[corner(7.75), 85.3], [0., 85.31]], eight, 8, CONCRETE, None);
        let facets = if w.finest() { 10 } else { 6 };
        for quarter in 0..4 {
            let turn = DVec2::from_angle(f64::from(quarter) * std::f64::consts::FRAC_PI_2);
            for side in [-1., 1.] {
                let at = turn.rotate(DVec2::new(2.75 * side, 6.1));
                w.turned(at, &[[1.65, 85.3], [1.65, 92.]], [0., 360.], facets, LIT, None);
            }
        }
        w.turned(axis, &[[3.4, 85.3], [3.4, 92.]], eight, 8, material::TOWER_OPENINGS, Some([1., 1.]));
        // The wall over the openings has an underside.
        w.turned(axis, &[[4.4, 92.], [corner(7.55), 91.99]], eight, 8, CONCRETE, None);
    } else {
        w.turned(axis, &[[corner(7.45), 85.3], [corner(7.45), 92.]], eight, 8, OPENINGS, Some([1., 1.]));
    }
    w.turned(axis, &[[corner(7.55), 91.99], [corner(7.55), 93.2]], eight, 8, LIT, None);
    w.turned(axis, &[[corner(7.55), 93.2], [corner(6.6), 93.21]], eight, 8, CONCRETE, None);
    let round = [0., 360.];
    let facets = w.facets(7., 360.);
    w.turned(axis, &[[7.05, 93.2], [7.05, 95.3]], round, facets, LIT, None);
    let dome: &[[f64; 2]] = if relief {
        &[[7.1, 95.3], [6.65, 96.], [6.35, 97.6], [5.65, 99.5], [4.6, 101.1], [3.3, 102.2], [1.9, 102.8]]
    } else {
        &[[7.1, 95.3], [6.45, 97.4], [4.7, 101.], [1.9, 102.8]]
    };
    w.turned(axis, dome, round, facets, TILE, None);
    let lantern = w.facets(1.9, 360.);
    w.turned(axis, &[[1.85, 102.6], [1.6, 104.], [1.35, 107.]], round, lantern, LIT, None);
    w.turned(axis, &[[1.6, 107.], [1.2, 108.8], [0.25, 110.]], round, lantern, CONCRETE, None);
    let spire = [w.at(0., 0., 109.8), w.at(0., 0., TIP)];
    w.out.strut(spire[0], spire[1], 0.3, material::TOWER_CONCRETE);
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), tower)
}
