//! Model the Bing Wing of the Cecil H. Green Library at Stanford University.
//!
//! The 2020 Santa Clara County lidar gives the plan and each roof. `x` and
//! `y` count from a point in the building, across and along the axis of the
//! Main Quad. Heights count from 26.11 m NAVD 88. Photographs give the
//! arches, the windows and the doors of the front:
//! https://commons.wikimedia.org/wiki/File:Stanford_University_Green_Library_Bing_Wing.jpg
//! https://commons.wikimedia.org/wiki/File:Bing_Wing,_Green_Library_facade_1.jpg
//! https://commons.wikimedia.org/wiki/File:Bing_Wing,_Green_Library_facade_2.jpg
use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::mesh::{EMBED, material};
use solid::Solid;
use stanford::{Arcade, Arch, GABLE, HIPPED, Line, Opening, Rect, Roof, SANDSTONE, SQUARE, STONE, Storey, TILE, Works};

const GROUND: f64 = -EMBED;
const WINDOWS: u8 = material::QUAD_WINDOWS;
const TALL: u8 = material::CHURCH_WINDOWS;
const GLASS: u8 = material::UNLIT_GLAZING;
/// Floor of the entrance, over eight steps.
const FLOOR: f64 = 1.3;
/// The front wall and its two ends.
const FRONT: f64 = -40.2;
const ENDS: [f64; 2] = [4.8, -25.4];
/// Middles of the three great arches along the front, from its north end.
const ARCHES: [f64; 3] = [5.1, 15.1, 25.1];

fn roof(plan: Rect, eave: f64, slope: f64, top: f64, lifts: [f64; 4]) -> Roof {
    Roof { plan, eave, slope, top, lifts, corners: SQUARE }
}

/// The west front: three arches with glass, and a row of slots over them.
fn front(w: &mut Works) {
    let place = |s: f64, back: f64| DVec2::new(FRONT + back, ENDS[0] - s);
    let line = Line(place(0., 0.).into(), place(ENDS[0] - ENDS[1], 0.).into());
    let arches = ARCHES.map(|middle| Arch { middle, half: 3.1, spring: 11.7 });
    w.arcade(&Arcade { from: line.0.into(), to: line.1.into(), foot: FLOOR, top: 20.4, arches: &arches, upper: STONE, depth: 1.3, behind: None });
    let slots = |s: f64| [-2., -1., 0., 1., 2.].map(|k| Opening { middle: s + 1.2 * k, half: 0.38, sill: 17.1, spring: 19.2, rise: 0. });
    if !w.relief() {
        return;
    }
    for s in ARCHES {
        w.openings(line, &slots(s), GLASS);
        let mut back = |foot: f64, top: f64, finish: u8, bays: [f64; 2]| w.bays(place(s - 3.1, 1.3), place(s + 3.1, 1.3), foot, top, finish, bays);
        back(FLOOR, 5.2, material::WEATHERED_COPPER, [2., 1.]);
        back(5.2, 7.6, STONE, [6.2, 2.4]);
        back(7.6, 14.9, material::CAMPUS_CURTAIN, [5., 6.]);
        let [a, b, c, d] = [(s - 3.1, 0.), (s + 3.1, 0.), (s - 3.1, 1.3), (s + 3.1, 1.3)].map(|(s, back)| place(s, back)).map(|p| w.at(p.x, p.y, FLOOR));
        w.face([a, b, c, d], DVec3::Z, STONE);
        // The steps to the doors, and a column between them.
        for (k, z) in [0.44, 0.87, FLOOR].into_iter().enumerate() {
            let near = FRONT - 0.35 - 0.7 * (2 - k) as f64;
            w.block(Rect(near, FRONT, ENDS[0] - s - 3.4, ENDS[0] - s + 3.4), GROUND, z - 0.02, STONE);
        }
        w.turned(place(s, 0.6), &[[0.4, FLOOR], [0.4, 5.2]], [0., 360.], 6, STONE, None);
        w.block(Rect(FRONT + 0.2, FRONT + 1.3, ENDS[0] - s - 3.1, ENDS[0] - s + 3.1), 4.7, 5.6, STONE);
    }
    // The buttresses stand out of the wall between the arches.
    for s in [10.1, 20.1] {
        w.block(Rect(FRONT - 0.7, FRONT, ENDS[0] - s - 1.5, ENDS[0] - s + 1.5), GROUND, 15.6, STONE);
    }
}

