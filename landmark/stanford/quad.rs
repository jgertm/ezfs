//! Model the Main Quad of Stanford University: its low arcades, the outer
//! blocks, the gates and the paved courts.
//!
//! The 2020 Santa Clara County lidar gives each roof, pier and string
//! course, in metres from the axis of the Quad and the middle of the inner
//! court, m NAVD 88. The Quad is almost symmetrical, so most parts have one
//! description and a mirror image. Photographs give the columns, the
//! windows and the courses:
//! https://commons.wikimedia.org/wiki/File:Stanford_University_Memorial_Court_-_side_view_2014-05-19.JPG
//! https://commons.wikimedia.org/wiki/File:Stanford_Quad_and_Oval.jpg
//! A NAIP aerial photograph gives the paths and the beds.
use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::mesh::{EMBED, material};
use solid::Solid;
use stanford::{Arcade, Arch, GABLE_X, GABLE_Y, HIPPED, Rect, Roof, SANDSTONE, SQUARE, STONE, Works};

const WINDOWS: u8 = material::QUAD_WINDOWS;
const PAVING: u8 = material::QUAD_PAVING;
/// Median height of the ground returns about the Quad, m NAVD 88.
const DATUM: f64 = 27.43;
const GROUND: f64 = DATUM - EMBED;
/// The floor of the arcades and the paving of the courts. The paving lies
/// 0.3 m above the lidar ground, so that the regional terrain stays below it.
const FLOOR: f64 = 27.85;
const COURT: f64 = 27.7;
/// The low roofs: eave and slope.
const EAVE: f64 = 33.35;
const SLOPE: f64 = 0.51;
/// From an eave to the wall below it.
const OVERHANG: f64 = 0.7;
/// Width of an arcade walk.
const WALK: f64 = 4.;
/// The arch of a low arcade: half its width and its springing.
const LOW: [f64; 2] = [1.65, 30.15];
/// The arch of the ground floor of an outer block.
const OUTER: [f64; 2] = [1.95, 30.2];
/// Height of the string course over the ground floor of an outer block.
const BELT: f64 = 33.8;

/// A building: its roof and what stands under it.
struct Mass {
    roof: Roof,
    /// From each eave to the wall of the ground floor: west, east, south
    /// and north. An arcade stands in front of a deep one.
    back: [f64; 4],
}

const fn low(plan: Rect, back: [f64; 4]) -> Mass {
    Mass { roof: Roof { plan, eave: EAVE, slope: SLOPE, top: 99., lifts: HIPPED, corners: SQUARE }, back }
}

const fn tall(plan: Rect, eave: f64, top: f64, corners: [f64; 4], back: [f64; 4]) -> Mass {
    Mass { roof: Roof { plan, eave, slope: 0.52, top, lifts: HIPPED, corners }, back }
}

/// A building with some of its eaves above the others.
const fn raised(lifts: [f64; 4], mass: Mass) -> Mass {
    Mass { roof: Roof { lifts, ..mass.roof }, ..mass }
}

const O: f64 = OVERHANG;
const D: f64 = OVERHANG + WALK;
/// Radius of the eave at the rounded corners of the Quad.
const ROUND: f64 = 8.2;

/// The buildings on both sides of the axis.
const PAIRS: [Mass; 14] = [
    // The rows on the north and the south side of the inner court.
    low(Rect(19., 60.4, 36.4, 60.2), [O, O, D, O]),
    low(Rect(67.8, 91., 36.4, 60.2), [O, O, D, O]),
    low(Rect(24.7, 60.4, -59.8, -36.6), [O, O, O, D]),
    low(Rect(67.8, 91., -59.8, -36.6), [O, O, O, D]),
    // The wings to the east and the west.
    low(Rect(88.1, 111.8, 7.8, 44.6), [D, O, O, O]),
    low(Rect(119.6, 142., 7.8, 44.6), [O, D, O, O]),
    low(Rect(88.1, 111.8, -44.5, -7.7), [D, O, O, O]),
    low(Rect(119.6, 142., -44.5, -7.7), [O, D, O, O]),
    // The two buildings at the south edge.
    low(Rect(67.8, 90.7, -118., -94.2), [O; 4]),
    // The tall middle blocks of the north front.
    tall(Rect(56.9, 107.4, 98.8, 126.6), 41.8, 48.2, SQUARE, [O, O, O, D]),
    // The corners of the Quad.
    tall(Rect(90., 142., 99.5, 126.5), 37.8, 44.2, [0., 0., ROUND, 0.], [O, D, O, D]),
    raised([3., 0., 0., 0.], tall(Rect(120.4, 142., 77., 126.5), 37.8, 44.3, [0., 0., ROUND, 0.], [O, D, O, D])),
    raised([0., 0., 0., 3.3], tall(Rect(102.9, 142., -117.8, -90.9), 37.6, 44.3, [0., ROUND, 0., 0.], [O, D, O, O])),
    raised([3.2, 0., 0., 0.], tall(Rect(121.2, 142., -117.8, -69.), 37.6, 44.3, [0., ROUND, 0., 0.], [O, D, O, O])),
];

