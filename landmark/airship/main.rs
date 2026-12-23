//! Model Hangar One, the airship hangar at Moffett Field.
//!
//! The 2025 San Francisco Bay-Delta lidar gives the two sections, the door
//! centres and the door edges. The Historic American Engineering Record
//! gives the bays and the bands of windows (HAER CA-335, pp. 15-18):
//! https://historicproperties.arc.nasa.gov/downloads/hangar1_haer_ca335.pdf
//! Photographs give the height of each band and the size of each window:
//! https://newatlas.com/architecture/google-hangar-one/
//! https://commons.wikimedia.org/wiki/File:HangarOneMoffettFeb09_(4424601175).jpg
//! The silver cladding of 2025 covers the walls and the roof:
//! https://commons.wikimedia.org/wiki/File:2025-08-09_02_14_10_UTC_View_of_Moffett_Federal_Airfield,_the_northernmost_part_of_Sunnyvale_and_the_south_end_of_San_Francisco_Bay_in_Santa_Clara_County,_California_from_an_airplane_heading_for_San_Francisco_International_Airport.jpg
use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::mesh::{EMBED, material};
use solid::{Row, Solid};
use std::ops::Range;

/// Distance from the ridge and height above the ground, m.
const BODY: [[f64; 2]; 24] = [
    [47.8, 0.], [45.79, 4.], [44.45, 7.], [43.25, 10.], [41.9, 13.], [39.4, 19.], [36.9, 25.], [34.3, 31.],
    [31.7, 37.], [30.45, 40.], [29.1, 43.], [28.3, 44.5], [27.3, 46.], [25., 49.], [22., 52.], [20.1, 53.6],
    [18.1, 55.], [16.3, 56.1], [14.5, 57.1], [12.5, 58.], [10.5, 58.8], [8.5, 59.4], [5.4, 60.], [0., 60.5],
];
/// Distance from the pivot and height above the ground, m.
const DOOR: [[f64; 2]; 26] = [
    [54.4, 0.], [53.15, 5.], [51.3, 9.], [49.65, 13.], [46.05, 21.], [42.55, 29.], [39., 37.], [35.45, 45.],
    [34.35, 47.], [33.05, 49.], [31.55, 51.], [29.85, 53.], [27.85, 55.], [26.75, 56.], [25.6, 57.], [24.2, 58.],
    [22.8, 59.], [21.1, 60.], [19.4, 61.], [17.2, 62.], [14.1, 63.], [11.5, 63.5], [8., 63.8], [5.5, 63.4],
    [3., 62.7], [0., 62.6],
];
/// Distance of each door pivot from the middle of the hangar, m.
const PIVOT: f64 = 119.9;
/// The door leaves close the angle to this limit on each side of the axis.
const DOOR_EDGE: f64 = 58.6;
/// The doors roll outside the fixed end of the shell by this distance, m.
const DOOR_GAP: f64 = 5.5;
/// Eleven bays of 72 ft, m.
const BAY: f64 = 72. * 0.3048;
/// Panels in the two door leaves. HAER gives eight with windows in each leaf.
const PANELS: usize = 18;

/// A strip under each truss cover keeps the shade of the cover off the
/// sheets, because a vertex holds the shade. This is its half width, m.
const SHADE: f64 = 1.2;

/// The first height above the concrete base, 4 ft.
const BASE: f64 = 4. * 0.3048;
/// The truss covers stop here on the shell and on the doors, m.
const BODY_COVERS: f64 = 40.7;
const DOOR_COVERS: f64 = 42.5;
/// The door panels are narrow above this height, m.
const DOOR_CAP: f64 = 63.;

struct Band {
    from: f64,
    to: f64,
    /// Panes across and up one window.
    lights: [f64; 2],
}
const fn band(from: f64, to: f64, across: f64, up: f64) -> Band {
    Band { from, to, lights: [across, up] }
}
const BODY_BANDS: [Band; 4] = [band(1.3, 4.3, 23., 4.), band(7.4, 9., 23., 2.), band(21.9, 24.2, 21., 3.), band(41.5, 45.3, 21., 5.)];
const DOOR_BANDS: [Band; 2] = [band(6.2, 8.7, 4., 3.), band(20.5, 23., 5., 3.)];

const SIDING: u8 = 44; // Sheet cladding, silver-grey.
const COVER: u8 = 67; // Smooth pale panel over a truss.
const SASH: u8 = material::CURTAIN_WALL;

/// A section with its points, normals and finish limits at one tolerance.
struct Section {
    points: Vec<DVec2>,
    normals: Vec<DVec2>,
    covers: f64,
}

