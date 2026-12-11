//! Fit hospital building envelopes to the mapped polygons and roof returns.
mod datum;
#[allow(dead_code)]
mod dof;
mod lidar;
mod nadcon;

use building::shape;
use clap::Parser;
use geodesy::{Geodetic, to_ecef};
use glam::{DVec2, DVec3};
use landmark::plan::Plan;
use landmark_ground::Ground;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    sites: PathBuf,
    #[arg(long)]
    slot: usize,
    #[arg(long)]
    count: usize,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    nadcon: PathBuf,
    #[arg(long, num_args=1.., required=true)]
    terrain: Vec<PathBuf>,
    #[arg(long, num_args=1.., required=true)]
    lidar: Vec<PathBuf>,
    /// The state's file of the FAA Digital Obstacle File.
    #[arg(long)]
    dof: PathBuf,
    /// Out: the heliport lights of the campus, a `lights::Set`.
    #[arg(long)]
    lights: PathBuf,
    /// Out: the surveyed tops of lit FAA obstacles on campus buildings, for `surveyor obstacles --positions`.
    #[arg(long)]
    positions: PathBuf,
}

#[derive(Deserialize)]
struct Campus {
    name: String,
    bounds: [f64; 4],
    buildings: Vec<Outline>,
    #[serde(default)]
    heliports: Vec<Heliport>,
}
#[derive(Deserialize)]
struct Outline {
    source: i64,
    part: bool,
    kind: u8,
    parking: bool,
    mapped_height: Option<f32>,
    mapped_levels: Option<f32>,
    microsoft_height: Option<f32>,
    wall_family: Option<usize>,
    wall_colour: Option<[u8; 3]>,
    roof_family: Option<usize>,
    roof_colour: Option<[u8; 3]>,
    rings: Vec<Vec<[f64; 2]>>,
}

const FOOT: f64 = 0.3048;

#[derive(Deserialize)]
struct Heliport {
    faa: String,
    plate: String,
    revised: String,
    pads: Vec<Pad>,
}
#[derive(Deserialize)]
struct Pad {
    name: String,
    record: [f64; 2],
    outline: Option<Vec<[f64; 2]>>,
    point: Option<[f64; 2]>,
    tlof: Tlof,
    d: f64,
    msl_ft: f64,
    agl_ft: f64,
    rooftop: bool,
    perimeter_lights: bool,
    course: Option<f64>,
    surface: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Tlof {
    Rectangle([f64; 2]),
    Circle(f64),
}

/// A pad's frame in the plan: its centre, the approach axis and the axis to its right.
struct Frame {
    centre: DVec2,
    along: DVec2,
    across: DVec2,
}
impl Frame {
    fn at(&self, along: f64, across: f64) -> DVec2 {
        self.centre + self.along * along + self.across * across
    }
}

/// A counter-clockwise ring.
fn ccw(mut ring: Vec<DVec2>) -> Vec<DVec2> {
    let xy: Vec<_> = ring.iter().map(|p| p.to_array()).collect();
    if shape::signed_area2(&xy) < 0. {
        ring.reverse();
    }
    ring
}

fn circle(centre: DVec2, radius: f64) -> Vec<DVec2> {
    (0..48)
        .map(|k| centre + DVec2::from_angle(k as f64 * std::f64::consts::TAU / 48.) * radius)
        .collect()
}

/// The TLOF outline, and the same outline `inset` metres inside it.
fn tlof_ring(frame: &Frame, tlof: &Tlof, inset: f64) -> Vec<DVec2> {
    match *tlof {
        Tlof::Rectangle([l, w]) => {
            let (a, b) = (l / 2. - inset, w / 2. - inset);
            ccw(vec![frame.at(-a, -b), frame.at(a, -b), frame.at(a, b), frame.at(-a, b)])
        }
        Tlof::Circle(d) => circle(frame.centre, d / 2. - inset),
    }
}

/// A flat layer: vertical sides from `low` to `high`, a cap at `high`.
/// `rings` is an outer ring, then holes.
fn layer(rings: &[Vec<DVec2>], low: f64, high: f64, finish: u8, wall: u8, reach: f64) -> Value {
    let at = |z: f64| {
        rings
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut r: Vec<_> = r.iter().map(|p| [p.x, p.y, z]).collect();
                if i > 0 {
                    r.reverse();
                }
                r
            })
            .collect::<Vec<_>>()
    };
    json!({"lower":at(low),"upper":at(high),"upright":true,"wall":wall,"facade":false,"cap":finish,
        "max_tolerance":reach,"outline_tolerance_limit":0.,"preserve_small_faces":false})
}

/// The marking of a hospital TLOF, FAA AC 150/5390-2D: the 12 in white
/// perimeter line (figure 4-5, note 2), the 30 ft white cross with 10 ft
/// arms (figure 4-3), the yellow touchdown/positioning circle with an
/// inner diameter of D/2 and an 18 in line (paragraph 4.4.2), and the
/// red H of figure 4-2, detail A: 10 ft high, 6 ft 8 in wide, 1 ft
/// uprights and a 2 ft bar, its uprights along the approach (4.3).
/// Each layer stands a little above the last, so that no two surfaces
/// share a plane. Only the near levels draw them.
fn marking(frame: &Frame, tlof: &Tlof, d: f64, deck: f64) -> Vec<Value> {
    use landmark::mesh::material::{MARKING_RED, MARKING_WHITE, MARKING_YELLOW};
    const NEAR: f64 = 2.;
    let mut out = vec![];
    let line = 12. * FOOT / 12.;
    out.push(layer(&[tlof_ring(frame, tlof, 0.), tlof_ring(frame, tlof, line)], deck, deck + 0.02, MARKING_WHITE, MARKING_WHITE, NEAR));
    let (arm, half) = (5. * FOOT, 15. * FOOT);
    let cross = [
        (-half, -arm), (-arm, -arm), (-arm, -half), (arm, -half), (arm, -arm), (half, -arm),
        (half, arm), (arm, arm), (arm, half), (-arm, half), (-arm, arm), (-half, arm),
    ];
    let cross = ccw(cross.iter().map(|&(u, v)| frame.at(u, v)).collect());
    out.push(layer(&[cross], deck, deck + 0.02, MARKING_WHITE, MARKING_WHITE, NEAR));
    let inner = d / 4.;
    let ring = [circle(frame.centre, inner + 18. * FOOT / 12.), circle(frame.centre, inner)];
    out.push(layer(&ring, deck, deck + 0.03, MARKING_YELLOW, MARKING_YELLOW, NEAR));
    let (h, w, c, f) = (5. * FOOT, (6. * FOOT + 8. * FOOT / 12.) / 2., FOOT, FOOT);
    let letter = [
        (-h, -w), (-h, -w + c), (-f, -w + c), (-f, w - c), (-h, w - c), (-h, w),
        (h, w), (h, w - c), (f, w - c), (f, -w + c), (h, -w + c), (h, -w),
    ];
    let letter = ccw(letter.iter().map(|&(u, v)| frame.at(u, v)).collect());
    out.push(layer(&[letter], deck, deck + 0.04, MARKING_RED, MARKING_RED, NEAR));
    out
}