/// Wings that differ between the two sides.
const SINGLES: [Mass; 6] = [
    tall(Rect(70.9, 92.9, 77., 101.), 36.3, 39.2, SQUARE, [O; 4]),
    tall(Rect(-94.6, -69.2, 75., 101.), 40., 43.2, SQUARE, [O; 4]),
    tall(Rect(25.2, 74., 102., 126.4), 37.9, 44.3, SQUARE, [O, O, O, D]),
    tall(Rect(-74., -23.8, 102., 126.4), 37.9, 44.3, SQUARE, [O, O, O, D]),
    tall(Rect(29.6, 54.4, 83.4, 118.), 39.8, 43.4, SQUARE, [O; 4]),
    tall(Rect(-54.4, -29.4, 82.8, 118.), 39.4, 43.4, SQUARE, [O; 4]),
];

/// Roofs of the arcades that link the buildings, on both sides of the axis.
const LINKS: [Rect; 11] = [
    Rect(9., 91., 36.4, 44.5),
    Rect(10.7, 91., -44.4, -36.6),
    Rect(104., 126., 36.5, 44.6),
    Rect(104., 126., 7.8, 15.9),
    Rect(104., 126., -15.8, -7.7),
    Rect(104., 126., -44.5, -36.4),
    Rect(134.2, 142., 40., 80.),
    Rect(134.2, 142., -72., -40.),
    Rect(120.5, 140., 71., 78.6),
    Rect(120.5, 140., -70.6, -63.),
    Rect(88., 105., -118., -110.),
];

fn mirrored(side: f64, plan: Rect) -> Rect {
    if side > 0. { plan } else { plan.mirrored() }
}

fn building(w: &mut Works, mass: &Mass, side: f64) {
    let swap = |v: [f64; 4]| if side > 0. { v } else { [v[1], v[0], v[2], v[3]] };
    let turn = |c: [f64; 4]| if side > 0. { c } else { [c[1], c[0], c[3], c[2]] };
    let plan = mirrored(side, mass.roof.plan);
    let corners = turn(mass.roof.corners);
    let inside = |b: [f64; 4]| Rect(plan.0 + b[0], plan.1 - b[1], plan.2 + b[2], plan.3 - b[3]);
    let ground = inside(swap(mass.back));
    let round = |by: f64| corners.map(|r| (r - by).max(0.));
    let top = if mass.roof.eave > 36. { BELT } else { mass.roof.eave + 0.1 };
    let bays = |l: f64| (WINDOWS, [(l / 3.6).round().max(1.), 1.]);
    w.walls(ground, GROUND, 28.6, round(D), |l| (STONE, [l, 28.6 - GROUND]));
    w.walls(ground, 28.6, 32.4, round(D), bays);
    w.walls(ground, 32.4, top + 0.3, round(D), |l| (STONE, [l, top - 32.1]));
    if top == BELT {
        let front = inside([OVERHANG; 4]);
        let middle = mass.roof.eave > 41.;
        let sill = if middle { 38. } else { BELT };
        if middle {
            w.walls(front, BELT + 1.6, sill, SQUARE, |l| (WINDOWS, [(l / 2.4).round(), 1.]));
            w.walls(front, BELT, BELT + 1.6, SQUARE, |l| (STONE, [l, 1.6]));
        }
        w.walls(front, sill, mass.roof.eave + 0.1, round(OVERHANG), |l| (WINDOWS, [(l / 2.5).round().max(1.), 1.]));
        if w.finest() {
            for z in [BELT, sill].iter().take(1 + usize::from(middle)) {
                w.walls(front.grown(0.12), z - 0.1, z + 0.2, round(OVERHANG - 0.12), |l| (STONE, [l, 0.3]));
            }
        }
    }
    w.roof(&Roof { plan, corners, lifts: swap(mass.roof.lifts), ..mass.roof });
}

