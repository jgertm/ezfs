//! Model the Cantor Arts Center at Stanford University, the Leland Stanford
//! Junior Museum of 1894.
//!
//! The 2020 Santa Clara County lidar gives the plan and each roof. `x` and
//! `y` count from a point in the building, across and along the axis of the
//! Main Quad. Heights count from 23.25 m NAVD 88. Photographs give the
//! portico and the windows:
//! https://commons.wikimedia.org/wiki/File:Iris_%26_B._Gerald_Cantor_Center_for_Visual_Arts,_Stanford,_California_-_20060728.jpg
//! https://commons.wikimedia.org/wiki/File:Stanford_art_museum_-_panoramio.jpg
use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::mesh::{EMBED, material};
use solid::Solid;
use stanford::{GABLE_X, GABLE_Y, HIPPED, Line, Opening, Rect, Roof, SQUARE, STUCCO, Storey, TILE, Works};

const GROUND: f64 = -EMBED;
const WALL: u8 = material::CAMPUS_STUCCO;
const WINDOWS: u8 = material::STUCCO_WINDOWS;
/// The attic, the cornice and the steps are paler than the walls.
const PALE: u8 = material::TOWER_CONCRETE;
const GLASS: u8 = material::UNLIT_GLAZING;
/// The front block, and the axis of the portico.
const BLOCK: Rect = Rect(7.4, 31.6, 8.2, 34.);
const AXIS: f64 = 21.1;
/// The floor of the portico, the underside of the beam, the cornice and
/// the top of the attic.
const FLOOR: f64 = 2.8;
const BEAM: f64 = 13.3;
const CORNICE: f64 = 16.2;
const TOP: f64 = 18.8;
/// Half the width of the portico, and its depth.
const HALF: f64 = 8.7;
const DEPTH: f64 = 4.4;

fn roof(plan: Rect, eave: f64, slope: f64, top: f64, lifts: [f64; 4]) -> Roof {
    Roof { plan, eave, slope, top, lifts, corners: SQUARE }
}

fn portico(w: &mut Works) {
    let Rect(west, east, south, north) = BLOCK;
    let level = |w: &mut Works, a: [f64; 2], b: [f64; 2], foot: f64, top: f64, m: u8| w.wall(a.into(), b.into(), foot, top, m);
    level(w, [west, south], [east, south], GROUND, BEAM, WALL);
    level(w, [east, north], [west, north], GROUND, BEAM, WALL);
    level(w, [west, north], [west, south], GROUND, BEAM, WALL);
    if w.relief() {
        // The piers on both sides, and the wall behind the columns.
        for y in [[south, AXIS - HALF], [AXIS + HALF, north]] {
            level(w, [east, y[0]], [east, y[1]], GROUND, BEAM, WALL);
            let middle = (y[1] - y[0]) / 2.;
            let slits = [[3.4, 6.], [8.6, 11.]].map(|z| Opening { middle, half: 0.35, sill: z[0], spring: z[1], rise: 0. });
            w.openings(Line([east, y[0]], [east, y[1]]), &slits, GLASS);
        }
        let deep = east - DEPTH;
        level(w, [deep, AXIS - HALF], [deep, AXIS + HALF], FLOOR, BEAM, WALL);
        let doors = [-3.8, 0., 3.8].map(|y| Opening { middle: HALF + y, half: 1.15, sill: FLOOR, spring: 6.4, rise: 0. });
        w.openings(Line([deep, AXIS - HALF], [deep, AXIS + HALF]), &doors, GLASS);
        for (y, out) in [(AXIS - HALF, DVec3::Y), (AXIS + HALF, DVec3::NEG_Y)] {
            w.face([w.at(deep, y, FLOOR), w.at(east, y, FLOOR), w.at(deep, y, BEAM), w.at(east, y, BEAM)], out, WALL);
        }
        let plan = Rect(deep, east, AXIS - HALF, AXIS + HALF);
        w.floor(plan, FLOOR, PALE);
        w.face([w.at(deep, plan.2, BEAM), w.at(east, plan.2, BEAM), w.at(deep, plan.3, BEAM), w.at(east, plan.3, BEAM)], DVec3::NEG_Z, WALL);
        let facets = if w.finest() { 14 } else { 8 };
        for k in [-1.5, -0.5, 0.5, 1.5] {
            let at = DVec2::new(east - 0.95, AXIS + 3.8 * k);
            w.turned(at, &[[0.72, FLOOR], [0.72, 6.], [0.6, BEAM - 0.6]], [0., 360.], facets, PALE, None);
            // The base, and the capital with its scrolls.
            let square = |x: f64, y: f64| Rect(at.x - x, at.x + x, at.y - y, at.y + y);
            w.block(square(0.9, 0.9), FLOOR, FLOOR + 0.35, PALE);
            w.plain(square(0.7, 1.), BEAM - 0.75, BEAM, PALE);
        }
    } else {
        w.bays([east, south].into(), [east, north].into(), FLOOR, BEAM, material::STUCCO_ARCADE, [5., 1.]);
        level(w, [east, south], [east, north], GROUND, FLOOR, WALL);
    }
    // The steps between their two pedestals.
    let steps = if w.relief() { 9 } else { 3 };
    let run = 4.8 / f64::from(steps);
    for i in 0..steps {
        let top = FLOOR * f64::from(steps - i) / f64::from(steps);
        let x = east + run * f64::from(i);
        let low = top - FLOOR / f64::from(steps) - 0.05;
        let (s, n) = (AXIS - HALF + 0.6, AXIS + HALF - 0.6);
        w.floor(Rect(x, x + run, s, n), top, PALE);
        w.face([w.at(x + run, s, low), w.at(x + run, n, low), w.at(x + run, s, top), w.at(x + run, n, top)], DVec3::X, PALE);
    }
    for y in [AXIS - HALF - 1.7, AXIS + HALF - 0.6] {
        w.block(Rect(east, east + 4.2, y, y + 2.3), GROUND, FLOOR, WALL);
    }
    // The beam, the cornice and the attic.
    w.plain(BLOCK, BEAM, CORNICE - 0.5, WALL);
    let cornice = BLOCK.grown(0.7);
    w.block(cornice, CORNICE - 0.5, CORNICE, PALE);
    if w.relief() {
        let Rect(a, b, c, d) = cornice;
        let z = CORNICE - 0.5;
        w.face([w.at(a, c, z), w.at(b, c, z), w.at(a, d, z), w.at(b, d, z)], DVec3::NEG_Z, PALE);
    }
    w.flat(BLOCK, &[Storey(CORNICE, TOP, PALE, 0.)], 17.6, material::LIGHT_MEMBRANE);
    w.roof(&roof(BLOCK.grown(-0.6), 17.6, 0.12, 19., HIPPED));
    let lantern = DVec2::new(18.8, AXIS + 0.4);
    let facets = w.facets(4., 360.);
    w.turned(lantern, &[[4.1, 18.4], [4.1, 19.4]], [0., 360.], facets, PALE, None);
    w.turned(lantern, &[[4.1, 19.4], [2.6, 20.6], [0., 20.9]], [0., 360.], facets, GLASS, None);
}