/// The perimeter lights of a TLOF, AC 150/5390-2D paragraph 4.13.1: a
/// light at each corner of a square or rectangle and an odd number of at
/// least three on each side, no more than 25 ft apart; on a circle an
/// even number of at least eight, evenly spaced. In-pavement lights stand
/// on the perimeter.
fn perimeter(frame: &Frame, tlof: &Tlof) -> Vec<DVec2> {
    const SPACING: f64 = 25. * FOOT;
    match *tlof {
        Tlof::Rectangle([l, w]) => {
            let corners = [frame.at(-l / 2., -w / 2.), frame.at(l / 2., -w / 2.), frame.at(l / 2., w / 2.), frame.at(-l / 2., w / 2.)];
            let mut points = vec![];
            for k in 0..4 {
                let (a, b) = (corners[k], corners[(k + 1) % 4]);
                let mut n = 3;
                while a.distance(b) / (n - 1) as f64 > SPACING {
                    n += 2;
                }
                points.extend((0..n - 1).map(|i| a.lerp(b, i as f64 / (n - 1) as f64)));
            }
            points
        }
        Tlof::Circle(d) => {
            let mut n = 8;
            while std::f64::consts::PI * d / n as f64 > SPACING {
                n += 2;
            }
            (0..n).map(|k| frame.centre + DVec2::from_angle(k as f64 * std::f64::consts::TAU / n as f64) * d / 2.).collect()
        }
    }
}

const CELL: f64 = 4.;
fn cell(x: f64) -> i32 {
    (x / CELL).floor() as i32
}
fn median(samples: &mut [f64]) -> f64 {
    let k = samples.len() / 2;
    *samples.select_nth_unstable_by(k, f64::total_cmp).1
}

struct Envelope {
    part: bool,
    source: i64,
    rings: Vec<Vec<[f64; 2]>>,
    base: f64,
    mean_ground: f64,
    high_ground: f64,
    height: f64,
    area: f64,
    sources: BTreeSet<usize>,
    steps: Vec<Step>,
    wall: u8,
    cap: u8,
    parking: bool,
    pitch: Option<Pitch>,
    basis: &'static str,
}

struct Step {
    rings: Vec<Vec<[f64; 2]>>,
    z: f64,
}

/// A single plane or two planes that meet along a straight ridge.
#[derive(Clone, Copy)]
struct Pitch {
    axis: DVec2,
    station: f64,
    slope: f64,
    intercept: f64,
    gable: bool,
}
impl Pitch {
    fn z(self, p: DVec2) -> f64 {
        let x = p.dot(self.axis) - self.station;
        self.intercept + self.slope * if self.gable { x.abs() } else { x }
    }
}