fn library(out: &mut Solid) {
    let w = &mut Works { out, datum: 0.32, finish: SANDSTONE };
    front(w);
    let block = Rect(FRONT, -22.4, ENDS[1], ENDS[0]);
    for (a, b) in [([block.0, block.2], [block.1, block.2]), ([block.1, block.2], [block.1, block.3]), ([block.1, block.3], [block.0, block.3])] {
        w.wall(a.into(), b.into(), GROUND, 16.6, STONE);
        w.bays(a.into(), b.into(), 16.6, 20.4, WINDOWS, [8., 1.]);
    }
    w.roof(&roof(Rect(-41.3, -21.3, -26.5, 5.9), 20.2, 0.57, 99., HIPPED));
    let wing = |top: f64| [Storey(GROUND, 1.3, STONE, 0.), Storey(1.3, 5.8, WINDOWS, 3.4), Storey(5.8, 8., STONE, 0.), Storey(8., 14., TALL, 3.6), Storey(14., top, STONE, 0.)];
    // The deck of the stacks, with the monitors on it.
    w.hall(&roof(Rect(-22.4, -3.4, -26., 6.), 19.4, 0.55, 20.7, HIPPED), [0.6; 4], &[Storey(GROUND, 19.6, STONE, 0.)]);
    w.block(Rect(-25.5, -13.3, -7.2, -3.2), 20., 22.7, STONE);
    w.block(Rect(-25., -20., -12.8, -11.), 20., 22.6, STONE);
    w.block(Rect(-17.3, -9.4, -15.6, -11.9), 20., 21.4, STONE);
    w.block(Rect(-17., -8.5, -19.4, -17.), 20., 21.7, STONE);
    // The reading rooms on the north and the south side, and the east range.
    w.hall(&roof(Rect(-34.9, 33., 2.4, 19.3), 15.2, 0.5, 99., [0., 0., 0.45, 0.]), [0.9; 4], &wing(15.4));
    w.hall(&roof(Rect(-34.9, 33., -39.5, -22.8), 15.2, 0.5, 19.5, [0., 0., 0., 0.4]), [0.9; 4], &wing(15.4));
    w.hall(&roof(Rect(19.2, 28., -25., 4.), 15.3, 0.48, 99., HIPPED), [0.6; 4], &wing(15.5));
    w.block(Rect(17.2, 19.8, -24., -9.7), 10., 17.9, STONE);
    w.block(Rect(17.2, 22.4, -9.7, -1.8), 15., 19.9, STONE);
    w.block(Rect(3., 13., -27., -23.), 15., 19.5, STONE);
    w.flat(Rect(27.4, 40.6, -23.2, 3.), &wing(14.4), 13.9, TILE);
    w.block(Rect(27.4, 40., -16.9, -12.1), 13.9, 15.9, STONE);
    w.block(Rect(27.4, 40., -11., -5.8), 13.9, 16.2, STONE);
    // The courts, and the lantern over the stairs.
    w.floor(Rect(-3.5, 10.8, -24., 4.), 14.2, material::LIGHT_MEMBRANE);
    w.floor(Rect(10.8, 17.2, -24., 4.), 10.8, material::LIGHT_MEMBRANE);
    w.block(Rect(-3.6, 11., -17.7, -3.), 10.8, 17.2, STONE);
    let lantern = DVec2::new(3.8, -10.1);
    w.turned(lantern, &[[4.2, 17.2], [4.2, 21.8]], [22.5, 382.5], 8, WINDOWS, Some([1., 1.]));
    w.turned(lantern, &[[4.5, 21.8], [0., 23.9]], [22.5, 382.5], 8, TILE, None);
    // The colonnades beside the front.
    for [s, n] in [[5.4, 19.2], [-47.4, -26.]] {
        w.roof(&roof(Rect(-38.4, -34., s, n), 5.4, 0.42, 7., [0., GABLE, 0., 0.]));
        w.wall([-38., n - 0.4].into(), [-38., s + 0.4].into(), GROUND, FLOOR, STONE);
        w.bays([-38., n - 0.4].into(), [-38., s + 0.4].into(), FLOOR, 5.5, material::QUAD_ARCADE, [7., 1.]);
        for (y, turn) in [(n - 0.4, [-34., -38.]), (s + 0.4, [-38., -34.])] {
            w.wall([turn[0], y].into(), [turn[1], y].into(), GROUND, 5.5, STONE);
        }
    }
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), library)
}
