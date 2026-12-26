//! Model Old Union at Stanford University: the main building with its two
//! towers, the cloister, the Clubhouse and the Nitery.
//!
//! The 2020 Santa Clara County lidar gives the plan and each roof. `x` and
//! `y` count from a point in the main building, across and along the axis
//! of the Main Quad. Heights count from 31.67 m NAVD 88. Photographs give
//! the arches, the windows and the tops of the towers:
//! https://commons.wikimedia.org/wiki/File:Stanford_University_(2018)_-_31.jpg
//! https://commons.wikimedia.org/wiki/File:Old_Union_Stanford_April_2013.jpg
use clap::Parser;
use glam::DVec2;
use landmark_format::mesh::{EMBED, material};
use solid::Solid;
use stanford::{Arcade, GABLE, GABLE_X, GABLE_Y, HIPPED, Line, Opening, Rect, Roof, SQUARE, STUCCO, Storey, TILE, Works, arches};

const GROUND: f64 = -EMBED;
const WALL: u8 = material::CAMPUS_STUCCO;
const WINDOWS: u8 = material::STUCCO_WINDOWS;
const GLASS: u8 = material::UNLIT_GLAZING;
const FLOOR: f64 = 0.15;
/// Top of the lawns, a little above the paths of the court.
const LAWN: f64 = -0.3;
/// The ridge line of the front gable, and the front wall.
const AXIS: f64 = -1.5;
const FRONT: f64 = 25.6;

fn roof(plan: Rect, eave: f64, slope: f64, top: f64, lifts: [f64; 4]) -> Roof {
    Roof { plan, eave, slope, top, lifts, corners: SQUARE }
}

/// The gable toward the court: three arches and two rows of windows.
fn front(w: &mut Works) {
    let (south, north) = (AXIS - 6.6, AXIS + 6.6);
    let line = Line([FRONT, south], [FRONT, north]);
    w.arcade(&Arcade { from: line.0.into(), to: line.1.into(), foot: FLOOR, top: 10.7, arches: &arches(2.85, 3.75, 3, 1.05, 2.), upper: WALL, depth: 0.7, behind: Some((2., WINDOWS, 3.75)) });
    if w.relief() {
        let row = |sill: f64, spring: f64, half: f64| [2.85, 6.6, 10.35].map(|middle| Opening { middle, half, sill, spring, rise: 0. });
        w.openings(line, &row(4.9, 7.4, 0.6), GLASS);
        w.openings(line, &row(8.6, 10.2, 0.55), GLASS);
    }
}

/// A bell tower beside the front gable.
fn tower(w: &mut Works, at: DVec2) {
    let square = |half: f64| Rect(at.x - half, at.x + half, at.y - half, at.y + half);
    w.plain(square(2.2), GROUND, 11., WALL);
    if w.relief() {
        // Each side of the belfry has one open arch.
        let corners = [[-2., -2.], [2., -2.], [2., 2.], [-2., 2.]].map(|c| at + DVec2::from(c));
        for i in 0..4 {
            w.wall(corners[i], corners[(i + 1) % 4], 11., 14.8, WALL);
            let line = Line(corners[i].into(), corners[(i + 1) % 4].into());
            w.openings(line, &[Opening { middle: 2., half: 0.62, sill: 11.4, spring: 13., rise: 0.62 }], material::SPIRE_INTERIOR);
        }
    } else {
        w.walls(square(2.), 11., 14.8, SQUARE, |_| (material::STUCCO_ARCADE, [2., 1.]));
    }
    w.block(square(2.35), 14.75, 15.15, WALL);
    let facets = if w.finest() { 12 } else { 8 };
    let round = [0., 360.];
    if w.relief() {
        w.turned(at, &[[1.75, 15.1], [1.75, 15.7]], round, facets, WALL, None);
        w.turned(at, &[[1.8, 15.7], [1.6, 16.5], [1.15, 17.2], [0.5, 17.6], [0., 17.65]], round, facets, TILE, None);
        w.turned(at, &[[0.42, 17.4], [0.42, 18.7], [0.5, 18.8], [0., 19.4]], round, 6, WALL, None);
    } else {
        w.turned(at, &[[1.8, 15.1], [1.3, 17.], [0., 18.6]], round, facets, TILE, None);
    }
}