// Test the measured elevation profile normal to each principal footprint
// edge. Each occupied part of the run must agree, including the middle,
// where a step between two flat decks departs most from a sloping plane.
fn pitched(ring: &[[f64; 2]], samples: &[(DVec2, f64)]) -> Option<Pitch> {
    if samples.len() < 16 {
        return None;
    }
    let (a, b) = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .max_by(|(a, b), (c, d)| {
            DVec2::from(**a)
                .distance_squared(DVec2::from(**b))
                .total_cmp(&DVec2::from(**c).distance_squared(DVec2::from(**d)))
        })?;
    let along = (DVec2::from(*b) - DVec2::from(*a)).try_normalize()?;
    let mut best = None;
    let mut best_error = f64::INFINITY;
    for axis in [along, along.perp()] {
        let (lo, hi) = samples
            .iter()
            .map(|(p, _)| p.dot(axis))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            });
        if hi - lo < 10. {
            continue;
        }
        for (gable, fraction) in [(false, 0.5), (true, 0.4), (true, 0.5), (true, 0.6)] {
            let station = lo + fraction * (hi - lo);
            let mut bins = [0usize; 5];
            let x = |p: DVec2| {
                let t = p.dot(axis) - station;
                if gable { t.abs() } else { t }
            };
            let n = samples.len() as f64;
            let mx = samples.iter().map(|(p, _)| x(*p)).sum::<f64>() / n;
            let mz = samples.iter().map(|(_, z)| z).sum::<f64>() / n;
            let var = samples
                .iter()
                .map(|(p, _)| (x(*p) - mx).powi(2))
                .sum::<f64>();
            if var < n {
                continue;
            }
            let slope = samples
                .iter()
                .map(|(p, z)| (x(*p) - mx) * (z - mz))
                .sum::<f64>()
                / var;
            if !(0.10..=1.).contains(&slope.abs()) || (gable && slope >= 0.) {
                continue;
            }
            let fit = Pitch {
                axis,
                station,
                slope,
                intercept: mz - slope * mx,
                gable,
            };
            let mut err = 0.;
            let mut support = 0usize;
            for &(p, z) in samples {
                let dz = (fit.z(p) - z).abs();
                if dz < 0.65 {
                    support += 1;
                    bins[(((p.dot(axis) - lo) / (hi - lo) * 5.) as usize).min(4)] += 1;
                }
                err += dz.min(2.).powi(2);
            }
            if support * 10 >= samples.len() * 9
                && bins.iter().all(|&n| n >= 2)
                && err / n < 0.38f64.powi(2)
                && err < best_error
            {
                best_error = err;
                best = Some(fit);
            }
        }
    }
    best
}
// Trace supported roof levels in wall coordinates. Each missing interior
// sample inherits the closest supported level along the footprint.
fn terraces(
    rings: &[Vec<[f64; 2]>],
    parts: &[Vec<Vec<[f64; 2]>>],
    samples: &[(DVec2, f64)],
    storey: f64,
) -> (f64, Vec<Step>) {
    use std::collections::VecDeque;
    let walls: Vec<_> = rings
        .iter()
        .chain(parts.iter().flatten())
        .flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)))
        .map(|(a, b)| (DVec2::from(*a), DVec2::from(*b)))
        .collect();
    let axis = walls
        .iter()
        .map(|(a, b)| *b - *a)
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .unwrap()
        .normalize();
    let cross = axis.perp();
    let to_grid = |p: DVec2| DVec2::new(p.dot(axis), p.dot(cross)) / CELL;
    let from_grid = |p: DVec2| (axis * p.x + cross * p.y) * CELL;
    let mut bins = BTreeMap::<(i32, i32), Vec<f64>>::new();
    for &(p, z) in samples {
        let q = to_grid(p);
        bins.entry((q.x.floor() as i32, q.y.floor() as i32))
            .or_default()
            .push(z);
    }
    let cells: BTreeMap<_, _> = bins
        .into_iter()
        .map(|(k, mut zs)| (k, median(&mut zs)))
        .collect();
    let mut elevations: Vec<_> = cells.values().copied().collect();
    let fallback = median(&mut elevations);
    let mut levels = BTreeMap::new();
    for (&(x, y), &z) in &cells {
        let core = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)];
        if core
            .iter()
            .all(|k| cells.get(k).is_some_and(|h| (h - z).abs() < 1.5))
        {
            for k in core {
                levels.insert(k, cells[&k]);
            }
        }
    }
    if levels.is_empty() {
        return (fallback, vec![]);
    }
    let support = levels.clone();
    let mut zs: Vec<_> = levels.values().copied().collect();
    zs.sort_by(f64::total_cmp);
    let low = zs[zs.len() / 5];
    zs.retain(|z| (z - low).abs() < 1.5);
    let base = median(&mut zs);
    let neighbours = |(x, y): (i32, i32)| [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
    let mut queue: VecDeque<_> = levels.keys().copied().collect();
    while let Some(k) = queue.pop_front() {
        let z = levels[&k];
        for n in neighbours(k) {
            if levels.contains_key(&n) {
                continue;
            }
            let p = from_grid(DVec2::new(n.0 as f64 + 0.5, n.1 as f64 + 0.5));
            if shape::contains(rings, p.to_array())
                && !parts.iter().any(|part| shape::contains(part, p.to_array()))
            {
                levels.insert(n, z);
                queue.push_back(n);
            }
        }
    }
    levels.retain(|_, z| *z >= base + storey);
    let mut steps = vec![];
    while let Some((&k, &z)) = levels.first_key_value() {
        let mut group = vec![k];
        levels.remove(&k);
        let mut i = 0;
        while i < group.len() {
            for n in neighbours(group[i]) {
                if levels.get(&n).is_some_and(|h| (h - z).abs() < 1.5) {
                    levels.remove(&n);
                    group.push(n);
                }
            }
            i += 1;
        }
        let mut observed: Vec<_> = group
            .iter()
            .filter_map(|k| support.get(k).copied())
            .collect();
        if observed.len() < 4 {
            continue;
        }
        let (x0, x1, y0, y1) = group
            .iter()
            .fold((k.0, k.0, k.1, k.1), |(a, b, c, d), &(x, y)| {
                (a.min(x), b.max(x), c.min(y), d.max(y))
            });
        let w = (x1 - x0 + 1) as usize;
        let h = (y1 - y0 + 1) as usize;
        if w < 2 || h < 2 {
            continue;
        }
        let mut filled = vec![false; w * h];
        for (x, y) in group {
            filled[(y - y0) as usize * w + (x - x0) as usize] = true;
        }
        let mut fitted = vec![false; w * h];
        fit_rectangles(&filled, &mut fitted, w, [0, w, 0, h], 0);
        let mut contours: Vec<_> = shape::trace(&fitted, w, h)
            .into_iter()
            .filter_map(|r| {
                let xy: Vec<_> = r
                    .into_iter()
                    .map(|(x, y)| {
                        from_grid(DVec2::new(x as f64 + x0 as f64, y as f64 + y0 as f64)).to_array()
                    })
                    .collect();
                let simple = shape::simplify(&xy, 0.00001)?;
                let snapped = snap_contour(&simple, &walls, axis);
                (shape::signed_area2(&snapped).abs() > 2. * CELL * CELL).then_some(snapped)
            })
            .collect();
        contours.sort_by(|a, b| {
            shape::signed_area2(b)
                .abs()
                .total_cmp(&shape::signed_area2(a).abs())
        });
        let z = median(&mut observed);
        for rings in mapped_regions(&contours, rings, parts) {
            if shape::area(&rings) >= 3. * CELL * CELL
                && !narrow(&rings[0])
                && shape::triangulate(&rings).is_ok()
            {
                steps.push(Step { rings, z });
            }
        }
    }
    (base, steps)
}