/// An arcade on one side of the axis or the other. The east side gives its
/// ends, seen from outside from left to right, and the middles of its
/// arches along the axis that it follows.
struct Line<'a> {
    from: [f64; 2],
    to: [f64; 2],
    top: f64,
    arch: [f64; 2],
    middles: &'a [f64],
    behind: Option<f64>,
}

fn line(w: &mut Works, side: f64, line: &Line) {
    let (a, b) = (DVec2::from(line.from), DVec2::from(line.to));
    let length = a.distance(b);
    let along = (b - a) / length;
    let start = a.dot(along.abs());
    let mut arches: Vec<Arch> = line
        .middles
        .iter()
        .map(|&m| Arch { middle: (m - start) * (along.x + along.y), half: line.arch[0], spring: line.arch[1] })
        .collect();
    let (mut from, mut to) = (a, b);
    if side < 0. {
        let flip = DVec2::new(-1., 1.);
        (from, to) = (b * flip, a * flip);
        for arch in &mut arches {
            arch.middle = length - arch.middle;
        }
    }
    arches.sort_by(|a, b| a.middle.total_cmp(&b.middle));
    let behind = line.behind.map(|walk| (walk, WINDOWS, 3.6));
    w.arcade(&Arcade { from, to, foot: FLOOR, top: line.top, arches: &arches, upper: STONE, depth: 0.75, behind });
    if behind.is_none() {
        // The floor of the walk, up to the wall of the building.
        let inward = DVec2::new(-(to - from).y, (to - from).x) / length * WALK;
        let [a, b, c, d] = [from, to, from + inward, to + inward].map(|p| w.at(p.x, p.y, FLOOR));
        w.face([a, b, c, d], DVec3::Z, PAVING);
    }
}

/// Middles of the fourteen arches between the corner of the inner court and
/// the solid wall near its middle.
fn row() -> Vec<f64> {
    [16.75, 23.25].into_iter().chain((0..14).map(|k| 29.95 + 4.27 * f64::from(k))).collect()
}