impl Section {
    fn new(source: &[[f64; 2]], covers: f64, joints: &[f64], bands: &[Band], tolerance: f64) -> Section {
        let source: Vec<_> = source.iter().map(|&p| DVec2::from_array(p)).collect();
        let mut cuts = vec![BASE, covers];
        cuts.extend(joints);
        cuts.extend(bands.iter().flat_map(|b| [b.from, b.to]));
        // Insert each finish limit once, on the first rise through its height.
        let mut fine = vec![DVec2::new(source[0].x, -EMBED)];
        let mut fixed = vec![true];
        for pair in source.windows(2) {
            fine.push(pair[0]);
            fixed.push(joints.contains(&pair[0].y));
            let mut here: Vec<_> = cuts.iter().copied().filter(|&z| z > pair[0].y && z <= pair[1].y).collect();
            here.sort_by(f64::total_cmp);
            for z in here {
                let p = pair[0].lerp(pair[1], (z - pair[0].y) / (pair[1].y - pair[0].y));
                if z < pair[1].y {
                    fine.push(p);
                    fixed.push(true);
                }
            }
        }
        fine.push(*source.last().unwrap());
        fixed.push(true);
        let normal = |i: usize| {
            let d = fine[(i + 1).min(fine.len() - 1)] - fine[i.saturating_sub(1)];
            DVec2::new(d.y, -d.x).normalize()
        };
        let mut keep: Vec<_> = (0..fine.len()).filter(|&i| fixed[i]).collect();
        let mut j = 0;
        while j + 1 < keep.len() {
            let (a, b) = (keep[j], keep[j + 1]);
            let d = (fine[b] - fine[a]).normalize();
            let worst = (a + 1..b).map(|k| (k, d.perp_dot(fine[k] - fine[a]).abs())).max_by(|x, y| x.1.total_cmp(&y.1));
            match worst.filter(|w| w.1 > tolerance.min(1.5) * 0.25) {
                Some((k, _)) => keep.insert(j + 1, k),
                None => j += 1,
            }
        }
        Section {
            points: keep.iter().map(|&i| fine[i]).collect(),
            normals: keep.iter().map(|&i| normal(i)).collect(),
            covers,
        }
    }

    fn all(&self) -> Range<usize> {
        0..self.points.len() - 1
    }

    /// The points that a strip covers between two heights.
    fn part(&self, from: f64, to: f64) -> Range<usize> {
        let at = |z: f64| self.points.iter().position(|p| p.y >= z - 1e-6);
        at(from).unwrap_or(0)..at(to).unwrap_or(self.points.len() - 1)
    }

    /// Cover one strip of the shell. `edge` gives its two sides at a point of
    /// the section and `facing` turns a normal of the section into the frame.
    fn strip(
        &self,
        out: &mut Solid,
        part: Range<usize>,
        bands: Option<&[Band]>,
        across: [f64; 2],
        edge: impl Fn(DVec2) -> [DVec3; 2],
        facing: impl Fn(DVec2) -> DVec3,
    ) {
        let finish = |k: usize| {
            let z = (self.points[k].y + self.points[k + 1].y) / 2.;
            let window = bands.and_then(|b| b.iter().position(|b| z > b.from && z < b.to));
            let rising = self.points[k + 1].y > self.points[k].y;
            let shell = if z < BASE && rising {
                material::CONCRETE
            } else {
                SIDING
            };
            (window, if window.is_some() { SASH } else { shell })
        };
        let mut start = part.start;
        while start < part.end {
            let (window, finish_here) = finish(start);
            let mut end = start + 1;
            while end < part.end && finish(end) == (window, finish_here) {
                end += 1;
            }
            let lights = window.and_then(|i| bands.map(|b| b[i].lights));
            // Measure along the curve, because the crown is almost level.
            let mut lengths = vec![0.];
            for k in start..end {
                lengths.push(lengths[k - start] + self.points[k].distance(self.points[k + 1]));
            }
            let scale = lights.map_or(1., |l| l[1] / lengths[end - start]);
            let rows: Vec<_> = (start..=end)
                .map(|k| Row {
                    ends: edge(self.points[k]),
                    normal: Some(facing(self.normals[k])),
                    along: lengths[k - start] * scale,
                })
                .collect();
            out.patch(&rows, finish_here, lights.map_or(across, |l| [0., l[0]]));
            start = end;
        }
    }
}

/// Radius of the doors about their pivot at a height, m.
fn door_radius(z: f64) -> f64 {
    let k = DOOR.windows(2).position(|w| w[1][1] >= z).unwrap_or(19).min(19);
    let [a, b] = [DOOR[k], DOOR[k + 1]];
    a[0] + (b[0] - a[0]) * ((z - a[1]) / (b[1] - a[1])).clamp(0., 1.)
}

