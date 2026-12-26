//! Model Memorial Church at Stanford University.
//!
//! The 2020 Santa Clara County lidar gives the plan and the heights, in
//! metres from the axis of the Main Quad, m NAVD 88. Photographs give the
//! arches, the windows and the fields of the mosaic:
//! https://commons.wikimedia.org/wiki/File:Exterior_of_Stanford_Memorial_Church,_Stanford,_California_01.jpg
//! https://commons.wikimedia.org/wiki/File:Exterior_of_Stanford_Memorial_Church,_California_02.jpg
//! The mosaic is a set of fields of its measured colours, not a copy of it.
use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::mesh::{EMBED, material};
use solid::Solid;
use stanford::{Arcade, GABLE_X, GABLE_Y, HIPPED, Rect, Roof, SANDSTONE, SQUARE, STONE, TILE, Works, arches};

const WINDOWS: u8 = material::CHURCH_WINDOWS;
/// Median height of the ground returns about the church, m NAVD 88.
const DATUM: f64 = 27.6;
const GROUND: f64 = DATUM - EMBED;
const FLOOR: f64 = 27.85;
/// The front wall: its place, half its width, its shoulders and its apex.
const FRONT: f64 = -37.4;
const HALF: f64 = 10.7;
const SHOULDER: f64 = 41.6;
const APEX: f64 = 50.;
/// The nave, the transepts and the apse have one eave and one ridge.
const EAVE: f64 = 42.;
const RIDGE: f64 = 48.7;
const SLOPE: f64 = 0.73;
/// Middle of the crossing.
const CROSSING: f64 = -74.9;

/// Half the width of the front wall at a height.
fn gable(z: f64) -> f64 {
    HALF * ((APEX - z) / (APEX - SHOULDER)).clamp(0., 1.)
}

/// Robes of the figures in the great mosaic, in turn.
const ROBES: [u8; 4] = [material::MOSAIC_WHITE, material::MOSAIC_BLUE, material::MOSAIC_RED, material::MOSAIC_GOLD];

fn front(w: &mut Works) {
    let doors = arches(HALF - 5.7, 5.7, 3, 2.3, 30.7);
    w.arcade(&Arcade {
        from: DVec2::new(HALF, FRONT),
        to: DVec2::new(-HALF, FRONT),
        foot: FLOOR,
        top: 35.,
        arches: &doors,
        upper: material::MOSAIC_LEAVES,
        depth: 1.4,
        behind: Some((3.2, material::QUAD_ARCADE, 5.7)),
    });
    let relief = w.relief();
    // Seen from the court, east is on the left.
    let field = |w: &mut Works, west: f64, east: f64, foot: f64, top: f64, proud: f64, finish: u8, bays: Option<f64>| {
        let edge = |s: f64, z: f64| s.clamp(-gable(z), gable(z));
        let corners = [[east, foot], [west, foot], [east, top], [west, top]].map(|[s, z]| w.at(edge(s, z), FRONT + proud, z));
        match bays {
            Some(count) => w.panes(corners, DVec3::Y, finish, [count, 1.]),
            None => w.face(corners, DVec3::Y, finish),
        }
    };
    field(w, -HALF, HALF, 35., 36.8, 0., STONE, None);
    // A rose window between two groups of three, with mosaics at the sides.
    field(w, -2.8, 2.8, 36.8, SHOULDER, 0., WINDOWS, Some(1.));
    for side in [-1., 1.] {
        let mut part = |a: f64, b: f64, foot: f64, top: f64, finish: u8, bays: Option<f64>| {
            let (a, b) = (a * side, b * side);
            field(w, a.min(b), a.max(b), foot, top, 0., finish, bays);
        };
        part(2.8, 7.3, 36.8, 40.2, WINDOWS, Some(3.));
        part(2.8, 7.3, 40.2, SHOULDER, material::MOSAIC_FIGURES, None);
        part(7.3, HALF, 36.8, SHOULDER, material::MOSAIC_FIGURES, None);
    }
    field(w, -HALF, HALF, SHOULDER, 45.6, 0., material::MOSAIC_FIGURES, None);
    field(w, -HALF, HALF, 45.6, APEX, 0., material::MOSAIC_GOLD, None);
    if relief {
        for i in 0..15 {
            let middle = (f64::from(i) - 7.) * 1.12;
            let top = 44.3 + 0.35 * f64::from(i * 7 % 3);
            if middle.abs() + 0.4 < gable(top) {
                field(w, middle - 0.36, middle + 0.36, 42.1, top, 0.05, ROBES[i as usize * 3 % 4], None);
            }
        }
        for z in [34.9, 36.7] {
            w.block(Rect(-HALF - 0.1, HALF + 0.1, FRONT, FRONT + 0.3), z, z + 0.25, STONE);
        }
    }
    // The back and the coping of the front wall, above the nave.
    let back = FRONT - 0.7;
    let line = |w: &Works, x: f64, y: f64, z: f64| w.at(x, y, z);
    for side in [-1., 1.] {
        let low = |y: f64, z: f64| line(w, side * HALF, y, z);
        let high = |y: f64| line(w, 0., y, APEX);
        let (a, b, c, d) = (low(FRONT, SHOULDER), low(back, SHOULDER), high(FRONT), high(back));
        w.face([a, b, c, d], DVec3::new(side, 0., 1.), STONE);
        let foot = [w.at(side * HALF, back, SHOULDER), w.at(0., back, SHOULDER)];
        w.face([foot[0], foot[1], d, d], DVec3::NEG_Y, STONE);
    }
    let cross = FRONT - 0.35;
    if w.out.tolerance < 4. {
        let ends = [w.at(0., cross, APEX - 0.1), w.at(0., cross, 52.2), w.at(-0.7, cross, 51.4), w.at(0.7, cross, 51.4)];
        w.out.strut(ends[0], ends[1], 0.32, STONE);
        w.out.strut(ends[2], ends[3], 0.28, STONE);
    }
}