// Use broad rectangles in wall coordinates. Split only where the two
// pieces explain more occupied cells than a single rectangle does.
fn fit_rectangles(mask: &[bool], out: &mut [bool], stride: usize, rect: [usize; 4], depth: usize) {
    let [left, right, bottom, top] = rect;
    let mut columns = vec![0usize; right - left];
    let mut rows = vec![0usize; top - bottom];
    for y in bottom..top {
        for x in left..right {
            if mask[y * stride + x] {
                columns[x - left] += 1;
                rows[y - bottom] += 1;
            }
        }
    }
    let count = rows.iter().sum::<usize>();
    let area = columns.len() * rows.len();
    let impurity = |n: usize, a: usize| n as f64 * (a - n) as f64 / a as f64;
    let mut best = impurity(count, area) - 1.;
    let mut split = None;
    if depth < 4 {
        for (horizontal, bins, span) in
            [(false, &columns, rows.len()), (true, &rows, columns.len())]
        {
            let mut occupied = 0;
            for (i, n) in bins.iter().enumerate() {
                occupied += n;
                let k = i + 1;
                if k < 2 || bins.len() - k < 2 {
                    continue;
                }
                let score =
                    impurity(occupied, k * span) + impurity(count - occupied, area - k * span);
                if score < best {
                    best = score;
                    split = Some((horizontal, k));
                }
            }
        }
    }
    if let Some((horizontal, k)) = split {
        let (mut a, mut b) = (rect, rect);
        if horizontal {
            a[3] = bottom + k;
            b[2] = bottom + k;
        } else {
            a[1] = left + k;
            b[0] = left + k;
        }
        for child in [a, b] {
            fit_rectangles(mask, out, stride, child, depth + 1);
        }
    } else if count * 2 >= area {
        for y in bottom..top {
            out[y * stride + left..y * stride + right].fill(true);
        }
    }
}

// Fit each straight side to a mapped wall when the survey is within a
// cell of it. Otherwise keep its offset and use the nearest wall bearing.
fn snap_contour(ring: &[[f64; 2]], walls: &[(DVec2, DVec2)], axis: DVec2) -> Vec<[f64; 2]> {
    let lines: Vec<_> = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| {
            let (a, b) = (DVec2::from(*a), DVec2::from(*b));
            let mid = (a + b) / 2.;
            let dir = (b - a).normalize();
            let bearing = if dir.dot(axis).abs() > dir.dot(axis.perp()).abs() {
                axis
            } else {
                axis.perp()
            };
            let mut nearest = f64::INFINITY;
            let mut anchor = mid;
            for &(p, q) in walls {
                let edge = q - p;
                let len = edge.length();
                if len < CELL {
                    continue;
                }
                let unit = edge / len;
                if unit.dot(dir).abs() < 0.94 {
                    continue;
                }
                let t = (mid - p).dot(unit);
                let dist = mid.distance(p + unit * t.clamp(0., len));
                if dist < nearest && dist < CELL * 0.65 {
                    nearest = dist;
                    anchor = p + unit * t;
                }
            }

            (anchor, bearing)
        })
        .collect();
    lines
        .iter()
        .enumerate()
        .map(|(i, &(a, u))| {
            let (b, v) = lines[(i + lines.len() - 1) % lines.len()];
            let old = DVec2::from(ring[i]);
            let det = u.perp_dot(v);
            if det.abs() > 0.1 {
                let p = a + u * ((b - a).perp_dot(v) / det);
                if p.distance(old) < 2. * CELL {
                    return p.to_array();
                }
            }
            ring[i]
        })
        .collect()
}