fn hangar(out: &mut Solid) {
    let detail = out.tolerance < 4.;
    let relief = out.tolerance < 1.;
    let bands = |b: &'static [Band]| if detail { b } else { &[] };
    let body = Section::new(&BODY, BODY_COVERS, &[], bands(&BODY_BANDS), out.tolerance);
    let door = Section::new(&DOOR, DOOR_COVERS, &[DOOR_CAP], bands(&DOOR_BANDS), out.tolerance);
    let last = 5.5 * BAY;
    // Each half turn about the middle gives the opposite side and end.
    for turn in [1., -1.] {
        let place = move |p: DVec3| DVec3::new(p.x * turn, p.y * turn, p.z);
        // The east side goes from south to north when seen from outside.
        let along = |a: f64, b: f64| move |p: DVec2| [a, b].map(|y| place(DVec3::new(p.x, y, p.y)));
        let east = |n: DVec2| place(DVec3::new(n.x, 0., n.y));
        if detail {
            // The renderer fades a part that is narrower than a pixel. Thus
            // one strip goes under each truss, and one covers each window bay.
            for truss in 0..=11 {
                let y = (truss as f64 - 5.5) * BAY;
                let (a, b) = ((y - SHADE).max(-last), (y + SHADE).min(last));
                body.strip(out, body.all(), None, [a, b], along(a, b), east);
            }
            for bay in 0..11 {
                let centre = (bay as f64 - 5.) * BAY;
                let pane = 23. * 0.61 / 2.;
                let edge = BAY / 2. - SHADE;
                for (a, b, glazed) in [(-edge, -pane, false), (-pane, pane, true), (pane, edge, false)] {
                    let (a, b) = (centre + a, centre + b);
                    body.strip(out, body.all(), glazed.then_some(&BODY_BANDS[..]), [a, b], along(a, b), east);
                }
            }
        } else {
            body.strip(out, body.all(), None, [-last, last], along(-last, last), east);
        }
        // The fixed shell turns in behind the doors.
        let limit = (DOOR_EDGE - 1.).to_radians();
        let meets = move |p: DVec2| {
            let r = door_radius(p.y.max(0.)) - DOOR_GAP;
            let angle = (p.x / r).min(1.).asin();
            if angle > limit { (angle, r) } else { (limit, p.x / limit.sin()) }
        };
        for end in [1., -1.] {
            let corner = move |p: DVec2, t: f64| {
                let (angle, r) = meets(p);
                let a = angle + (limit - angle) * t;
                place(DVec3::new(r * a.sin(), end * (PIVOT + r * a.cos()).max(last), p.y))
            };
            // The door edge stands over the far part of this straight length.
            let cuts: &[f64] = if detail { &[0., 0.12, 0.5, 1.] } else { &[0., 1.] };
            for part in cuts.windows(2) {
                let straight = move |p: DVec2| {
                    let near = place(DVec3::new(p.x, end * last, p.y));
                    let [a, b] = [part[0], part[1]].map(|t| near.lerp(corner(p, 0.), t));
                    if end > 0. { [a, b] } else { [b, a] }
                };
                body.strip(out, body.all(), None, [part[0] * 14., part[1] * 14.], straight, east);
            }
            let steps = if detail { 3 } else { 1 };
            for i in 0..steps {
                let (a, b) = (i as f64 / steps as f64, (i + 1) as f64 / steps as f64);
                let middle = 1.13;
                body.strip(
                    out,
                    body.all(),
                    None,
                    [0., 4.],
                    move |p| if end > 0. { [corner(p, a), corner(p, b)] } else { [corner(p, b), corner(p, a)] },
                    move |n| place(DVec3::new(n.x * f64::sin(middle), end * n.x * f64::cos(middle), n.y)),
                );
            }
        }
        // The doors. The angle increases from the axis towards the west,
        // which is from left to right when seen from outside.
        let at = move |r: f64, angle: f64, z: f64| {
            let a = angle.to_radians();
            place(DVec3::new(-r * a.sin(), PIVOT + r * a.cos(), z))
        };
        let step = 2. * DOOR_EDGE / PANELS as f64;
        let mut cover = |part: Range<usize>, a: f64, b: f64, glazed: bool| {
            let [a, b] = [a, b].map(|p| -DOOR_EDGE + p.clamp(0., PANELS as f64) * step);
            let middle = ((a + b) / 2.).to_radians();
            door.strip(
                out,
                part,
                glazed.then_some(&DOOR_BANDS[..]),
                [a, b].map(|v| v.to_radians() * 45.),
                move |p| [a, b].map(|v| at(p.x, v, p.y)),
                move |n| place(DVec3::new(-n.x * middle.sin(), n.x * middle.cos(), n.y)),
            );
        };
        if detail {
            // The strips get narrow towards the pivot. Use fewer there. Each
            // set starts one point lower, behind the set below it.
            let walls = 0..door.part(0., DOOR_COVERS).end;
            let dome = door.part(DOOR_COVERS, DOOR_CAP);
            let side = 0.14;
            for rib in 0..=PANELS {
                cover(walls.clone(), rib as f64 - side, rib as f64 + side, false);
            }
            for panel in 0..PANELS {
                let blank = panel == PANELS / 2 - 1 || panel == PANELS / 2;
                let left = panel as f64;
                cover(walls.clone(), left + side, left + 1. - side, !blank);
                cover(dome.start - 1..dome.end, left, left + 1., false);
            }
            for third in 0..PANELS / 3 {
                cover(dome.end - 1..door.points.len() - 1, 3. * third as f64, 3. * (third + 1) as f64, false);
            }
        } else {
            for panel in 0..PANELS {
                cover(door.all(), panel as f64, panel as f64 + 1., false);
            }
        }
        // Each leaf ends in a flat web that closes on the roof of the shell.
        let crown = BODY[BODY.len() - 1][1];
        let limit = DOOR_EDGE.to_radians().sin();
        let shell = |z: f64| {
            let k = BODY.windows(2).position(|w| w[1][1] >= z).unwrap_or(BODY.len() - 2);
            let [a, b] = [BODY[k], BODY[k + 1]];
            (a[0] + (b[0] - a[0]) * ((z - a[1]) / (b[1] - a[1])).clamp(0., 1.)) / limit
        };
        for side in [-1., 1.] {
            let angle = side * DOOR_EDGE;
            for pair in door.points.windows(2) {
                let outer = |p: DVec2| at(p.x, angle, p.y);
                let inner = |p: DVec2| {
                    let z = p.y.min(crown);
                    at(shell(z.max(0.)).min(p.x - DOOR_GAP).max(0.), angle, z)
                };
                let [a, b, c, d] = [inner(pair[0]), outer(pair[0]), inner(pair[1]), outer(pair[1])];
                out.face(if side < 0. { [a, b, c, d] } else { [b, a, d, c] }, SIDING);
            }
        }
        if relief {
            // A flat cover stands over each truss.
            let covers = |section: &Section| -> Vec<(DVec2, DVec2)> {
                section.points.iter().copied().zip(section.normals.iter().copied()).filter(|(p, _)| p.y >= BASE - 0.01 && p.y <= section.covers + 0.01).collect()
            };
            let mut ribbon = |line: &[(DVec3, DVec3)], side: DVec3, width: f64| {
                let rows = |a: f64, b: f64, ha: f64, hb: f64, normal: bool| -> Vec<Row> {
                    line.iter()
                        .map(|&(p, n)| Row {
                            ends: [p + side * a + n * ha, p + side * b + n * hb],
                            normal: normal.then_some(n),
                            along: p.z,
                        })
                        .collect()
                };
                let (w, h) = (width / 2., 0.12);
                out.patch(&rows(-w, w, h, h, true), COVER, [0., width]);
                out.patch(&rows(-w, -w, 0., h, false), COVER, [0., h]);
                out.patch(&rows(w, w, h, 0., false), COVER, [0., h]);
            };
            for truss in 0..=11 {
                let y = (truss as f64 - 5.5) * BAY;
                let line: Vec<_> = covers(&body).into_iter().map(|(p, n)| (place(DVec3::new(p.x, y, p.y)), east(n))).collect();
                ribbon(&line, DVec3::Y * turn, 1.1);
            }
            for rib in 0..=PANELS {
                let angle = -DOOR_EDGE + rib as f64 * step;
                let (sin, cos) = angle.to_radians().sin_cos();
                let line: Vec<_> = covers(&door)
                    .into_iter()
                    .map(|(p, n)| (at(p.x, angle, p.y), place(DVec3::new(-n.x * sin, n.x * cos, n.y))))
                    .collect();
                ribbon(&line, place(DVec3::new(-cos, -sin, 0.)), 0.8);
            }
        }
    }
    if detail {
        // The raised walkway on the ridge.
        out.block(DVec3::new(-1.05, -114., 59.9), DVec3::new(1.05, 114., 61.85), COVER);
    }
}

fn main() -> Result<(), String> {
    solid::bake(solid::Args::parse(), hangar)
}
