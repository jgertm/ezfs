//! Model the Stanford Mausoleum, a granite temple of 1889.
//!
//! The 2020 Santa Clara County lidar gives the plan and the heights of the
//! roof, the podium, the steps and the sphinxes. Heights are m above the
//! ground. `y` points out of the front, 138.7 degrees east of grid north.
//! No published dimensions were found. Photographs give the columns, the
//! door, the panel and the sphinxes, on the scale of the lidar:
//! https://commons.wikimedia.org/wiki/File:Stanford_Mausoleum_front.JPG
//! https://commons.wikimedia.org/wiki/File:Stanford_Mausoleum_front_side.JPG
//! https://commons.wikimedia.org/wiki/File:Stanford_Moseleum,_front,_March_2019.jpg
use clap::Parser;
use glam::DVec2;
use landmark_format::mesh::{EMBED, material};
use solid::Solid;
use stanford::{Rect, SANDSTONE, Works};

const GRANITE: u8 = material::CIVIC_GRANITE;
const MARBLE: u8 = material::WHITE_QUARTZ;
const BRONZE: u8 = material::WEATHERED_COPPER;

/// Tops of the two tiers of the podium. The landing is level with the first.
const PLINTH: f64 = 0.62;
const PODIUM: f64 = 1.75;
/// Underside and top of the beam on the columns, and the line of the eaves.
const BEAM: f64 = 5.3;
const EAVE: f64 = 6.15;
const RIDGE: f64 = 7.8;
/// Outer faces of the corner piers, and the half width of the eaves.
const FRONT: f64 = 2.95;
const BACK: f64 = -7.35;
const SIDE: f64 = 3.7;
const EAVES: f64 = 4.;
/// Depth of the walls behind the faces of the corner piers.
const RECESS: f64 = 0.45;
const PIER: f64 = 0.65;
/// The sides of the arms with the sphinxes, and their ends.
const ARM: [f64; 2] = [2.6, 4.05];
const ARM_FRONT: f64 = 5.2;
const ARM_BACK: f64 = -8.9;
/// Half the width of the frame of the door.
const DOORWAY: f64 = 1.05;

/// One end of the building: the direction out of it, and its face.
#[derive(Clone, Copy)]
struct End {
    out: f64,
    face: f64,
}

/// A rectangle from distances out of a face.
fn rect(end: End, [x0, x1]: [f64; 2], [y0, y1]: [f64; 2]) -> Rect {
    let (a, b) = (end.face + end.out * y0, end.face + end.out * y1);
    Rect(x0, x1, a.min(b), a.max(b))
}

/// A block whose top has another rectangle than its foot.
fn tapered(w: &mut Works, foot: Rect, top: Rect, [z0, z1]: [f64; 2], material: u8) {
    let corners = |r: Rect| [[r.0, r.2], [r.1, r.2], [r.1, r.3], [r.0, r.3]].map(DVec2::from);
    let (a, b) = (corners(foot), corners(top));
    let middle = DVec2::new(foot.0 + foot.1, foot.2 + foot.3) / 2.;
    for i in 0..4 {
        let j = (i + 1) % 4;
        let out = ((a[i] + a[j]) / 2. - middle).extend(1e-3);
        w.face([w.at(a[i].x, a[i].y, z0), w.at(a[j].x, a[j].y, z0), w.at(b[i].x, b[i].y, z1), w.at(b[j].x, b[j].y, z1)], out, material);
    }
    w.floor(top, z1, material);
}

/// A sphinx that lies on an arm and looks out of the building. `y` counts
/// from the end of the arm toward the building.
fn sphinx(w: &mut Works, end: End, x: f64) {
    let foot = PODIUM + 0.06;
    let mut part = |half: [f64; 2], low: [f64; 2], high: [f64; 2], z: [f64; 2], side: f64| {
        let plan = |half: f64, y: [f64; 2]| rect(end, [x + side - half, x + side + half], y.map(|y| -y));
        tapered(w, plan(half[0], low), plan(half[1], high), z.map(|z| foot + z), MARBLE);
    };
    part([0.33, 0.24], [0.75, 1.72], [0.75, 1.62], [0., 0.5], 0.);
    part([0.27, 0.18], [0.55, 1.0], [0.62, 0.95], [0., 0.66], 0.);
    for side in [-0.2, 0.2] {
        part([0.09, 0.07], [0.12, 0.8], [0.16, 0.8], [0., 0.19], side);
    }
    // The headcloth, and the face in front of it.
    part([0.27, 0.17], [0.62, 0.9], [0.62, 0.9], [0.5, 1.], 0.);
    part([0.17, 0.09], [0.62, 0.9], [0.66, 0.84], [1., 1.14], 0.);
    part([0.09, 0.11], [0.54, 0.7], [0.52, 0.7], [0.68, 1.], 0.);
}