// Intersect the fitted region with the mapped outline and subtract its
// courtyards and parts. Split boundary segments wherever they cross.
// A piece belongs to the result when exactly one side is inside.
fn mapped_regions(
    region: &[Vec<[f64; 2]>],
    outline: &[Vec<[f64; 2]>],
    parts: &[Vec<Vec<[f64; 2]>>],
) -> Vec<Vec<Vec<[f64; 2]>>> {
    let inside = |p: DVec2| {
        let xy = p.to_array();
        shape::contains(region, xy)
            && shape::contains(outline, xy)
            && !parts.iter().any(|r| shape::contains(r, xy))
    };
    let edges: Vec<_> = region
        .iter()
        .chain(outline)
        .chain(parts.iter().flatten())
        .flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)))
        .map(|(a, b)| (DVec2::from(*a), DVec2::from(*b)))
        .filter(|(a, b)| a.distance_squared(*b) > 1e-10)
        .collect();
    // A micrometre key joins the same intersection computed on its two edges.
    let key = |p: DVec2| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64);
    let point = |(x, y): (i64, i64)| DVec2::new(x as f64, y as f64) * 1e-6;
    let mut boundary = BTreeMap::<_, BTreeSet<_>>::new();
    for &(a, b) in &edges {
        let ab = b - a;
        let mut cuts = vec![0., 1.];
        for &(c, d) in &edges {
            let cd = d - c;
            let den = ab.perp_dot(cd);
            if den.abs() < 1e-9 {
                if ab.perp_dot(c - a).abs() < 1e-8 {
                    for p in [c, d] {
                        cuts.push(((p - a).dot(ab) / ab.length_squared()).clamp(0., 1.));
                    }
                }
            } else {
                let t = (c - a).perp_dot(cd) / den;
                let u = (c - a).perp_dot(ab) / den;
                if (0. ..1.).contains(&t) && (-1e-9..=1. + 1e-9).contains(&u) {
                    cuts.push(t);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        let normal = ab.perp().normalize() * 1e-5;
        for ts in cuts.windows(2) {
            let p = a + ab * ts[0];
            let q = a + ab * ts[1];
            let (start, end) = (key(p), key(q));
            if start == end {
                continue;
            }
            let mid = (p + q) / 2.;
            let edge = match (inside(mid + normal), inside(mid - normal)) {
                (true, false) => (start, end),
                (false, true) => (end, start),
                _ => continue,
            };
            boundary.entry(edge.0).or_default().insert(edge.1);
        }
    }
    let mut outer = vec![];
    let mut holes = vec![];
    while let Some((&start, _)) = boundary.first_key_value() {
        let mut ring = vec![];
        let mut at = start;
        loop {
            let Some(next) = boundary.get_mut(&at) else {
                break;
            };
            let to = next.pop_first().unwrap();
            if next.is_empty() {
                boundary.remove(&at);
            }
            ring.push(point(at).to_array());
            at = to;
            if at == start {
                break;
            }
        }
        if at != start {
            continue;
        }
        let Some(ring) = shape::simplify(&ring, 0.00001) else {
            continue;
        };
        if shape::signed_area2(&ring) > 0. {
            outer.push(vec![ring]);
        } else {
            holes.push(ring);
        }
    }
    for hole in holes {
        if let Some(r) = outer
            .iter_mut()
            .filter(|r| shape::contains(r, hole[0]))
            .min_by(|a, b| shape::area(a).total_cmp(&shape::area(b)))
        {
            r.push(hole);
        }
    }
    outer
}

fn measure(
    outline: &Outline,
    plan: Plan,
    ground: &Ground,
    grid: &BTreeMap<(i32, i32), (f64, usize)>,
    parts: &[&Outline],
) -> Result<Option<Envelope>, String> {
    let mut base = f64::INFINITY;
    let mut highest = f64::NEG_INFINITY;
    let mut perimeter = 0.;
    let mut ground_integral = 0.;
    let mut rings = vec![];
    for ring in &outline.rings {
        let mut ground_points = Vec::new();
        let mut xy = vec![];
        for &[lat, lon] in ring {
            let h = ground.height(lat, lon).ok_or("footprint outside terrain")?;
            let p = plan.of(to_ecef(Geodetic::from_degrees(lat, lon, h)));
            base = base.min(p.z);
            highest = highest.max(p.z);
            ground_points.push(p);
            xy.push(p.truncate().to_array());
        }
        for (a, b) in ground_points
            .iter()
            .zip(ground_points.iter().cycle().skip(1))
        {
            let length = (a.truncate() - b.truncate()).length();
            perimeter += length;
            ground_integral += length * (a.z + b.z) / 2.;
        }
        rings.push(xy);
    }
    let extent = rings[0].iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        },
    );
    let kind = building::Kind::from_code(outline.kind)?;
    let part_rings: Vec<Vec<Vec<[f64; 2]>>> = parts
        .iter()
        .map(|p| {
            p.rings
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|v| {
                            plan.of(to_ecef(Geodetic::from_degrees(v[0], v[1], 0.)))
                                .truncate()
                                .to_array()
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let outside_parts = |point| !part_rings.iter().any(|p| shape::contains(p, point));
    if !parts.is_empty() {
        let uncovered = (cell(extent[0])..=cell(extent[2])).any(|x| {
            (cell(extent[1])..=cell(extent[3])).any(|y| {
                let xy = [(x as f64 + 0.5) * CELL, (y as f64 + 0.5) * CELL];
                shape::contains(&rings, xy) && outside_parts(xy)
            })
        });
        if !uncovered {
            return Ok(None);
        }
    }
    let mut samples = vec![];
    let mut sources = BTreeSet::new();
    for x in cell(extent[0])..=cell(extent[2]) {
        for (&(_, y), &(z, file)) in grid.range((x, cell(extent[1]))..=(x, cell(extent[3]))) {
            let centre = [(x as f64 + 0.5) * CELL, (y as f64 + 0.5) * CELL];
            if z >= highest + building::rules::storey(kind)
                && shape::contains(&rings, centre)
                && outside_parts(centre)
            {
                sources.insert(file);
                samples.push((DVec2::from(centre), z));
            }
        }
    }
    let pitch = if outline.parking || narrow(&rings[0]) {
        None
    } else {
        pitched(&rings[0], &samples)
    };
    let (height, steps, basis) = if samples.len() >= 3 {
        if outline.parking || pitch.is_some() {
            let mut elevations = samples.iter().map(|s| s.1).collect::<Vec<_>>();
            let deck = median(&mut elevations);
            let mut enclosures = Vec::new();
            if outline.parking {
                enclosures = terraces(&rings, &part_rings, &samples, 3.1).1;
                enclosures.retain(|step| step.z >= deck + 3.1);
            }
            (deck, enclosures, "lidar")
        } else {
            let (z, steps) = terraces(&rings, &part_rings, &samples, building::rules::storey(kind));
            (z, steps, "lidar")
        }
    } else {
        let fallback = outline
            .mapped_height
            .map(|h| (f64::from(h), "OSM height"))
            .or_else(|| {
                outline.mapped_levels.map(|l| {
                    (
                        building::rules::walls(kind, l as f64, building::Roof::Flat),
                        "OSM levels",
                    )
                })
            })
            .or_else(|| {
                outline
                    .microsoft_height
                    .map(|h| (h as f64, "Microsoft height"))
            });
        let (h, basis) = fallback.unwrap_or((building::rules::storey(kind), "regional storey"));
        sources.clear();
        (
            highest + h.max(building::rules::storey(kind)),
            vec![],
            basis,
        )
    };
    let area = shape::area(&rings);
    use building::look::{Family, Form, Style, WALLS, WallTag};
    let style = Style {
        wall: outline.wall_family.map(|i| WallTag(Family::ALL[i])),
        wall_colour: outline.wall_colour,
        roof: outline
            .roof_family
            .map(|i| building::look::RoofTag(building::look::RoofFamily::ALL[i])),
        roof_colour: outline.roof_colour,
    };
    let (wall_id, roof_id) = building::look::choose(
        building::Kind::from_code(outline.kind)?,
        height - base,
        area,
        &style,
        building::look::foot_of(&outline.rings, base),
    );
    let finish = WALLS[wall_id as usize];
    let wall = match (finish.form, finish.family) {
        (Form::Curtain, _) => landmark::mesh::material::HOSPITAL_CURTAIN,
        (_, Family::Brick) if outline.wall_family.is_some() => landmark::mesh::material::HOSPITAL_CASEMENT,
        _ => landmark::mesh::material::HOSPITAL_FRAME,
    };
    Ok(Some(Envelope {
        sources,
        source: outline.source,
        part: outline.part,
        area,
        cap: if outline.parking {
            1
        } else {
            landmark::mesh::material::REGIONAL_ROOF + roof_id
        },
        wall: if outline.parking { 49 } else { wall },
        parking: outline.parking,
        pitch,
        basis,
        steps,
        rings,
        base: base - 1.,
        mean_ground: ground_integral / perimeter,
        high_ground: highest,
        height,
    }))
}

// A narrow mapped footprint can collect returns from a wall beside it.
fn narrow(ring: &[[f64; 2]]) -> bool {
    ring.iter().zip(ring.iter().cycle().skip(1)).any(|(a, b)| {
        let Some(axis) = (DVec2::from(*b) - DVec2::from(*a)).perp().try_normalize() else {
            return false;
        };
        let (lo, hi) = ring
            .iter()
            .map(|p| DVec2::from(*p).dot(axis))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            });
        hi - lo < 6.
    })
}

// Bound the error where a wide tolerance would bridge the arms of a narrow wing.
fn outline_tolerance(ring: &[[f64; 2]]) -> f64 {
    let area = shape::signed_area2(ring).abs();
    for tolerance in [32., 16., 8., 4., 2.] {
        if let Some(simple) = shape::simplify(ring, tolerance) {
            let ratio = shape::signed_area2(&simple).abs() / area;
            if (0.88..1.12).contains(&ratio) {
                return tolerance;
            }
        }
    }
    0.5
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let sites: Vec<Campus> = serde_json::from_slice(&fs::read(args.sites)?)?;
    if sites.len() != args.count {
        return Err(format!(
            "expected {} qualifying campuses, found {}",
            args.count,
            sites.len()
        )
        .into());
    }
    let site = sites.get(args.slot).ok_or("campus absent")?;
    let [south, west, north, east] = site.bounds;
    let plan = Plan::at(Geodetic::from_degrees(
        (south + north) / 2.,
        (west + east) / 2.,
        0.,
    ));
    let bounds = source::Bounds {
        south,
        west,
        north,
        east,
    }
    .grown(0.002);
    let tiles = lidar::selected_tiles(
        &args.lidar,
        &args.geoid18,
        bounds,
        &|b| {
            b.north >= bounds.south
                && b.south <= bounds.north
                && b.east >= bounds.west
                && b.west <= bounds.east
        },
        &|class, _, _| matches!(class, 1 | 6),
        Some(1.),
    )?;
    // LAS 1.4 R15, table 17. Prefer the building class in each cell.
    // Unassigned single returns supply roof samples where a survey only classifies ground.
    let mut cells = BTreeMap::<_, (Vec<(f64, usize)>, Vec<(f64, usize)>)>::new();
    let mut nadcon = nadcon::Adjustment::open(&args.nadcon)?;
    let geoid = source::load(&args.geoid18, bounds.grown(0.1))?.ok_or("outside GEOID18")?;
    let mut modern_cells = BTreeSet::new();
    for (file, (_, adjustment, returns, _)) in tiles.into_iter().enumerate() {
        for r in returns {
            if r.class != 6 && !r.single {
                continue;
            }
            let mut g = Geodetic {
                lat: r.lat,
                lon: r.lon,
                height: r.height,
            };
            if adjustment == datum::Nad83::Nsrs2007 {
                g = nadcon.correct_lidar(g, &geoid)?;
            }
            let p = plan.of(to_ecef(g));
            let key = (cell(p.x), cell(p.y));
            let entry = cells.entry(key).or_default();
            if adjustment == datum::Nad83::Nsrs2007 {
                if modern_cells.contains(&key) {
                    continue;
                }
            } else if modern_cells.insert(key) {
                entry.0.clear();
                entry.1.clear();
            }
            let (roof, other) = entry;
            if r.class == 6 {
                roof.push((p.z, file));
            } else {
                other.push((p.z, file));
            }
        }
    }
    let grid = cells
        .into_iter()
        .map(|(key, (mut roof, mut other))| {
            let samples = if roof.is_empty() {
                &mut other
            } else {
                &mut roof
            };
            let mid = samples.len() / 2;
            let (_, sample, _) =
                samples.select_nth_unstable_by(mid, |a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            (key, *sample)
        })
        .collect();
    let ground = Ground::new(&args.terrain, 13)?;
    // OSM Simple 3D Buildings: parts replace the parent outline. This is
    // also the ownership convention in surveyor/src/buildings.rs.
    let parts: Vec<_> = site
        .buildings
        .iter()
        .filter(|b| b.part)
        .map(|p| {
            let ring = &p.rings[0];
            // Use a point strictly inside the part even for U-shaped wings.
            let vertices: Vec<_> = p.rings.iter().flatten().collect();
            let triangle = shape::triangulate(&p.rings)
                .ok()
                .and_then(|t| t.get(..3).map(|v| [v[0], v[1], v[2]]));
            let point = triangle
                .map(|t| {
                    let [a, b, c] = t.map(|i| vertices[i as usize]);
                    [(a[0] + b[0] + c[0]) / 3., (a[1] + b[1] + c[1]) / 3.]
                })
                .unwrap_or(ring[0]);
            (point, p)
        })
        .collect();
    let mut envelopes = laps::parallel::map(&site.buildings, |_, f| {
        let children: Vec<_> = parts
            .iter()
            .filter_map(|(xy, part)| (!f.part && shape::contains(&f.rings, *xy)).then_some(*part))
            .collect();
        measure(f, plan, &ground, &grid, &children)
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    if envelopes.is_empty() {
        return Err("no roof measurements".into());
    }
    let broad: Vec<_> = envelopes
        .iter()
        .filter(|e| !narrow(&e.rings[0]))
        .map(|e| (e.rings.clone(), e.height))
        .collect();
    for e in &mut envelopes {
        if narrow(&e.rings[0]) {
            let adjacent = broad
                .iter()
                .filter(|(r, _)| shape::distance(&e.rings, r) <= 8.)
                .map(|(_, z)| *z)
                .fold(e.base + 1., f64::max);
            e.height = e.height.min(adjacent + 6.).max(e.high_ground + 3.9);
        }
    }
    envelopes.sort_by(|a, b| b.area.total_cmp(&a.area).then(a.source.cmp(&b.source)));
    let mut shells = Vec::<Value>::new();
    let roofs = Vec::<Value>::new();
    let mut ways = vec![];
    let mut relations = vec![];
    let distant_step = envelopes
        .iter()
        .take(3)
        .flat_map(|e| e.steps.iter().map(move |step| (e, step)))
        .filter(|(e, s)| s.z - e.height >= 8. && shape::area(&s.rings) >= 600.)
        .max_by(|(a, s), (b, t)| {
            ((s.z - a.height) * shape::area(&s.rings))
                .total_cmp(&((t.z - b.height) * shape::area(&t.rings)))
        })
        .map(|(_, s)| s);
    for (i, e) in envelopes.iter().enumerate() {
        let rings_at = |z: f64| {
            e.rings
                .iter()
                .map(|r| r.iter().map(|p| [p[0], p[1], z]).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        let cutoff = if i < 3 {
            32.
        } else if e.area >= 400. {
            8.
        } else {
            2.
        };
        shells.push(json!({"lower":rings_at(e.base),"upper":rings_at(e.height),"upright":true,"wall":e.wall,"facade":!e.parking,"cap":e.cap,"max_tolerance":cutoff,"outline_tolerance_limit":if e.part {0.} else {outline_tolerance(&e.rings[0])},"preserve_small_faces":true}));
        for step in &e.steps {
            let reach = if distant_step.is_some_and(|s| std::ptr::eq(s, step)) {
                32.
            } else if cutoff >= 8. && shape::area(&step.rings) >= 250. {
                8.
            } else {
                2.
            };
            let contour = |z: f64| {
                step.rings
                    .iter()
                    .map(|ring| ring.iter().map(|p| [p[0], p[1], z]).collect::<Vec<_>>())
                    .collect::<Vec<_>>()
            };
            shells.push(json!({"lower":contour(e.height),"upper":contour(step.z),"upright":true,"wall":e.wall,"facade":!e.parking,"cap":e.cap,"max_tolerance":reach,"outline_tolerance_limit":0.,"preserve_small_faces":true}));
        }
        match building::Source::from_code(e.source) {
            building::Source::Way(id) => ways.push(id),
            building::Source::Relation(id) => relations.push(id),
            _ => return Err("unexpected footprint source".into()),
        }
    }
    // The drawn top of the campus at a point: the highest roof or terrace
    // whose outline holds it.
    let drawn_top = |p: DVec2| {
        envelopes
            .iter()
            .filter(|e| shape::contains(&e.rings, p.to_array()))
            .map(|e| {
                e.steps
                    .iter()
                    .filter(|s| shape::contains(&s.rings, p.to_array()))
                    .map(|s| s.z)
                    .fold(e.height, f64::max)
            })
            .reduce(f64::max)
    };
    let to_plan = |[lat, lon]: [f64; 2]| plan.of(to_ecef(Geodetic::from_degrees(lat, lon, 0.))).truncate();
    let ground_at = |p: DVec2| -> Result<f64, String> {
        let g = geodesy::from_ecef(plan.position(p.extend(0.)));
        let h = ground.height(g.lat.to_degrees(), g.lon.to_degrees()).ok_or("pad outside terrain")?;
        Ok(plan.of(to_ecef(Geodetic { height: h, ..g })).z)
    };
    let navd88 = |p: DVec3| -> Result<f64, String> {
        let g = geodesy::wgs84_to_nad83(geodesy::from_ecef(plan.position(p)));
        Ok(g.height - geoid.at(g.lat.to_degrees(), g.lon.to_degrees()).ok_or("outside GEOID18")?)
    };
    let degrees = |p: DVec2| {
        let g = geodesy::from_ecef(plan.position(p.extend(0.)));
        [g.lat.to_degrees(), g.lon.to_degrees()]
    };
    let mut pads = vec![];
    let mut perimeter_lights = vec![];
    for heliport in &site.heliports {
        for pad in &heliport.pads {
            let outline = pad.outline.as_ref().map(|r| ccw(r.iter().map(|&p| to_plan(p)).collect()));
            let centre = match (&outline, pad.point) {
                (Some(ring), _) => DVec2::from(shape::centroid(&[ring.iter().map(|p| p.to_array()).collect()])),
                (None, Some(point)) => to_plan(point),
                _ => return Err(format!("{} {}: no mapped pad", heliport.faa, pad.name).into()),
            };
            // A true course, clockwise from north, in the plan's east and north.
            let course = pad.course.map(|c| DVec2::new(c.to_radians().sin(), c.to_radians().cos()));
            let along = match (&outline, course) {
                (Some(ring), _) => {
                    let edges: Vec<_> = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| *b - *a).filter(|e| e.length() >= 2.).collect();
                    let candidates = edges.iter().flat_map(|e| [e.normalize(), e.perp().normalize()]);
                    match course {
                        // The mapped side nearest the primary approach.
                        Some(c) => candidates.max_by(|a, b| a.dot(c).abs().total_cmp(&b.dot(c).abs())).map(|a| a * a.dot(c).signum()),
                        // The longest mapped side.
                        None => edges.iter().max_by(|a, b| a.length().total_cmp(&b.length())).map(|e| e.normalize()),
                    }
                    .ok_or("degenerate pad outline")?
                }
                (None, Some(c)) => c,
                (None, None) => return Err(format!("{} {}: a mapped point needs an approach course", heliport.faa, pad.name).into()),
            };
            let frame = Frame { centre, along, across: -along.perp() };
            let tlof = tlof_ring(&frame, &pad.tlof, 0.);
            let flat = |r: &Vec<DVec2>| shape::area(&[r.iter().map(|p| p.to_array()).collect()]);
            let deck_ring = match &outline {
                Some(ring) if flat(ring) > flat(&tlof) => ring.clone(),
                _ => tlof.clone(),
            };
            let deck_xy: Vec<[f64; 2]> = deck_ring.iter().map(|p| p.to_array()).collect();
            let tlof_xy: Vec<[f64; 2]> = tlof.iter().map(|p| p.to_array()).collect();
            // The lidar cells of the TLOF; else the plate's height above the ground.
            let mut cells: Vec<f64> = grid
                .iter()
                .filter(|((x, y), _)| shape::contains(&[tlof_xy.clone()], [(*x as f64 + 0.5) * CELL, (*y as f64 + 0.5) * CELL]))
                .map(|(_, (z, _))| *z)
                .collect();
            let terrain = ground_at(centre)?;
            let (measured, basis) = if cells.len() >= 2 {
                (median(&mut cells), "lidar")
            } else {
                (terrain + pad.agl_ft * FOOT, "plate")
            };
            // The deck stands on what is drawn below it: a roof, or the
            // ground. A roof deck can overhang its building.
            let mut floor = f64::INFINITY;
            for p in deck_ring.iter().chain([&centre]) {
                floor = floor.min(match drawn_top(*p) {
                    Some(z) => z,
                    None if pad.rooftop => continue,
                    None => ground_at(*p)? - 0.5,
                });
            }
            if !floor.is_finite() {
                return Err(format!("{} {}: a roof pad off every roof", heliport.faa, pad.name).into());
            }
            let support = drawn_top(centre).unwrap_or(terrain);
            let deck = measured.max(support + 0.1);
            // The FAA surface code sets the deck: asphalt, metal mats or
            // concrete. Its sides are formed concrete or painted steel.
            use landmark::mesh::material::{CONCRETE, FORMED_CONCRETE, GALVANIZED_STEEL, PAINTED_STEEL, ROAD};
            let (cap, wall) = match pad.surface.as_deref() {
                Some("ASPH" | "ASPH-CONC") => (ROAD, FORMED_CONCRETE),
                Some("MATS") => (GALVANIZED_STEEL, PAINTED_STEEL),
                _ => (CONCRETE, FORMED_CONCRETE),
            };
            shells.push(layer(&[deck_ring.clone()], floor, deck, cap, wall, 8.));
            shells.extend(marking(&frame, &pad.tlof, pad.d, deck));
            let lit = if pad.perimeter_lights { perimeter(&frame, &pad.tlof) } else { vec![] };
            for p in &lit {
                let at = plan.position(p.extend(deck + 0.05));
                perimeter_lights.push(lights::Light {
                    what: format!("heliport perimeter, {} {}", heliport.faa, pad.name),
                    at: at.to_array(),
                    ground: false,
                    mount: 0.,
                    facing: 0.,
                    fixture: lights::Fixture::HeliportPerimeter,
                    phase: lights::phase(at),
                });
            }
            pads.push(json!({
                "faa": heliport.faa, "pad": pad.name, "plate": heliport.plate, "revised": heliport.revised,
                "centre": degrees(centre), "record": pad.record,
                "outline_centre": outline.as_ref().map(|r| degrees(DVec2::from(shape::centroid(&[r.iter().map(|p| p.to_array()).collect()])))),
                "along": along.to_array(), "tlof": tlof_xy, "deck_outline": deck_xy,
                "basis": basis, "cells": cells.len(), "measured": measured, "deck": deck, "floor": floor,
                "deck_navd88": navd88(centre.extend(deck))?, "ground_navd88": navd88(centre.extend(terrain))?,
                "msl_ft": pad.msl_ft, "agl_ft": pad.agl_ft, "lights": lit.len(),
            }));
        }
    }
    // Lit FAA obstacles on a campus building: the light goes on the drawn
    // top where it agrees with the filed height within 6 m (20 ft).
    let dof_text: String = fs::read(&args.dof)?.iter().map(|&b| b as char).collect();
    let mut positions = BTreeMap::new();
    let mut obstacles = vec![];
    for o in dof::within(&dof_text, site.bounds)? {
        if dof::lights(&o).is_empty() {
            continue;
        }
        let p = to_plan([o.lat, o.lon]);
        let terrain = ground_at(p)?;
        let top = drawn_top(p);
        let snapped = top.filter(|z| (z - terrain - o.agl).abs() < 6.);
        if let Some(z) = snapped {
            positions.insert(o.number.clone(), plan.position(p.extend(z)).to_array());
        }
        obstacles.push(json!({"number": o.number, "lighting": o.lighting.to_string(), "agl": o.agl,
            "drawn_above_ground": top.map(|z| z - terrain), "snapped": snapped.is_some()}));
    }
    fs::write(&args.positions, serde_json::to_vec_pretty(&positions)?)?;
    let set = lights::Set {
        format: lights::FORMAT,
        name: format!("{} heliports", site.name),
        attribution: vec![],
        sources: vec![
            "Perimeter lights: FAA AC 150/5390-2D paragraph 4.13.1 on the TLOF of each Caltrans heliport plate, at the mapped pad".into(),
        ],
        lights: perimeter_lights,
    };
    fs::write(&args.lights, serde_json::to_vec(&set)?)?;
    let name_of = |file: usize| {
        let path = &args.lidar[file];
        let name = path.file_name().unwrap().to_string_lossy();
        let repo = path
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.file_name())
            .unwrap()
            .to_string_lossy();
        format!("{repo}/{name}")
    };
    let measurements: Vec<_> = envelopes
        .iter()
        .map(|e| -> Result<Value, String> {
            let mut peak = (e.rings[0][0], e.height);
            for step in &e.steps {
                if step.z > peak.1 {
                    peak = (step.rings[0][0], step.z);
                }
            }
            let position = plan.position(DVec2::from(peak.0).extend(peak.1));
            let g = geodesy::wgs84_to_nad83(geodesy::from_ecef(position));
            let undulation = geoid.at(g.lat.to_degrees(), g.lon.to_degrees()).ok_or("roof outside GEOID18")?;
            Ok(json!({
                "mean_ground": e.mean_ground, "high_ground": e.high_ground,
                "roof_navd88": g.height - undulation,
                "source": e.source, "basis":e.basis, "parking":e.parking,"pitched":e.pitch.is_some(),"base": e.base, "median_roof": e.height, "peak_eave": peak.1,
                "tiles": e.sources.iter().map(|&i|name_of(i)).collect::<Vec<_>>()
            }))
        })
        .collect::<Result<_, _>>()?;
    let survey = json!({"name":site.name,"plan":plan,"roofs":roofs,"shells":shells,"pads":pads,"obstacles":obstacles,
        "osm_ways":ways,"osm_relations":relations,"measurements":measurements,
        "attribution":[landmark::osm::ATTRIBUTION,"NOAA Digital Coast and USGS 3DEP lidar"]});
    fs::write(args.out, serde_json::to_vec(&survey)?)?;
    Ok(())
}
