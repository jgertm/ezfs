//! Model the Jen-Hsun Huang Engineering Center at Stanford University.
//!
//! The 2020 Santa Clara County lidar gives the plan and each roof. `x` and
//! `y` count from a point in the building, across and along the axis of the
//! Main Quad. Heights count from 30.73 m NAVD 88. Photographs give the
//! openings:
//! https://commons.wikimedia.org/wiki/File:Jen-Hsun_Huang_Engineering_Center_1.jpg
//! https://commons.wikimedia.org/wiki/File:Jen-Hsun_Huang_Engineering_Center_2.jpg
//! https://commons.wikimedia.org/wiki/File:Jen-Hsun_Huang_Engineering_Center_3.jpg
//! https://commons.wikimedia.org/wiki/File:Jen-Hsun_Huang_Engineering_Center_in_2016.jpg
use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::mesh::{EMBED, material};
use solid::Solid;
use stanford::{Arcade, Finish, Line, Opening, Rect, SANDSTONE, Storey, TILE, Works, arches};

/// The ground south of the building is 5 m below the ground at its front.
const LOW: f64 = -5. - EMBED;
const WALL: u8 = material::LIMESTONE;
const WINDOWS: u8 = material::LIMESTONE_WINDOWS;
const GLASS: u8 = material::UNLIT_GLAZING;
const ROOF: u8 = material::LIGHT_MEMBRANE;
/// Corners of the pavilion, anticlockwise from the west end of its south
/// side.
const PAVILION: [[f64; 2]; 8] = [[-5.9, 1.9], [6.8, 1.9], [14.9, 9.9], [14.9, 20.3], [6.8, 28.], [-5.9, 28.], [-14., 20.3], [-14., 9.9]];
/// The eaves of the main roof, and the edge of the well in it.
const EAVES: Rect = Rect(-39.9, 31.2, -39.5, -8.4);
const WELL: Rect = Rect(-31., 22.3, -30.2, -17.2);

fn corners(r: Rect) -> [DVec2; 4] {
    [[r.0, r.2], [r.1, r.2], [r.1, r.3], [r.0, r.3]].map(DVec2::from)
}

fn pavilion(w: &mut Works) {
    let top = 16.4;
    let deck = 15.2;
    let ring = PAVILION.map(DVec2::from);
    let middle = DVec2::new(0.45, 15.);
    for i in 0..8 {
        let (a, b) = (ring[i], ring[(i + 1) % 8]);
        let length = a.distance(b);
        let line = Line(a.into(), b.into());
        w.wall(a, b, LOW, 0.4, material::CONCRETE);
        if w.relief() {
            w.wall(a, b, 0.4, top - 0.7, WALL);
            w.wall(a, b, top - 0.7, top, material::CONCRETE);
            let half = length / 2.;
            // A terrace under one flat arch on each side.
            let wide = Opening { middle: half, half: 3.6, sill: 10.8, spring: 13., rise: 1.1 };
            if i % 2 == 0 {
                w.openings(line, &[wide, Opening { half: 3.4, sill: 5.4, spring: 9.2, rise: 0., ..wide }, Opening { half: 3.4, sill: 0.4, spring: 4.5, rise: 0., ..wide }], GLASS);
            } else {
                let row = |sill: f64, spring: f64| [-2.8, 0., 2.8].map(|s| Opening { middle: half + s, half: 0.85, sill, spring, rise: 0. });
                w.openings(line, &[wide], GLASS);
                w.openings(line, &row(5.6, 9.2), GLASS);
                w.openings(line, &row(0.8, 4.4), GLASS);
            }
        } else {
            for z in [[0.4, 5.], [5., 10.], [10., 14.6]] {
                w.bays(a, b, z[0], z[1], WINDOWS, [3., 1.]);
            }
            w.wall(a, b, 14.6, top, WALL);
        }
        let inner = [a, b].map(|p| p + (middle - p).normalize() * 0.6);
        let at = |p: DVec2, z: f64| w.at(p.x, p.y, z);
        let (rim, inside) = ([at(a, top), at(b, top), at(inner[0], top), at(inner[1], top)], [at(inner[1], deck), at(inner[0], deck), at(inner[1], top), at(inner[0], top)]);
        let floor = [at(inner[0], deck), at(inner[1], deck), at(middle, deck), at(middle, deck)];
        w.face(rim, DVec3::Z, material::CONCRETE);
        w.face(inside, (middle - a).extend(0.), WALL);
        w.face(floor, DVec3::Z, ROOF);
    }
    w.block(Rect(-2.4, 3.4, 13.3, 16.6), deck, 17.3, WALL);
}