/// A half-round end with its three tall windows and its conical roof.
/// `facing` is the direction of its middle, degrees.
fn apse(w: &mut Works, centre: DVec2, radius: f64, facing: f64) {
    let span = [facing - 90., facing + 90.];
    let count = if w.finest() { 14 } else { 7 };
    w.turned(centre, &[[radius, GROUND], [radius, 32.6]], span, count, STONE, None);
    // One window to two facets at the finest level, and one to each beyond.
    w.turned(centre, &[[radius, 32.6], [radius, 39.]], span, 7, WINDOWS, Some([1., 1.]));
    w.turned(centre, &[[radius, 39.], [radius, 39.4]], span, count, STONE, None);
    w.turned(centre, &[[radius, 39.4], [radius, 41.6]], span, 7, WINDOWS, Some([2., 1.]));
    w.turned(centre, &[[radius, 41.6], [radius, EAVE + 0.3]], span, count, STONE, None);
    let eave = radius + 0.5;
    w.turned(centre, &[[eave, EAVE], [0., RIDGE]], span, count, TILE, None);
}

fn church(out: &mut Solid) {
    let mut w = Works { out, datum: DATUM, finish: SANDSTONE };
    front(&mut w);
    // The narthex behind the front, and its two stair turrets.
    let narthex = Rect(-HALF, HALF, -48.4, FRONT - 0.7);
    for x in [-HALF, HALF] {
        let sides = [DVec2::new(x, narthex.2), DVec2::new(x, FRONT)];
        let (a, b) = if x > 0. { (sides[0], sides[1]) } else { (sides[1], sides[0]) };
        w.wall(a, b, GROUND, 40.4, STONE);
        // The front wall ends above the narthex.
        let (a, b) = (DVec2::new(x, FRONT - 0.7), DVec2::new(x, FRONT));
        let (a, b) = if x > 0. { (a, b) } else { (b, a) };
        w.wall(a, b, 40.4, SHOULDER, STONE);
    }
    w.plain(narthex, 39., 40.4, STONE);
    w.floor(narthex, 40.4, TILE);
    for side in [-1., 1.] {
        let at = DVec2::new(side * 10., -45.6);
        let facets = w.facets(2., 360.);
        w.turned(at, &[[2., GROUND], [2., 42.6]], [0., 360.], facets, STONE, None);
        w.turned(at, &[[2.3, 42.6], [0., 45.1]], [0., 360.], facets, TILE, None);
    }
    // The nave with its clerestory and its aisles.
    w.walls(Rect(-9.2, 9.2, -66., -38.1), 38., EAVE, SQUARE, |l| (WINDOWS, [(l / 3.2).round(), 1.]));
    w.roof(&Roof { plan: Rect(-9.2, 9.2, -66., -38.1), eave: EAVE, slope: SLOPE, top: 99., lifts: GABLE_Y, corners: SQUARE });
    for side in [-1., 1.] {
        let edge = |a: f64, b: f64| if side > 0. { Rect(a, b, -61., -48.4) } else { Rect(-b, -a, -61., -48.4) };
        w.walls(edge(9., 12.2), GROUND, 36.3, SQUARE, |l| (WINDOWS, [(l / 3.2).round(), 1.]));
        let corner = |w: &Works, x: f64, y: f64, z: f64| w.at(side * x, y, z);
        let slope = [corner(&w, 12.6, -61., 36.2), corner(&w, 12.6, -48.4, 36.2), corner(&w, 9.2, -61., 38.), corner(&w, 9.2, -48.4, 38.)];
        w.face(slope, DVec3::Z, TILE);
    }
    // The blocks between the arms.
    let blocks = Rect(-13., 13., -89., -61.);
    w.walls(blocks, GROUND, 42.4, SQUARE, |l| (WINDOWS, [(l / 7.).round(), 2.]));
    w.floor(blocks, 41.8, TILE);
    // The arms.
    for side in [-1., 1.] {
        let arm = if side > 0. { Rect(8., 16.2, CROSSING - 8.2, CROSSING + 8.2) } else { Rect(-16.2, -8., CROSSING - 8.2, CROSSING + 8.2) };
        w.plain(arm, GROUND, EAVE, STONE);
        w.roof(&Roof { plan: Rect(arm.0, arm.1, arm.2 - 0.5, arm.3 + 0.5), eave: EAVE - 0.05, slope: 0.773, top: 99., lifts: GABLE_X, corners: SQUARE });
        apse(&mut w, DVec2::new(side * 16.2, CROSSING), 8.2, if side > 0. { 0. } else { 180. });
    }
    let chancel = Rect(-8.6, 8.6, -88., -82.);
    w.plain(chancel, GROUND, EAVE, STONE);
    w.roof(&Roof { plan: chancel, eave: EAVE, slope: (RIDGE - EAVE) / 8.6, top: 99., lifts: GABLE_Y, corners: SQUARE });
    apse(&mut w, DVec2::new(0., -88.), 8.5, 270.);
    // The crossing. A glazed cap stands where the first tower stood.
    let crossing = Rect(-9.4, 9.4, CROSSING - 9.4, CROSSING + 9.4);
    w.walls(crossing, EAVE, 49.9, SQUARE, |_| (WINDOWS, [5., 1.]));
    w.roof(&Roof { plan: crossing.grown(0.4), eave: 49.8, slope: 0.53, top: 53., lifts: HIPPED, corners: SQUARE });
    let cap = Rect(-3.6, 3.6, CROSSING - 3.6, CROSSING + 3.6);
    w.plain(cap, 52.5, 53.4, STONE);
    let ridge = w.at(0., CROSSING, 55.7);
    for (a, b, away) in [
        ([cap.0, cap.2], [cap.1, cap.2], DVec3::NEG_Y),
        ([cap.1, cap.2], [cap.1, cap.3], DVec3::X),
        ([cap.1, cap.3], [cap.0, cap.3], DVec3::Y),
        ([cap.0, cap.3], [cap.0, cap.2], DVec3::NEG_X),
    ] {
        let foot = [w.at(a[0], a[1], 53.4), w.at(b[0], b[1], 53.4)];
        w.face([foot[0], foot[1], ridge, ridge], away, material::METAL_ROOF);
    }
    // The round vestry beside the apse.
    let vestry = DVec2::new(-21.7, -90.);
    let facets = w.facets(5.5, 360.);
    w.turned(vestry, &[[5.2, GROUND], [5.2, 33.7]], [0., 360.], facets, STONE, None);
    w.turned(vestry, &[[5.8, 33.6], [0., 36.2]], [0., 360.], facets, TILE, None);
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), church)
}