fn mausoleum(out: &mut Solid) {
    let mut w = Works { out, datum: 0., finish: SANDSTONE };
    let (front, back) = (End { out: 1., face: FRONT }, End { out: -1., face: BACK });
    let relief = w.relief();
    // The podium, with the arms at both ends.
    let tier = |w: &mut Works, by: f64, foot: f64, top: f64, cut: bool| {
        // The door stands in a cut through the front of the upper tier.
        let main = if cut { FRONT - RECESS } else { FRONT + by };
        w.block(Rect(-ARM[0], ARM[0], BACK - by, main), foot, top, GRANITE);
        for side in [-1., 1.] {
            let span = |a: f64, b: f64| [(a * side).min(b * side), (a * side).max(b * side)];
            let [x0, x1] = span(ARM[0], ARM[1] + by);
            w.block(Rect(x0, x1, ARM_BACK - by, ARM_FRONT + by), foot, top, GRANITE);
            if cut {
                let [x0, x1] = span(DOORWAY, ARM[0]);
                w.block(Rect(x0, x1, main, FRONT), foot, top, GRANITE);
            }
        }
    };
    tier(&mut w, 0.25, -EMBED, PLINTH, false);
    tier(&mut w, 0., PLINTH, PODIUM, relief);
    // The landing and the four steps to it.
    if relief {
        for i in 0..4 {
            let top = PLINTH * f64::from(4 - i) / 4.;
            let near = FRONT + 1.35 + 0.33 * f64::from(i);
            w.block(Rect(-ARM[0], ARM[0], FRONT, near), if i == 3 { -EMBED } else { 0. }, top, GRANITE);
        }
        for end in [front, back] {
            for side in [-1., 1.] {
                let tip = if end.out > 0. { ARM_FRONT } else { ARM_BACK };
                sphinx(&mut w, End { face: tip, ..end }, side * 3.3);
            }
        }
    } else {
        w.block(Rect(-ARM[0], ARM[0], FRONT, FRONT + 1.8), -EMBED, PLINTH / 2., GRANITE);
    }
    // The walls, with the piers on their corners.
    let outer = Rect(-SIDE, SIDE, BACK, FRONT);
    if relief {
        // The corners of a recessed wall see no sky. A narrow border keeps
        // that shade out of the middle of the wall.
        let (x, s, n) = (SIDE - PIER, BACK + PIER, FRONT - PIER);
        let wall = |w: &mut Works, a: [f64; 2], b: [f64; 2]| {
            let (a, b) = (DVec2::from(a), DVec2::from(b));
            let edge = 0.35 / a.distance(b);
            let across = [0., edge, 1. - edge, 1.];
            for z in [PODIUM, PODIUM + 0.3, BEAM - 0.6, BEAM].windows(2) {
                for t in across.windows(2) {
                    w.wall(a.lerp(b, t[0]), a.lerp(b, t[1]), z[0], z[1], GRANITE);
                }
            }
        };
        wall(&mut w, [-x, BACK + RECESS], [x, BACK + RECESS]);
        wall(&mut w, [x, FRONT - RECESS], [-x, FRONT - RECESS]);
        wall(&mut w, [SIDE - RECESS, s], [SIDE - RECESS, n]);
        wall(&mut w, [RECESS - SIDE, n], [RECESS - SIDE, s]);
        for x in [-SIDE, SIDE - PIER] {
            for y in [BACK, FRONT - PIER] {
                w.plain(Rect(x, x + PIER, y, y + PIER), PODIUM, BEAM, GRANITE);
            }
        }
        let radius = 0.21;
        let line = RECESS / 2.;
        let pitch = (FRONT - BACK - PIER) / 8.;
        let flank = (1..8).flat_map(|i| [-1., 1.].map(|side| (DVec2::new(side * (SIDE - line), BACK + PIER / 2. + pitch * f64::from(i)), false)));
        let ends = [FRONT - line, BACK + line].into_iter().flat_map(|y| [-2.46, -1.64, 1.64, 2.46].map(|x| (DVec2::new(x, y), true)));
        let facets = if w.finest() { 10 } else { 6 };
        for (at, across) in flank.chain(ends) {
            w.turned(at, &[[radius, PODIUM], [radius * 0.86, BEAM - 0.2]], [0., 360.], facets, GRANITE, None);
            if w.finest() {
                // The base, and the capital with its two scrolls.
                w.turned(at, &[[radius * 1.35, PODIUM], [radius * 1.35, PODIUM + 0.12], [radius, PODIUM + 0.18]], [0., 360.], facets, GRANITE, None);
                let (x, y) = if across { (0.32, 0.2) } else { (0.2, 0.32) };
                w.plain(Rect(at.x - x, at.x + x, at.y - y, at.y + y), BEAM - 0.22, BEAM, GRANITE);
                w.face([w.at(at.x - x, at.y - y, BEAM - 0.22), w.at(at.x + x, at.y - y, BEAM - 0.22), w.at(at.x - x, at.y + y, BEAM - 0.22), w.at(at.x + x, at.y + y, BEAM - 0.22)], glam::DVec3::NEG_Z, GRANITE);
            }
        }
        // The beam has an underside over the columns.
        let soffit = |r: Rect, z: f64| [w.at(r.0, r.2, z), w.at(r.1, r.2, z), w.at(r.0, r.3, z), w.at(r.1, r.3, z)];
        let faces = [soffit(outer, BEAM), soffit(outer.grown(EAVES - SIDE), EAVE - 0.3)];
        for face in faces {
            w.face(face, glam::DVec3::NEG_Z, GRANITE);
        }
        w.plain(outer, BEAM, EAVE - 0.3, GRANITE);
    } else {
        w.plain(outer, PODIUM, EAVE - 0.3, GRANITE);
    }
    // The door stands on the landing. Its frame and the panel over it stand
    // out of the wall.
    let mut door = |low: f64, y: f64| {
        let corner = |x: f64, z: f64| w.at(x, y, z);
        let face = [corner(0.75, low), corner(-0.75, low), corner(0.75, 3.35), corner(-0.75, 3.35)];
        w.face(face, glam::DVec3::Y, BRONZE);
    };
    if relief {
        let wall = End { face: FRONT - RECESS, ..front };
        door(PLINTH, wall.face + 0.07);
        w.block(rect(wall, [-DOORWAY, DOORWAY], [0., 0.06]), PLINTH, 3.62, GRANITE);
        w.block(rect(wall, [-DOORWAY, DOORWAY], [0., 0.06]), 3.95, 4.95, GRANITE);
    } else {
        door(PODIUM, FRONT + 0.02);
    }
    // The cornice, the gables and the roof. The slab of each gable stands
    // over the roof between them.
    let eaves = outer.grown(EAVES - SIDE);
    w.plain(eaves, EAVE - 0.3, EAVE, GRANITE);
    let slope = |w: &mut Works, [s, n]: [f64; 2], lift: f64| {
        for side in [-1., 1.] {
            let corner = [w.at(side * EAVES, s, EAVE + lift), w.at(side * EAVES, n, EAVE + lift), w.at(0., s, RIDGE + lift), w.at(0., n, RIDGE + lift)];
            w.face(corner, glam::DVec3::Z, GRANITE);
        }
    };
    slope(&mut w, [eaves.2, eaves.3], 0.);
    let depth = 1.6;
    for (end, y) in [(front, eaves.3), (back, eaves.2)] {
        let lift = if relief { 0.18 } else { 0. };
        let gable = |w: &mut Works, y: f64, half: f64, z: [f64; 2], out: f64| {
            let face = [w.at(-half, y, z[0]), w.at(half, y, z[0]), w.at(0., y, z[1]), w.at(0., y, z[1])];
            w.face(face, glam::DVec3::Y * out, GRANITE);
        };
        if relief {
            // The field of the gable is behind its raking cornice.
            let inside = y - end.out * 0.25;
            gable(&mut w, inside, EAVES - 0.24, [EAVE, RIDGE - 0.1], end.out);
            let other = y - end.out * depth;
            slope(&mut w, [y.min(other), y.max(other)], lift);
            for side in [-1., 1.] {
                for (at, out) in [(y, end.out), (other, -end.out)] {
                    let low = if out == end.out { -0.1 } else { 0. };
                    let face = [w.at(side * EAVES, at, EAVE + low), w.at(0., at, RIDGE + low), w.at(side * EAVES, at, EAVE + lift), w.at(0., at, RIDGE + lift)];
                    w.face(face, glam::DVec3::Y * out, GRANITE);
                }
                let foot = [w.at(side * EAVES, y, EAVE), w.at(side * EAVES, other, EAVE), w.at(side * EAVES, y, EAVE + lift), w.at(side * EAVES, other, EAVE + lift)];
                w.face(foot, glam::DVec3::X * side, GRANITE);
                let under = [w.at(side * EAVES, y, EAVE - 0.1), w.at(side * EAVES, inside, EAVE - 0.1), w.at(0., y, RIDGE - 0.1), w.at(0., inside, RIDGE - 0.1)];
                w.face(under, glam::DVec3::NEG_Z, GRANITE);
            }
            w.floor(Rect(eaves.0, eaves.1, y.min(inside), y.max(inside)), EAVE, GRANITE);
        } else {
            gable(&mut w, y, EAVES, [EAVE, RIDGE], end.out);
        }
    }
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), mausoleum)
}