/// One of the two round rooms, with eight sides.
fn rotunda(w: &mut Works, at: DVec2) {
    let sides = [22.5, 382.5];
    w.turned(at, &[[9.7, GROUND], [9.7, 13.2]], sides, 8, WALL, None);
    w.turned(at, &[[9.7, 13.2], [9.3, 13.2]], sides, 8, PALE, None);
    w.turned(at, &[[9.4, 12.9], [0., 15.3]], sides, 8, TILE, None);
}

fn museum(out: &mut Solid) {
    let w = &mut Works { out, datum: 0.26, finish: STUCCO };
    portico(w);
    // A blank row over the windows held mosaics, which the model omits.
    let rows = |top: f64| [Storey(GROUND, 2.2, WALL, 0.), Storey(2.2, 6.6, WINDOWS, 2.9), Storey(6.6, 11.6, WALL, 0.), Storey(11.6, top, PALE, 0.)];
    for (wing, end) in [([-14.4, 8.4], [-27.4, -13.9]), ([33.8, 56.], [55.4, 69.7])] {
        w.hall(&roof(Rect(11.6, 29., wing[0], wing[1]), 13., 0.38, 99., GABLE_Y), [0.7, 0.7, 0., 0.], &rows(13.3));
        w.hall(&roof(Rect(10.6, 30.4, end[0], end[1]), 13.3, 0.42, 99., GABLE_X), [0., 0., 0.7, 0.7], &rows(13.6));
    }
    rotunda(w, DVec2::new(1.5, 62.6));
    rotunda(w, DVec2::new(1.5, -20.4));
    // The wing of 1999 behind the old building, with its round terrace.
    let flat = |w: &mut Works, plan: Rect, top: f64| w.flat(plan, &rows(top), top - 0.4, material::LIGHT_MEMBRANE);
    flat(w, Rect(-32.8, -13.6, -25., 15.4), 14.5);
    flat(w, Rect(-13.6, -7.8, -31., 26.), 13.2);
    flat(w, Rect(-32.8, -13.6, -32., -25.), 13.1);
    flat(w, Rect(-38.9, -32.8, -25.3, -16.2), 14.);
    flat(w, Rect(-7.8, 7.4, 10.6, 27.4), 13.2);
    w.block(Rect(-5.4, 0., 14.5, 25.5), 12.8, 15.6, WALL);
    w.block(Rect(-36.4, -32.8, -15.5, 11.6), 6.3, 6.7, PALE);
    let terrace = DVec2::new(-20.5, 20.4);
    let facets = w.facets(9.5, 200.);
    w.turned(terrace, &[[9.5, GROUND], [9.5, 8.8]], [-15., 215.], facets, WALL, None);
    w.turned(terrace, &[[9.5, 7.8], [0., 7.8]], [-15., 215.], facets, material::LIGHT_MEMBRANE, None);
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), museum)
}