/// One side of a covered walk: its line, and arches at an equal distance.
fn walk(w: &mut Works, from: [f64; 2], to: [f64; 2]) {
    let (from, to) = (DVec2::from(from), DVec2::from(to));
    let length = from.distance(to);
    let count = (length / 3.9).round().max(1.);
    let pitch = length / count;
    // The eave hides the wall above the arches from far away.
    let top = if w.relief() { 3.4 } else { 3.05 };
    w.arcade(&Arcade { from, to, foot: FLOOR, top, arches: &arches(pitch / 2., pitch, count as usize, 1.05, 1.85), upper: WALL, depth: 0.5, behind: None });
}

fn cloister(w: &mut Works) {
    let along = |x: [f64; 2], y: [f64; 2]| roof(Rect(x[0], x[1], y[0], y[1]), 3.15, 0.4, 99., if x[1] - x[0] > y[1] - y[0] { GABLE_X } else { GABLE_Y });
    // The walks to the north and the south of the court.
    for (y, inside) in [([18.5, 24.3], 1.), ([-27.4, -21.4], -1.)] {
        w.roof(&along([10., 40.8], y));
        let (near, far) = if inside > 0. { (y[0] + 0.5, y[1] - 0.5) } else { (y[1] - 0.5, y[0] + 0.5) };
        let ends = |x0: f64, x1: f64| if inside > 0. { [x0, x1] } else { [x1, x0] };
        let court = ends(25., 40.6);
        walk(w, [court[0], near], [court[1], near]);
        let garden = ends(10.4, 19.8);
        walk(w, [garden[0], near], [garden[1], near]);
        let back = ends(40.6, 10.4);
        w.wall([back[0], far].into(), [back[1], far].into(), GROUND, 3.4, WALL);
        w.floor(Rect(10., 40.8, y[0] + 0.5, y[1] - 0.5), FLOOR, material::QUAD_PAVING);
    }
    // The walks beside the front gable.
    for y in [[8.1, 21.5], [-24.5, -11.4]] {
        w.roof(&along([19.5, 25.1], y));
        let clear = [y[0].max(-21.9), y[1].min(19.)];
        walk(w, [24.6, clear[0]], [24.6, clear[1]]);
        walk(w, [20., clear[1]], [20., clear[0]]);
        w.floor(Rect(20., 24.6, y[0], y[1]), FLOOR, material::QUAD_PAVING);
    }
    // The arcade at the east side, with its gate.
    for y in [[-27.4, -4.6], [2., 24.4]] {
        w.roof(&along([68.3, 74.3], y));
        walk(w, [68.8, y[1] - 0.2], [68.8, y[0] + 0.2]);
        walk(w, [73.8, y[0] + 0.2], [73.8, y[1] - 0.2]);
        w.floor(Rect(68.8, 73.8, y[0], y[1]), FLOOR, material::QUAD_PAVING);
    }
    let gate = Rect(71.3, 75., -4.6, 2.);
    w.roof(&roof(gate.grown(0.3), 5.8, 0.4, 99., GABLE_X));
    for (from, to) in [([gate.1, gate.2], [gate.1, gate.3]), ([gate.0, gate.3], [gate.0, gate.2])] {
        w.arcade(&Arcade { from: from.into(), to: to.into(), foot: FLOOR, top: 5.9, arches: &arches(3.3, 1., 1, 1.6, 2.8), upper: WALL, depth: 1., behind: None });
    }
    for (a, b) in [([gate.0, gate.2], [gate.1, gate.2]), ([gate.1, gate.3], [gate.0, gate.3])] {
        w.wall(a.into(), b.into(), GROUND, 5.9, WALL);
    }
    w.floor(gate, FLOOR, material::QUAD_PAVING);
    // The basin in the middle of the court.
    if w.relief() {
        let at = DVec2::new(47., AXIS);
        w.turned(at, &[[4.4, -0.5], [4.4, 0.5], [3.9, 0.5]], [22.5, 382.5], 8, WALL, None);
        w.turned(at, &[[3.9, 0.35], [0., 0.36]], [22.5, 382.5], 8, material::POND, None);
        w.turned(at, &[[0.35, 0.3], [0.35, 1.7], [1.5, 2.2]], [0., 360.], 8, WALL, None);
    }
}