fn arcades(w: &mut Works, side: f64) {
    let top = EAVE + 0.1;
    let row = row();
    let wing: Vec<f64> = (0..7).map(|k| 8.75 + 4.27 * f64::from(k)).collect();
    let south: Vec<f64> = wing.iter().map(|y| -y).collect();
    let mut low = |from: [f64; 2], to: [f64; 2], middles: &[f64], behind: Option<f64>| line(w, side, &Line { from, to, top, arch: LOW, middles, behind });
    // The inner court.
    low([9.6, 37.1], [88.8, 37.1], &row, None);
    low([88.8, -37.3], [10.8, -37.3], &row, None);
    low([88.8, 37.1], [88.8, 5.9], &wing, None);
    low([88.8, -5.9], [88.8, -37.3], &south, None);
    // The backs of the links between the buildings.
    low([67.9, 43.8], [60.3, 43.8], &[62.1, 66.1], None);
    low([19.1, 43.8], [9.6, 43.8], &[12.1, 16.6], None);
    low([60.3, -43.7], [67.9, -43.7], &[62.1, 66.1], None);
    low([10.8, -43.7], [24.8, -43.7], &[13., 17.8, 22.4], None);
    // Memorial Court, then the link to the gate.
    let court = [46.6, 50.7, 54.8, 63.7, 67.9, 72.1, 76.2, 80.5, 84.8, 89.1, 93.4, 97.5, 106., 109.9, 113.7];
    low([20.2, 118.7], [20.2, 43.9], &court, Some(6.2));
    low([25.9, 125.6], [13.6, 125.6], &[17.9, 22.3], Some(6.4));
    // The low parts of the outer fronts. A gable stands over each gate.
    low([141.3, 8.4], [141.3, 53.1], &[11.3, 16.7, 21.4, 25.7, 30., 34.6, 40.6, 45.6, 50.], None);
    low([141.3, 62.9], [141.3, 77.], &[67.4, 74.4], None);
    low([141.3, -49.1], [141.3, -8.4], &[-11.3, -16.3, -21., -25.7, -30.5, -35.5, -40.6, -46.], None);
    low([141.3, -69.], [141.3, -58.9], &[-61.4, -66.4], None);
    for middle in [58., -54.] {
        line(w, side, &Line { from: [141.3, middle - 4.9], to: [141.3, middle + 4.9], top, arch: [2.9, 30.3], middles: &[middle], behind: None });
        w.roof(&Roof { plan: mirrored(side, Rect(134.2, 142., middle - 5., middle + 5.)), eave: EAVE, slope: SLOPE, top: 99., lifts: GABLE_X, corners: SQUARE });
    }
    // The outer blocks.
    let mut outer = |from: [f64; 2], to: [f64; 2], arch: [f64; 2], top: f64, middles: &[f64]| line(w, side, &Line { from, to, top, arch, middles, behind: None });
    outer([57.4, 125.8], [25.9, 125.8], OUTER, BELT, &[32.1, 37., 42., 47.1, 52.1]);
    outer([106.7, 125.9], [57.4, 125.9], [3.6, 30.4], BELT + 0.8, &[64.6, 73.4, 82.1, 90.8, 99.4]);
    outer([133.8, 125.8], [106.7, 125.8], OUTER, BELT, &[111.5, 116.5, 121.6, 126.6, 131.4]);
    outer([141.3, 77.7], [141.3, 118.3], OUTER, BELT, &[81.6, 86.5, 91.5, 96.4, 101.2, 106., 111.]);
    outer([141.3, -109.6], [141.3, -69.7], OUTER, BELT, &[-107., -102.3, -97.5, -92.6, -87.6, -82.9, -78., -72.8]);
    // The wall goes round the corners.
    let steps = if w.relief() { 4 } else { 2 };
    for (y, span) in [(118.3, [0., 90.]), (-109.6, [270., 360.])] {
        let span = if side > 0. { span } else { [180. - span[1], 180. - span[0]] };
        w.turned(DVec2::new(side * 133.8, y), &[[7.5, GROUND], [7.5, BELT]], span, steps, STONE, None);
    }
    w.plain(mirrored(side, Rect(102.9 + O, 133.8, -117.1, -112.)), GROUND, BELT, STONE);
}

/// The gable with one wide arch in the middle of the arcade toward
/// Memorial Court.
fn middle_gable(w: &mut Works) {
    let (half, apex, slope) = (9.6, 38.3, 0.5);
    let plan = Rect(-half, half, 36.4, 44.5);
    w.roof(&Roof { plan, eave: apex - half * slope, slope, top: 99., lifts: GABLE_Y, corners: SQUARE });
    for (y, turn) in [(37.1, 1.), (43.8, -1.)] {
        let place = |s: f64| DVec2::new(s * turn, y);
        for (a, b, top, arch) in [
            (-half, -5., 33.4, Arch { middle: 2.35, half: 2.1, spring: 30.1 }),
            (-5., 5., 34.95, Arch { middle: 5., half: 3.2, spring: 31.6 }),
            (5., half, 33.4, Arch { middle: 2.25, half: 2.1, spring: 30.1 }),
        ] {
            w.arcade(&Arcade { from: place(a), to: place(b), foot: FLOOR, top, arches: &[arch], upper: STONE, depth: 0.75, behind: None });
        }
    }
    w.floor(Rect(-half, half, 36.6, 44.3), FLOOR, PAVING);
}