/// The tiled roof goes round a well with the plant and two skylights.
fn main_block(w: &mut Works) {
    let walls = Rect(EAVES.0 + 1.7, EAVES.1 - 1.7, EAVES.2 + 1.7, EAVES.3 - 1.7);
    let (a, b, wall) = (corners(EAVES), corners(WELL), corners(walls));
    for i in 0..4 {
        let j = (i + 1) % 4;
        let at = |p: DVec2, z: f64| w.at(p.x, p.y, z);
        let slope = [at(a[i], 15.3), at(a[j], 15.3), at(b[i], 18.9), at(b[j], 18.9)];
        let soffit = [at(a[i], 15.3), at(a[j], 15.3), at(wall[i], 15.3), at(wall[j], 15.3)];
        w.face(slope, DVec3::Z, TILE);
        w.wall(b[j], b[i], 14.3, 18.9, material::METAL_ROOF);
        if w.relief() {
            w.face(soffit, DVec3::NEG_Z, material::WEATHERED_COPPER);
        }
        // The top storey stands back under the eaves.
        let length = wall[i].distance(wall[j]);
        w.wall(wall[i], wall[j], LOW, 0.5, material::CONCRETE);
        for z in [[0.5, 5.], [5., 9.], [9., 13.2]] {
            w.bays(wall[i], wall[j], z[0], z[1], WINDOWS, [(length / 3.3).round(), 1.]);
        }
        w.bays(wall[i], wall[j], 13.2, 15.3, material::CAMPUS_CURTAIN, [(length / 3.3).round(), 1.]);
    }
    w.floor(WELL, 14.4, ROOF);
    w.block(Rect(-30.6, -20.4, -28.6, -21.), 14.4, 18.4, material::METAL_ROOF);
    w.block(Rect(-20.4, -3.6, -28., -26.), 14.4, 17., material::METAL_ROOF);
    for x in [-17.6, 2.7] {
        let (plan, eave) = (Rect(x, x + 11., -25., -18.), 17.9);
        w.block(plan, 14.4, eave, WALL);
        // The glass of a skylight rises to the north.
        let Rect(w0, e, s, n) = plan;
        w.face([w.at(w0, s, eave), w.at(e, s, eave), w.at(w0, n, 22.5), w.at(e, n, 22.5)], DVec3::Z, GLASS);
        w.face([w.at(w0, n, eave), w.at(e, n, eave), w.at(w0, n, 22.5), w.at(e, n, 22.5)], DVec3::Y, GLASS);
        for (x, out) in [(w0, DVec3::NEG_X), (e, DVec3::X)] {
            w.face([w.at(x, s, eave), w.at(x, n, eave), w.at(x, n, 22.5), w.at(x, n, 22.5)], out, GLASS);
        }
    }
}

fn center(out: &mut Solid) {
    let w = &mut Works { out, datum: 0., finish: Finish { wall: WALL, windows: WINDOWS, ..SANDSTONE } };
    pavilion(w);
    main_block(w);
    // The glass link, and the stairs at the east end.
    let floors = [Storey(LOW, 0.4, material::CONCRETE, 0.), Storey(0.4, 4.6, material::CAMPUS_CURTAIN, 1.6), Storey(4.6, 8.8, material::CAMPUS_CURTAIN, 1.6), Storey(8.8, 13.1, material::CAMPUS_CURTAIN, 1.6)];
    w.flat(Rect(-6., 7., -10.1, 2.6), &floors, 13.1, ROOF);
    w.flat(Rect(29.5, 34.3, -37.3, -10.6), &[Storey(LOW, 13.7, WALL, 0.)], 13.6, ROOF);
    // The arcades along the front carry terraces.
    for (x, top) in [([-50., -6.], 5.2), ([7., 44.], 5.7)] {
        let length: f64 = x[1] - x[0];
        let count = (length / 5.2).round();
        let pitch = length / count;
        w.arcade(&Arcade { from: [x[1], -4.].into(), to: [x[0], -4.].into(), foot: 0.1, top, arches: &arches(pitch / 2., pitch, count as usize, 1.65, 2.5), upper: WALL, depth: 0.7, behind: Some((4., WINDOWS, 5.2)) });
        w.floor(Rect(x[0], x[1], -11.9, -4.), top, material::CONCRETE);
        let end = if x[0] < 0. { x[0] } else { x[1] };
        let ends = if x[0] < 0. { [-4., -11.9] } else { [-11.9, -4.] };
        w.wall([end, ends[0]].into(), [end, ends[1]].into(), LOW, top, WALL);
    }
    w.block(Rect(-38.2, -16., -9., -4.6), 8.7, 9.2, material::WEATHERED_COPPER);
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), center)
}