fn union(out: &mut Solid) {
    let w = &mut Works { out, datum: -0.39, finish: STUCCO };
    front(w);
    for y in [6., -9.2] {
        tower(w, DVec2::new(22.2, y));
    }
    let rows = |top: f64| [Storey(GROUND, 0.8, WALL, 0.), Storey(0.8, 4., WINDOWS, 3.3), Storey(4., 7.3, WINDOWS, 3.3), Storey(7.3, top, WINDOWS, 3.3)];
    let gabled = |plan: Rect, lifts: [f64; 4]| roof(plan, 10.5, 0.46, 99., lifts);
    w.roof(&gabled(Rect(3., FRONT + 0.6, AXIS - 7.3, AXIS + 7.3), GABLE_X));
    for (a, b) in [([10., AXIS - 6.6], [FRONT, AXIS - 6.6]), ([FRONT, AXIS + 6.6], [10., AXIS + 6.6])] {
        w.wall(a.into(), b.into(), GROUND, 4.4, WALL);
        w.bays(a.into(), b.into(), 4.4, 7.5, WINDOWS, [4., 1.]);
        w.bays(a.into(), b.into(), 7.5, 10.7, WINDOWS, [4., 1.]);
    }
    w.hall(&gabled(Rect(-4.3, 10.4, -24.3, 21.), GABLE_Y), [0.7, 0.7, 0., 0.], &rows(10.7));
    for y in [[6.2, 21.], [-24.3, -9.7]] {
        w.hall(&gabled(Rect(-15.8, 3., y[0], y[1]), GABLE_X), [0., 0., 0.7, 0.7], &rows(10.7));
    }
    let small = [Storey(GROUND, 5., WALL, 0.), Storey(5., 8., WINDOWS, 3.)];
    for y in [[20.5, 25.6], [-28.9, -23.8]] {
        w.hall(&roof(Rect(-0.3, 6.4, y[0], y[1]), 10.9, 0.38, 99., GABLE_Y), [0.4, 0.4, 0., 0.], &[small[0], small[1], Storey(8., 11.1, WALL, 0.)]);
    }
    // The low rooms round the main building.
    let low = |top: f64| [Storey(GROUND, 0.8, WALL, 0.), Storey(0.8, 3.4, WINDOWS, 3.2), Storey(3.4, top, WALL, 0.)];
    w.flat(Rect(-14.5, -0.5, 20.5, 27.8), &low(4.5), 4.2, material::LIGHT_MEMBRANE);
    w.flat(Rect(-22.4, -15.5, -23.2, -11.2), &low(4.8), 4.5, material::LIGHT_MEMBRANE);
    w.flat(Rect(10., 20., AXIS + 7., 8.8), &low(3.7), 3.5, TILE);
    w.flat(Rect(11.6, 20., -12.2, AXIS - 6.6), &[Storey(GROUND, 9.6, WALL, 0.)], 9.3, TILE);
    w.hall(&roof(Rect(-30.3, -3.6, -8.1, 4.9), 4.5, 0.42, 7., [0., GABLE, 0., 0.]), [0.6, 0., 0.6, 0.6], &low(4.7));
    w.block(Rect(-6., -2.8, -11.6, -8.), GROUND, 13.6, WALL);
    cloister(w);
    // The Clubhouse and the Nitery.
    let side = |top: f64| [Storey(GROUND, 0.8, WALL, 0.), Storey(0.8, 4., WINDOWS, 3.2), Storey(4., top, WINDOWS, 3.2)];
    w.hall(&roof(Rect(38.6, 69., 21.3, 41.2), 8.3, 0.35, 9.4, HIPPED), [0.7; 4], &side(8.5));
    w.hall(&roof(Rect(40.6, 67.8, -43.2, -25.5), 5.2, 0.4, 5.9, HIPPED), [0.5; 4], &low(5.4));
    w.hall(&roof(Rect(42.4, 66.2, -41.7, -27.6), 8.9, 0.3, 10.1, HIPPED), [0.6; 4], &[Storey(5., 6.2, WALL, 0.), Storey(6.2, 9.1, WINDOWS, 3.2)]);
    // Four lawns between the paths, which meet round the basin.
    for x in [[26_f64, 39., 44.5], [68., 55., 49.5]] {
        for y in [[-19_f64, -9.5, -4.], [16., 6.5, 1.]] {
            for (a, b) in [([x[0], y[0]], [x[2], y[1]]), ([x[0], y[1]], [x[1], y[2]])] {
                w.floor(Rect(a[0].min(b[0]), a[0].max(b[0]), a[1].min(b[1]), a[1].max(b[1])), LAWN, material::LAWN);
            }
        }
    }
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), union)
}
