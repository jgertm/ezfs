//! Model Encina Hall and Encina Commons at Stanford University.
//!
//! The 2020 Santa Clara County lidar gives the plan and each roof. `x` and
//! `y` count from a point in the building, across and along the axis of the
//! Main Quad. Heights count from 23.57 m NAVD 88. Photographs give the
//! porch and the rows of windows:
//! https://commons.wikimedia.org/wiki/File:Encina_Hall_2.jpg
//! https://commons.wikimedia.org/wiki/File:Encina_Hall_in_Fall_2023_2.jpg
use clap::Parser;
use glam::DVec3;
use landmark_format::mesh::{EMBED, material};
use solid::Solid;
use stanford::{Arcade, GABLE_X, GABLE_Y, HIPPED, Rect, Roof, SANDSTONE, SQUARE, STONE, Storey, Works, arches};

const GROUND: f64 = -EMBED;
const WINDOWS: u8 = material::QUAD_WINDOWS;
/// Floor of the porch.
const FLOOR: f64 = 1.5;

fn roof(plan: Rect, eave: f64, slope: f64, top: f64, lifts: [f64; 4]) -> Roof {
    Roof { plan, eave, slope, top, lifts, corners: SQUARE }
}

/// The five arches of the porch, and the marble steps before them.
fn porch(w: &mut Works) {
    let (west, east, front) = (-5.5, 13.9, 23.7);
    let arches = arches(2.3, 3.7, 5, 1.45, 3.);
    w.arcade(&Arcade { from: [east, front].into(), to: [west, front].into(), foot: FLOOR, top: 5.7, arches: &arches, upper: STONE, depth: 0.7, behind: Some((3.2, WINDOWS, 3.7)) });
    for (a, b) in [([east, 20.], [east, front]), ([west, front], [west, 20.])] {
        w.wall(a.into(), b.into(), GROUND, 5.7, STONE);
    }
    w.plain(Rect(west - 0.3, east + 0.3, 20., front + 0.3), 5.7, 6.1, STONE);
    w.floor(Rect(west - 0.3, east + 0.3, 20., front + 0.3), 6.1, material::METAL_ROOF);
    let steps = if w.relief() { 6 } else { 1 };
    for i in 0..steps {
        let top = FLOOR * f64::from(steps - i) / f64::from(steps);
        let y = front + 3.9 * f64::from(i) / f64::from(steps);
        let far = y + 3.9 / f64::from(steps);
        let low = top - FLOOR / f64::from(steps) - 0.1;
        w.floor(Rect(west + 0.4, east - 0.4, y, far), top, material::WHITE_QUARTZ);
        w.face([w.at(west + 0.4, far, low), w.at(east - 0.4, far, low), w.at(west + 0.4, far, top), w.at(east - 0.4, far, top)], DVec3::Y, material::WHITE_QUARTZ);
    }
    for x in [west, east - 0.4] {
        w.block(Rect(x, x + 0.4, front, front + 3.9), GROUND, FLOOR, STONE);
    }
}

/// Encina Commons: a hall between low wings, and the walks to it.
fn commons(w: &mut Works) {
    let low = |top: f64| [Storey(GROUND, 0.8, STONE, 0.), Storey(0.8, 3.8, WINDOWS, 3.), Storey(3.8, top, STONE, 0.)];
    let back = [0.6; 4];
    for x in [[-38.3, -33.4], [40.9, 46.]] {
        let plan = Rect(x[0], x[1], -75.3, -22.);
        w.hall(&roof(plan, 4.1, 0.3, 99., GABLE_Y), [0.4, 0.4, 0., 0.], &[Storey(GROUND, 0.4, STONE, 0.), Storey(0.4, 4.2, material::QUAD_ARCADE, 3.6)]);
    }
    let hall = [Storey(GROUND, 1., STONE, 0.), Storey(1., 7., material::CHURCH_WINDOWS, 3.6), Storey(7., 8.4, STONE, 0.)];
    w.hall(&roof(Rect(-24.2, 31.4, -54.7, -43.6), 8.2, 0.5, 10.3, HIPPED), back, &hall);
    w.hall(&roof(Rect(-2.9, 10.3, -58.9, -42.9), 8.4, 0.4, 99., GABLE_Y), [0.6, 0.6, 0., 0.], &hall);
    w.hall(&roof(Rect(-34.8, 42., -54.7, -43.7), 5., 0.45, 7., HIPPED), back, &low(5.2));
    for x in [[-34.6, -25.], [-17.6, 0.2], [7.4, 25.4], [33., 42.4]] {
        w.hall(&roof(Rect(x[0], x[1], -71., -53.), 5.2, 0.45, 7.7, HIPPED), back, &low(5.4));
    }
    w.hall(&roof(Rect(-34., 41.4, -75.3, -69.4), 4.6, 0.35, 99., GABLE_X), [0., 0., 0.5, 0.5], &low(4.8));
    let gate = [Storey(GROUND, 6., STONE, 0.), Storey(6., 9., WINDOWS, 2.4)];
    w.hall(&roof(Rect(-0.2, 7.9, -76.5, -68.4), 8.8, 0.75, 99., HIPPED), back, &gate);
}

fn hall(out: &mut Solid) {
    let w = &mut Works { out, datum: 0.21, finish: SANDSTONE };
    porch(w);
    let rows = |bay: f64| {
        [
            Storey(GROUND, 0.9, STONE, 0.),
            Storey(0.9, 4.4, WINDOWS, bay),
            Storey(4.4, 7.4, WINDOWS, bay),
            Storey(7.4, 10.9, material::CHURCH_WINDOWS, bay),
            Storey(10.9, 11.6, STONE, 0.),
            Storey(11.6, 14.3, WINDOWS, bay),
        ]
    };
    let back = [0.9; 4];
    w.hall(&roof(Rect(-37., 42., -0.9, 21.4), 13.9, 0.64, 18.7, GABLE_X), [0., 0., 0.9, 0.9], &rows(2.3));
    w.hall(&roof(Rect(-45.2, -26., -22.6, 24.6), 13.9, 0.6, 18.35, HIPPED), back, &rows(2.4));
    w.hall(&roof(Rect(33.7, 53.2, -22.6, 24.7), 13.8, 0.6, 18.65, HIPPED), back, &rows(2.4));
    // The dining hall behind the middle, with its cross wing.
    let low = [Storey(GROUND, 1., STONE, 0.), Storey(1., 5., WINDOWS, 2.6), Storey(5., 6.4, STONE, 0.), Storey(6.4, 10.4, material::CHURCH_WINDOWS, 2.8), Storey(10.4, 11.5, STONE, 0.)];
    w.hall(&roof(Rect(-7.4, 15., -22.6, 4.), 11.2, 0.63, 18.3, [0., 0., 0., stanford::GABLE]), [0.8, 0.8, 0.8, 0.], &low);
    w.hall(&roof(Rect(-12.6, 19.8, -16., -3.4), 11.2, 0.62, 14.8, HIPPED), [0.8; 4], &low);
    commons(w);
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), hall)
}
