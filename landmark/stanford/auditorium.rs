//! Model Memorial Auditorium at Stanford University.
//!
//! The 2020 Santa Clara County lidar gives the plan and each roof. `x` and
//! `y` count from a point in the building, across and along the axis of the
//! Main Quad. Heights count from 23.95 m NAVD 88. Photographs give the
//! portal and the windows:
//! https://commons.wikimedia.org/wiki/File:Stanford_Memorial_Auditorium_from_above.jpg
//! https://commons.wikimedia.org/wiki/File:Stanford_Memorial_Auditorium.jpg
//! https://commons.wikimedia.org/wiki/File:Stanford_University_from_Hoover_Tower_May_2011_003.jpg
use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::mesh::{EMBED, material};
use solid::Solid;
use stanford::{Arcade, Arch, GABLE, HIPPED, Line, Opening, Rect, Roof, SQUARE, STUCCO, Storey, Works};

const GROUND: f64 = -EMBED;
const WALL: u8 = material::CAMPUS_STUCCO;
const WINDOWS: u8 = material::STUCCO_WINDOWS;
const GLASS: u8 = material::UNLIT_GLAZING;
/// The axis of the building.
const AXIS: f64 = -1.;
/// The terrace in front of the portal.
const TERRACE: f64 = 1.5;

fn roof(plan: Rect, eave: f64, slope: f64, top: f64, lifts: [f64; 4]) -> Roof {
    Roof { plan, eave, slope, top, lifts, corners: SQUARE }
}

/// The portal: one deep arch under a gable, and its stairs.
fn portal(w: &mut Works) {
    let (half, front, back) = (4.8, -36.2, -33.6);
    let (from, to) = (DVec2::new(AXIS - half, front), DVec2::new(AXIS + half, front));
    w.arcade(&Arcade {
        from,
        to,
        foot: TERRACE,
        top: 10.7,
        arches: &[Arch { middle: half, half: 2.5, spring: 7.4 }],
        upper: WALL,
        depth: 1.4,
        behind: Some((1.6, WALL, 9.6)),
    });
    for (a, b) in [([AXIS + half, front], [AXIS + half, back]), ([AXIS - half, back], [AXIS - half, front])] {
        w.wall(a.into(), b.into(), GROUND, 10.7, WALL);
    }
    let gable = Roof { plan: Rect(AXIS - 5.2, AXIS + 5.2, front - 0.02, back), eave: 10.5, slope: 0.54, top: 99., lifts: [0., 0., GABLE, GABLE], corners: SQUARE };
    w.roof(&gable);
    if w.relief() {
        let deep = Line([AXIS - half, front + 1.6], [AXIS + half, front + 1.6]);
        w.openings(deep, &[Opening { middle: half, half: 1.6, sill: TERRACE, spring: 6.4, rise: 1.6 }], GLASS);
        for i in 0..8 {
            let top = TERRACE * f64::from(8 - i) / 8.;
            let near = -41.4 - 0.42 * f64::from(i);
            w.face([w.at(-5.6, near, top - 0.19), w.at(3.6, near, top - 0.19), w.at(-5.6, near, top), w.at(3.6, near, top)], DVec3::NEG_Y, material::CONCRETE);
            w.floor(Rect(-5.6, 3.6, near, near + 0.42), top, material::CONCRETE);
        }
        for x in [-6.6, 3.6] {
            w.block(Rect(x, x + 1., -44.6, front), GROUND, TERRACE + 0.6, WALL);
        }
    }
    w.block(Rect(-5.6, 3.6, -41.4, front), GROUND, TERRACE, material::QUAD_PAVING);
}

fn auditorium(out: &mut Solid) {
    let w = &mut Works { out, datum: 0., finish: STUCCO };
    portal(w);
    let plain = |top: f64| [Storey(GROUND, top, WALL, 0.)];
    // The stage tower, the house and the block over the foyer.
    w.hall(&roof(Rect(-15.4, 13.3, 13.2, 32.2), 22.1, 0.65, 26.8, HIPPED), [0.7; 4], &plain(22.4));
    w.hall(&roof(Rect(-15.2, 13.2, -30.3, 13.9), 14.9, 0.5, 18.85, [0., 0., 0., GABLE]), [0.7, 0.7, 0.7, 0.], &plain(15.2));
    w.floor(Rect(-7.2, 5.2, -22.3, 13.3), 18.88, material::QUAD_PAVING);
    let centre = Rect(-7.9, 5.9, -35.2, -22.);
    w.hall(&roof(centre, 15., 0.45, 99., [0., 0., 0., GABLE]), [0.7, 0.7, 0.7, 0.], &[Storey(GROUND, 12.8, WALL, 0.), Storey(12.8, 14.3, WINDOWS, 2.4), Storey(14.3, 15.3, WALL, 0.)]);
    // The two towers beside the house, and the low rooms at their feet.
    for (plan, lifts) in [(Rect(-23., -14.5, -30., -14.3), [0., GABLE, 0., 0.]), (Rect(12.5, 20.4, -30., -14.3), [GABLE, 0., 0., 0.])] {
        let storeys = [Storey(GROUND, 1.2, WALL, 0.), Storey(1.2, 3.8, WINDOWS, 3.2), Storey(3.8, 7., WALL, 0.), Storey(7., 9.4, WINDOWS, 4.), Storey(9.4, 12.1, WALL, 0.)];
        w.hall(&roof(plan, 11.9, 0.5, 14., lifts), [0.6; 4], &storeys);
    }
    let low = [Storey(GROUND, 1.2, WALL, 0.), Storey(1.2, 3.7, WINDOWS, 3.2), Storey(3.7, 5., WALL, 0.)];
    for (plan, lifts) in [
        (Rect(-15.3, -7.2, -35.2, -29.6), [0., GABLE, 0., GABLE]),
        (Rect(5.2, 13.3, -35.2, -29.6), [GABLE, 0., 0., GABLE]),
        // The aisles.
        (Rect(-20.2, -14.5, -14.5, 8.4), [0., GABLE, GABLE, GABLE]),
        (Rect(12.5, 18.4, -14.5, 8.4), [GABLE, 0., GABLE, GABLE]),
    ] {
        w.hall(&roof(plan, 4.8, 0.45, 7.2, lifts), [0.5; 4], &low);
    }
    // The wings of the stage, with a lower row of rooms on both sides.
    for (plan, lifts) in [(Rect(-34.9, -14.5, 13.4, 32.4), [0., GABLE, 0., 0.]), (Rect(12.5, 32.2, 13.4, 32.4), [GABLE, 0., 0., 0.])] {
        let storeys = [Storey(GROUND, 5.4, WALL, 0.), Storey(5.4, 7.8, WINDOWS, 3.6), Storey(7.8, 8.8, WALL, 0.)];
        w.hall(&roof(plan, 8.5, 0.46, 11.65, lifts), [0.5; 4], &storeys);
        for (y, lean) in [([7.8, 14.], [lifts[0], lifts[1], 0., GABLE]), ([31.8, 38.], [lifts[0], lifts[1], GABLE, 0.])] {
            w.hall(&roof(Rect(plan.0, plan.1, y[0], y[1]), 4.7, 0.45, 6.1, lean), [0.4; 4], &low);
        }
    }
    w.hall(&roof(Rect(-15.2, 13.2, 31.5, 44.2), 8.8, 0.5, 11.6, [0., 0., GABLE, 0.]), [0.5; 4], &[Storey(GROUND, 9., WALL, 0.)]);
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), auditorium)
}