fn gates(w: &mut Works) {
    for side in [-1., 1.] {
        // The towers of the gate toward the Oval.
        let plan = mirrored(side, Rect(5.7, 14.3, 117., 127.5));
        w.plain(plan.grown(-0.6), GROUND, 35.5, STONE);
        w.roof(&Roof { plan, eave: 35.4, slope: 0.5, top: 99., lifts: HIPPED, corners: SQUARE });
        // The gate tower in the middle of each end of the inner court.
        let plan = mirrored(side, Rect(88.2, 96.9, -6.8, 6.8));
        let walls = plan.grown(-0.6);
        for (from, to) in [([walls.0, walls.3], [walls.0, walls.2]), ([walls.1, walls.2], [walls.1, walls.3])] {
            let arch = Arch { middle: (walls.3 - walls.2) / 2., half: 3.5, spring: 34. };
            w.arcade(&Arcade { from: from.into(), to: to.into(), foot: FLOOR, top: 42.2, arches: &[arch], upper: STONE, depth: 1.2, behind: None });
        }
        for (a, b) in [([walls.0, walls.2], [walls.1, walls.2]), ([walls.1, walls.3], [walls.0, walls.3])] {
            w.wall(a.into(), b.into(), GROUND, 42.2, STONE);
        }
        w.floor(plan, FLOOR, PAVING);
        w.roof(&Roof { plan, eave: 42.1, slope: 0.68, top: 99., lifts: HIPPED, corners: SQUARE });
        // The stair turrets in the corners of the outer blocks.
        for y in [80.8, -72.] {
            let facets = w.facets(3., 360.);
            let at = DVec2::new(side * 120.6, y);
            w.turned(at, &[[3.1, GROUND], [3.1, 40.]], [0., 360.], facets, STONE, None);
            w.turned(at, &[[3.7, 39.9], [0., 42.2]], [0., 360.], facets, stanford::TILE, None);
        }
    }
}

/// The paved inner court with its eight round beds.
fn inner_court(w: &mut Works) {
    w.floor(Rect(-89., 89., -37.4, 37.2), COURT, PAVING);
    for x in [-66.6, -22.1, 23.1, 67.8] {
        for y in [-13.1, 17.1] {
            let facets = w.facets(8.5, 360.);
            let round = [0., 360.];
            let at = DVec2::new(x, y);
            w.turned(at, &[[8.6, COURT - 0.1], [8.6, COURT + 0.45]], round, facets, STONE, None);
            w.turned(at, &[[8.6, COURT + 0.45], [8.15, COURT + 0.46]], round, facets, STONE, None);
            w.turned(at, &[[8.15, COURT + 0.35], [0., COURT + 0.5]], round, facets, material::QUAD_BED, None);
        }
    }
}

/// Memorial Court: four lawns with straight and crossed paths.
fn memorial_court(w: &mut Works) {
    let court = Rect(-20.2, 20.2, 43.8, 118.);
    w.floor(court, COURT, PAVING);
    let lawn = COURT + 0.08;
    // Each quarter has two lawns beside a diagonal path.
    for y in [44.8, 81.6] {
        for side in [-1., 1.] {
            let (near, far, low, high) = (1.8, 18.6, y, y + 34.);
            let middle = (low + high) / 2.;
            let gap = 1.1;
            // Triangles against the long path, and the two at the arcade.
            let at = |x: f64, y: f64| w.at(side * x, y, lawn);
            let faces = [
                [at(far, low + 2. * gap), at(far, high - 2. * gap), at(near + 2. * gap, middle), at(near + 2. * gap, middle)],
                [at(near, middle + gap), at(near, high), at(far - gap, high), at(far - gap, high)],
                [at(near, middle - gap), at(near, low), at(far - gap, low), at(far - gap, low)],
            ];
            for face in faces {
                w.face(face, DVec3::Z, material::LAWN);
            }
        }
    }
}

fn quad(out: &mut Solid) {
    let mut w = Works { out, datum: DATUM, finish: SANDSTONE };
    for side in [1., -1.] {
        for mass in &PAIRS {
            building(&mut w, mass, side);
        }
        for plan in LINKS {
            let long = plan.1 - plan.0 > plan.3 - plan.2;
            let lifts = if long { GABLE_X } else { GABLE_Y };
            w.roof(&Roof { plan: mirrored(side, plan), eave: EAVE, slope: 0.47, top: 99., lifts, corners: SQUARE });
        }
        // The arcade of Memorial Court turns to the gate.
        for (plan, lifts) in [(Rect(19.5, 27.6, 40., 122.), GABLE_Y), (Rect(13., 27.6, 118.1, 126.2), GABLE_X)] {
            w.roof(&Roof { plan: mirrored(side, plan), eave: EAVE, slope: 0.47, top: 99., lifts, corners: SQUARE });
        }
        arcades(&mut w, side);
    }
    for mass in &SINGLES {
        building(&mut w, mass, 1.);
    }
    middle_gable(&mut w);
    gates(&mut w);
    inner_court(&mut w);
    memorial_court(&mut w);
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), quad)
}
