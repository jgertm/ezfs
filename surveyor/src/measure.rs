//! Measures a girder bridge: the middle of its deck, its edges, its
//! height, and what else lidar shows of it. `landmark::bridge` says
//! what comes out and how far each number can be trusted.
//!
//! The measuring starts from the mapped road, which is good to a few
//! metres, and ends on the surveyed deck:
//!
//! 1. The mapped carriageways give a first axis, midway between them.
//! 2. The returns the survey classified as bridge deck give the deck's
//!    middle at every station; the axis is moved onto it.
//! 3. Where those returns begin and end is the deck: station 0 and
//!    `length`.
//! 4. Along that axis, every `step`: the edges, the height on the axis
//!    and the crossfall either side, from fits to the roadway's
//!    returns; the ground or water beside; then footings and poles.
//! 5. Stretches the survey does not have are filled from both sides,
//!    and marked.

use landmark::bridge::{Barrier, BarrierPoint, Basis, Beside, Dashes, Marking, Pier, Pole, Section, Way};
use landmark::osm::Extract;

use crate::axis::{Axis, midway};
use crate::lidar::{Return, class};

/// A return as the axis sees it.
#[derive(Clone, Copy, Debug)]
pub struct Local {
    pub station: f64,
    pub offset: f64,
    /// Above the ellipsoid, m.
    pub height: f64,
    pub class: u8,
    pub intensity: u16,
}

/// How far from the axis anything is looked at, m.
pub const REACH: f64 = 45.0;

/// The widest a deck is taken to be: returns of the deck's class
/// further from the axis than this belong to something else.
const WIDEST: f64 = 30.0;

/// A stretch of roadway either side of the axis is fitted for the
/// deck's height from `KERB` metres out, clear of a median barrier, to
/// this share of the way to the edge, clear of shoulders, sidewalks and
/// what divides them from the traffic.
const KERB: f64 = 1.5;
const ROADWAY: f64 = 0.7;

pub fn locals(axis: &Axis, returns: &[Return]) -> Vec<Local> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let chunk = returns.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let workers: Vec<_> = returns
            .chunks(chunk)
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .map(|r| {
                            let (station, offset) = axis.locate(r.lat, r.lon);
                            Local { station, offset, height: r.height, class: r.class, intensity: r.intensity }
                        })
                        .filter(|l| l.offset.abs() <= REACH)
                        .collect::<Vec<Local>>()
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("a worker panicked")).collect()
    })
}

/// Returns sorted into stretches `step` long centred on `first`,
/// `first + step` and so on.
fn binned(locals: &[Local], first: f64, step: f64, count: usize) -> Vec<Vec<Local>> {
    let mut bins = vec![Vec::new(); count];
    for local in locals {
        let n = ((local.station - first) / step + 0.5).floor();
        if n >= 0.0 && (n as usize) < count {
            bins[n as usize].push(*local);
        }
    }
    bins
}

pub fn median(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    Some(if n % 2 == 1 { values[n / 2] } else { (values[n / 2 - 1] + values[n / 2]) / 2.0 })
}

/// The edges of the deck in one stretch: the run of deck returns that
/// holds the axis, across gaps no wider than a vehicle hides. Offsets
/// are sorted into cells a quarter of a metre wide; a cell counts with
/// two returns.
fn edges(deck: &[Local]) -> Option<(f64, f64)> {
    const CELL: f64 = 0.25;
    const GAP: f64 = 4.0;
    let cells = (2.0 * WIDEST / CELL) as usize;
    let cell = |offset: f64| ((offset + WIDEST) / CELL) as usize;
    let mut counts = vec![0u32; cells];
    for l in deck.iter().filter(|l| l.offset.abs() < WIDEST) {
        counts[cell(l.offset).min(cells - 1)] += 1;
    }
    let occupied = |n: usize| counts[n] >= 2;
    // The occupied cell nearest the axis, if it is within a gap of it.
    let middle = cells / 2;
    let start = (0..(GAP / CELL) as usize)
        .flat_map(|d| [middle + d, middle - d])
        .find(|&n| occupied(n))?;
    let walk = |step: isize| {
        let (mut edge, mut n, mut gap) = (start, start as isize, 0.0);
        while n >= 0 && (n as usize) < cells && gap <= GAP {
            if occupied(n as usize) {
                (edge, gap) = (n as usize, 0.0);
            } else {
                gap += CELL;
            }
            n += step;
        }
        edge
    };
    let (left, right) = (walk(-1), walk(1));
    let within = |n: usize| deck.iter().filter(move |l| l.offset.abs() < WIDEST && cell(l.offset) == n).map(|l| l.offset);
    Some((within(left).fold(f64::INFINITY, f64::min), within(right).fold(f64::NEG_INFINITY, f64::max)))
}

fn det(m: [[f64; 3]; 3]) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

/// Solves three equations in three unknowns, `m x = v`, by Cramer's rule.
fn solve(m: [[f64; 3]; 3], v: [f64; 3]) -> Option<[f64; 3]> {
    let d = det(m);
    let column = |n: usize| {
        let mut c = m;
        for row in 0..3 {
            c[row][n] = v[row];
        }
        det(c) / d
    };
    (d.abs() > 1e-9).then(|| [column(0), column(1), column(2)])
}

/// A plane through points `(x, y, height)`, `height = a + b x + c y`,
/// by least squares, fitted three times over with the points more than
/// `max(0.08 m, 2.5 sigma)` off the plane before left out: what stands
/// on the roadway is not the roadway. Returns `a`, `b`, `c`.
fn plane(points: &[(f64, f64, f64)]) -> Option<[f64; 3]> {
    let fit = |points: &[(f64, f64, f64)]| -> Option<[f64; 3]> {
        let mut m = [[0.0; 3]; 3];
        let mut v = [0.0; 3];
        for &(x, y, z) in points {
            let row = [1.0, x, y];
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += row[i] * row[j];
                }
                v[i] += row[i] * z;
            }
        }
        (points.len() >= 12).then(|| solve(m, v)).flatten()
    };
    let mut kept = points.to_vec();
    let mut result = fit(&kept)?;
    for _ in 0..2 {
        let [a, b, c] = result;
        let off = |&(x, y, z): &(f64, f64, f64)| z - a - b * x - c * y;
        let sigma = (kept.iter().map(|p| off(p).powi(2)).sum::<f64>() / kept.len() as f64).sqrt();
        let limit = (2.5 * sigma).max(0.08);
        kept.retain(|p| off(p).abs() <= limit);
        result = fit(&kept)?;
    }
    Some(result)
}

/// What one stretch of the survey shows of the deck.
#[derive(Clone, Copy, Debug)]
struct Seen {
    left: f64,
    right: f64,
    /// The deck's height on the axis, above the ellipsoid, m.
    height: f64,
    crossfall: [f64; 2],
}

/// `station` is the middle of the stretch. The deck's returns need not
/// fill the stretch, as they do not where the deck or the survey ends
/// in it, but must cover two fifths of it for the grade to be told.
fn seen(bin: &[Local], station: f64, step: f64) -> Option<Seen> {
    let deck: Vec<Local> = bin.iter().filter(|l| l.class == class::BRIDGE_DECK).copied().collect();
    let (left, right) = edges(&deck)?;
    let side = |sign: f64, edge: f64| {
        // The roadway on one side as a plane: across, along, height.
        let points: Vec<(f64, f64, f64)> = deck
            .iter()
            .map(|l| (l.offset * sign, l.station - station, l.height))
            .filter(|&(x, ..)| x > KERB && x < edge * sign * ROADWAY)
            .collect();
        let (from, to) = points
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(from, to), &(_, y, _)| (from.min(y), to.max(y)));
        (to - from >= 0.4 * step).then(|| plane(&points)).flatten()
    };
    let ([left_height, left_fall, _], [right_height, right_fall, _]) = (side(-1.0, left)?, side(1.0, right)?);
    Some(Seen {
        left,
        right,
        height: (left_height + right_height) / 2.0,
        crossfall: [left_fall, right_fall],
    })
}

/// The ground or water beside the deck in one stretch.
fn beside(bin: &[Local], left: f64, right: f64) -> Option<Beside> {
    let near = |l: &&Local| (l.offset < left - 3.0 && l.offset > left - 25.0) || (l.offset > right + 3.0 && l.offset < right + 25.0);
    let surface: Vec<&Local> = bin
        .iter()
        .filter(|l| l.class == class::GROUND || l.class == class::WATER)
        .filter(near)
        .collect();
    let water = surface.iter().filter(|l| l.class == class::WATER).count() as f64;
    (surface.len() >= 20).then(|| Beside {
        height: median(surface.iter().map(|l| l.height).collect()).unwrap(),
        water: water / surface.len() as f64,
    })
}

/// The middle of the deck as an offset from a first axis, by station:
/// the middle of each stretch's edges, the median of five neighbours
/// taken to drop a stretch a lorry spoiled, straight between the
/// stretches that have one and level beyond the first and last.
fn middle(locals: &[Local], axis: &Axis, step: f64) -> Result<impl Fn(f64) -> f64, String> {
    let count = ((axis.last() - axis.first()) / step) as usize + 1;
    let bins = binned(locals, axis.first(), step, count);
    let raw: Vec<Option<f64>> = bins
        .iter()
        .map(|bin| {
            let deck: Vec<Local> = bin.iter().filter(|l| l.class == class::BRIDGE_DECK).copied().collect();
            edges(&deck).filter(|_| deck.len() >= 50).map(|(left, right)| (left + right) / 2.0)
        })
        .collect();
    let known: Vec<(f64, f64)> = (0..count)
        .filter(|&n| raw[n].is_some())
        .filter_map(|n| {
            let around = (n.saturating_sub(2)..(n + 3).min(count)).filter_map(|m| raw[m]).collect();
            median(around).map(|offset| (axis.first() + n as f64 * step, offset))
        })
        .collect();
    if known.len() < 2 {
        return Err("the survey has no bridge deck along the mapped ways".into());
    }
    Ok(move |station: f64| interpolate(&known, station))
}

/// The value at `x` of a line through `points`, sorted by x; level
/// beyond its ends.
fn interpolate(points: &[(f64, f64)], x: f64) -> f64 {
    let n = points.partition_point(|&(px, _)| px <= x);
    match n {
        0 => points[0].1,
        n if n == points.len() => points[n - 1].1,
        n => {
            let ((x0, y0), (x1, y1)) = (points[n - 1], points[n]);
            y0 + (y1 - y0) * (x - x0) / (x1 - x0)
        }
    }
}

/// Where the deck begins and ends along an axis that runs down its
/// middle: the first and last metre in which deck returns within 4 m of
/// the axis are at least a quarter as many as they usually are, and so
/// are the two metres after, or before.
fn extent(locals: &[Local], axis: &Axis) -> Result<(f64, f64), String> {
    let count = (axis.last() - axis.first()) as usize + 1;
    let near: Vec<Local> = locals
        .iter()
        .filter(|l| l.class == class::BRIDGE_DECK && l.offset.abs() < 4.0)
        .copied()
        .collect();
    let bins = binned(&near, axis.first() + 0.5, 1.0, count);
    let usual = median(bins.iter().filter(|b| !b.is_empty()).map(|b| b.len() as f64).collect())
        .ok_or("the survey has no bridge deck on the axis")?;
    let dense = |n: usize| bins[n].len() as f64 >= usual / 4.0;
    let begin = (0..count - 2).find(|&n| dense(n) && dense(n + 1) && dense(n + 2));
    let end = (2..count).rev().find(|&n| dense(n) && dense(n - 1) && dense(n - 2));
    let (begin, end) = begin.zip(end).ok_or("the survey has no bridge deck on the axis")?;
    Ok((
        bins[begin].iter().map(|l| l.station).fold(f64::INFINITY, f64::min),
        bins[end].iter().map(|l| l.station).fold(f64::NEG_INFINITY, f64::max),
    ))
}

/// A parabola through points by least squares: its value and slope at `x`.
fn parabola(points: &[(f64, f64)], x: f64) -> (f64, f64) {
    // Normal equations in powers of (px - x).
    let mut s = [0.0; 5];
    let mut t = [0.0; 3];
    for &(px, py) in points {
        let d = px - x;
        for (k, s) in s.iter_mut().enumerate() {
            *s += d.powi(k as i32);
        }
        for (k, t) in t.iter_mut().enumerate() {
            *t += py * d.powi(k as i32);
        }
    }
    let [value, slope, _] = solve([[s[0], s[1], s[2]], [s[1], s[2], s[3]], [s[2], s[3], s[4]]], t)
        .expect("a parabola needs three stations");
    (value, slope)
}

/// Heights across a stretch with none, from `a` to `b`, given the
/// heights surveyed either side: the cubic that leaves each side at the
/// height and grade a parabola fitted to the nearest `FLANK` metres has
/// there. With it, how far off it may be. A deck over a hole in a
/// survey is over open water, at a crest: if it curves one way only,
/// it lies below the grades carried on from both sides and above the
/// straight line between them, and the cubic is wrong by no more than
/// the further of those two is from it.
fn bridge_gap(surveyed: &[(f64, f64)], a: f64, b: f64) -> (impl Fn(f64) -> f64, impl Fn(f64) -> f64) {
    const FLANK: f64 = 100.0;
    let before: Vec<(f64, f64)> = surveyed.iter().filter(|&&(s, _)| s <= a && s > a - FLANK).copied().collect();
    let after: Vec<(f64, f64)> = surveyed.iter().filter(|&&(s, _)| s >= b && s < b + FLANK).copied().collect();
    let ((ha, ga), (hb, gb)) = (parabola(&before, a), parabola(&after, b));
    let length = b - a;
    let cubic = move |station: f64| {
        let t = (station - a) / length;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * ha + (t3 - 2.0 * t2 + t) * length * ga + (3.0 * t2 - 2.0 * t3) * hb + (t3 - t2) * length * gb
    };
    let off = move |station: f64| {
        let chord = ha + (hb - ha) * (station - a) / length;
        let (from_a, from_b) = (ha + ga * (station - a), hb + gb * (station - b));
        // Whichever way it curves, the grades carried on are both on
        // the other side of the deck from the chord.
        let tangents = if from_a + from_b >= 2.0 * chord { from_a.min(from_b) } else { from_a.max(from_b) };
        let height = cubic(station);
        (tangents - height).abs().max((chord - height).abs())
    };
    (cubic, off)
}

/// The sections of the bridge along its final axis, station 0 at the
/// deck's beginning, and the stretches of the deck without lidar.
pub fn sections(locals: &[Local], axis: &Axis, length: f64, step: f64) -> Result<(Vec<Section>, Vec<[f64; 2]>), String> {
    let count = ((axis.last() - axis.first()) / step + 0.5) as usize + 1;
    let bins = binned(locals, axis.first(), step, count);
    let station = |n: usize| axis.first() + n as f64 * step;
    let on_deck = |n: usize| station(n) >= 0.0 && station(n) <= length;

    let seen: Vec<Option<Seen>> = (0..count)
        .map(|n| on_deck(n).then(|| seen(&bins[n], station(n), step)).flatten())
        .collect();
    // An edge is the median of its five neighbours': a lorry hides a
    // strip of deck from one stretch, not from five.
    let smooth = |n: usize, edge: fn(&Seen) -> f64| {
        median((n.saturating_sub(2)..(n + 3).min(count)).filter_map(|m| seen[m].as_ref().map(edge)).collect())
    };
    let surveyed: Vec<(f64, f64)> = (0..count).filter_map(|n| seen[n].map(|s| (station(n), s.height))).collect();
    if surveyed.len() < 4 {
        return Err("the survey shows too little of the deck to measure it".into());
    }

    // The stretches of deck without lidar, each from the last section
    // seen before it to the first after.
    let mut gaps: Vec<(usize, usize)> = Vec::new();
    let mut last = None;
    for n in (0..count).filter(|&n| on_deck(n)) {
        match (seen[n].is_some(), last) {
            (true, Some(before)) if n > before + 1 => gaps.push((before, n)),
            (true, None) if station(n) >= step => return Err("the survey does not show where the deck begins".into()),
            _ => {}
        }
        if seen[n].is_some() {
            last = Some(n);
        }
    }
    if last.is_none_or(|n| station(n) < length - step) {
        return Err("the survey does not show where the deck ends".into());
    }

    let position = |n: usize, height: f64| {
        let frame = axis.frame(station(n));
        (frame.foot + frame.up * height).to_array()
    };
    let mut sections: Vec<Option<Section>> = (0..count)
        .map(|n| {
            if let Some(s) = seen[n] {
                let (left, right) = (smooth(n, |s| s.left)?, smooth(n, |s| s.right)?);
                Some(Section {
                    station: station(n),
                    position: position(n, s.height),
                    edges: Some([left, right]),
                    crossfall: Some(s.crossfall),
                    beside: beside(&bins[n], left, right),
                    basis: Basis::Surveyed,
                    uncertainty: 0.0,
                })
            } else if !on_deck(n) {
                // The road on the ground: the ground returns on the axis.
                let ground: Vec<f64> = bins[n]
                    .iter()
                    .filter(|l| l.class == class::GROUND && l.offset.abs() < 3.0)
                    .map(|l| l.height)
                    .collect();
                (ground.len() >= 20).then(|| Section {
                    station: station(n),
                    position: position(n, median(ground).unwrap()),
                    edges: None,
                    crossfall: None,
                    beside: None,
                    basis: Basis::Ground,
                    uncertainty: 0.0,
                })
            } else {
                None
            }
        })
        .collect();

    for &(before, after) in &gaps {
        let (a, b) = (station(before), station(after));
        let (height, off) = bridge_gap(&surveyed, a, b);
        let (from, to) = (sections[before].unwrap(), sections[after].unwrap());
        for n in before + 1..after {
            let t = (station(n) - a) / (b - a);
            let between = |from: [f64; 2], to: [f64; 2]| [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t];
            sections[n] = Some(Section {
                station: station(n),
                position: position(n, height(station(n))),
                edges: Some(between(from.edges.unwrap(), to.edges.unwrap())),
                crossfall: Some(between(from.crossfall.unwrap(), to.crossfall.unwrap())),
                beside: None,
                basis: Basis::Interpolated,
                uncertainty: off(station(n)),
            });
        }
    }

    // The road before and after must be there without a break; a
    // section the survey has nothing for ends it.
    let first = (0..count).find(|&n| on_deck(n)).unwrap_or(0);
    let from = (0..first).rev().take_while(|&n| sections[n].is_some()).last().unwrap_or(first);
    let to = (first..count).take_while(|&n| sections[n].is_some()).last().unwrap_or(first);
    if station(to) < length - step {
        return Err(format!("no section at station {}", station(to + 1)));
    }
    Ok((
        sections[from..=to].iter().map(|s| s.unwrap()).collect(),
        gaps.iter().map(|&(before, after)| [station(before), station(after)]).collect(),
    ))
}

/// Runs of returns along the axis with no gap longer than `gap` metres.
fn clusters(mut returns: Vec<Local>, gap: f64) -> Vec<Vec<Local>> {
    returns.sort_by(|a, b| a.station.total_cmp(&b.station));
    let mut clusters: Vec<Vec<Local>> = Vec::new();
    for r in returns {
        match clusters.last_mut() {
            Some(cluster) if r.station - cluster[cluster.len() - 1].station <= gap => cluster.push(r),
            _ => clusters.push(vec![r]),
        }
    }
    clusters
}

/// The deck's height and edges at a station, between sections.
fn deck_at(sections: &[Section], station: f64) -> Option<(f64, [f64; 2])> {
    let n = sections.partition_point(|s| s.station <= station);
    let (a, b) = (sections.get(n.checked_sub(1)?)?, sections.get(n)?);
    let t = (station - a.station) / (b.station - a.station);
    let (ea, eb) = (a.edges?, b.edges?);
    Some((
        a.height() + (b.height() - a.height()) * t,
        [ea[0] + (eb[0] - ea[0]) * t, ea[1] + (eb[1] - ea[1]) * t],
    ))
}

/// The footings the survey saw: returns that are neither ground, water,
/// deck nor noise (surveys class a pile cap as anything from
/// unclassified to vegetation), under the deck or within 3 m of its
/// edges, at least 2.5 m below it and a metre above the water or ground
/// beside, where the deck is at least 6 m up. Runs of twenty or more
/// such returns no more than 25 m long, reaching at least a metre in
/// under the deck, are piers. Anything longer runs along the bridge,
/// and anything that stays out at the deck's edge hangs from it or
/// stands beside it: both are something else.
pub fn piers(locals: &[Local], sections: &[Section]) -> Vec<Pier> {
    let surface: Vec<(f64, f64)> = sections.iter().filter_map(|s| s.beside.map(|b| (s.station, b.height))).collect();
    if surface.is_empty() {
        return Vec::new();
    }
    let candidates: Vec<Local> = locals
        .iter()
        .filter(|l| !matches!(l.class, class::GROUND | class::WATER | class::BRIDGE_DECK | class::LOW_NOISE | class::HIGH_NOISE))
        .filter(|l| {
            deck_at(sections, l.station).is_some_and(|(deck, [left, right])| {
                let below = interpolate(&surface, l.station);
                deck - below >= 6.0
                    && l.height < deck - 2.5
                    && l.height > below + 1.0
                    && l.offset > left - 3.0
                    && l.offset < right + 3.0
            })
        })
        .copied()
        .collect();
    clusters(candidates, 6.0)
        .into_iter()
        .filter(|c| c.len() >= 20 && c[c.len() - 1].station - c[0].station <= 25.0)
        .filter_map(|c| {
            let along = [c[0].station, c[c.len() - 1].station];
            let station = (along[0] + along[1]) / 2.0;
            let across = [
                c.iter().map(|l| l.offset).fold(f64::INFINITY, f64::min),
                c.iter().map(|l| l.offset).fold(f64::NEG_INFINITY, f64::max),
            ];
            let (_, [left, right]) = deck_at(sections, station)?;
            (across[0] < right - 1.0 && across[1] > left + 1.0).then(|| Pier {
                station,
                along,
                across,
                height: median(c.iter().map(|l| l.height).collect()).unwrap(),
                returns: c.len() as u32,
            })
        })
        .collect()
}

/// The poles on the deck: returns of the survey's own class for poles,
/// over the deck or within 2 m of its edges and at least 3 m above it,
/// in runs no more than 3 m apart along the axis.
pub fn poles(locals: &[Local], sections: &[Section], pole_class: u8) -> Vec<Pole> {
    let candidates: Vec<Local> = locals
        .iter()
        .filter(|l| l.class == pole_class)
        .filter(|l| {
            deck_at(sections, l.station)
                .is_some_and(|(deck, [left, right])| l.height > deck + 3.0 && l.offset > left - 2.0 && l.offset < right + 2.0)
        })
        .copied()
        .collect();
    clusters(candidates, 3.0)
        .into_iter()
        .filter(|c| c.len() >= 5)
        .filter_map(|c| {
            let station = median(c.iter().map(|l| l.station).collect())?;
            let top = c.iter().map(|l| l.height).fold(f64::NEG_INFINITY, f64::max);
            // The shaft is what is well below the top; the arm's end is
            // the return near the top furthest from it.
            let foot = median(c.iter().filter(|l| l.height < top - 1.5).map(|l| l.offset).collect());
            let tip = foot.and_then(|foot| {
                c.iter()
                    .filter(|l| l.height >= top - 1.0)
                    .map(|l| l.offset)
                    .max_by(|a, b| (a - foot).abs().total_cmp(&(b - foot).abs()))
            });
            Some(Pole {
                station,
                offset: median(c.iter().map(|l| l.offset).collect())?,
                top,
                above_deck: top - deck_at(sections, station)?.0,
                foot,
                tip,
            })
        })
        .collect()
}

/// How high a return is above the roadway of a surveyed section, the
/// roadway carried under whatever stands on it. `None` off the deck.
fn above_roadway(section: &Section, local: &Local) -> Option<f64> {
    let ([left, right], [fall_left, fall_right]) = (section.edges?, section.crossfall?);
    (local.offset >= left - 0.5 && local.offset <= right + 0.5).then(|| {
        let rise = if local.offset < 0.0 { -fall_left * local.offset } else { fall_right * local.offset };
        local.height - section.height() - rise
    })
}

/// The surveyed sections, each with the returns of its stretch.
fn surveyed<'a>(locals: &[Local], sections: &'a [Section], step: f64) -> Vec<(&'a Section, Vec<Local>)> {
    let bins = binned(locals, sections[0].station, step, sections.len());
    sections
        .iter()
        .zip(bins)
        .filter(|(section, _)| section.basis == Basis::Surveyed)
        .collect()
}

/// The barriers and railings on the deck. In each surveyed section the
/// returns from 0.3 to 2 m above the roadway are sorted across the
/// deck into cells a quarter of a metre wide; a run of cells with
/// three or more, no wider than 1.25 m, may be a barrier (a car is
/// wider). Such runs are joined along the bridge where they are within
/// 0.6 m of each other across it, and a line of them is a barrier if
/// it is at least 30 m long and there in at least half of the sections
/// it passes: a lane of traffic is not.
pub fn barriers(locals: &[Local], sections: &[Section], step: f64) -> Vec<Barrier> {
    const CELL: f64 = 0.25;
    const WIDEST_BARRIER: f64 = 1.25;
    const JOIN: f64 = 0.6;
    let noise = |class: u8| class == class::LOW_NOISE || class == class::HIGH_NOISE;
    let mut tracks: Vec<Vec<BarrierPoint>> = Vec::new();
    for (section, bin) in surveyed(locals, sections, step) {
        let mut standing: Vec<(f64, f64)> = bin
            .iter()
            .filter(|l| !noise(l.class))
            .filter_map(|l| above_roadway(section, l).map(|h| (l.offset, h)))
            .filter(|&(_, h)| (0.3..=2.0).contains(&h))
            .collect();
        standing.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Runs of occupied cells.
        let cell = |offset: f64| (offset / CELL).floor() as i64;
        let mut runs: Vec<Vec<(f64, f64)>> = Vec::new();
        let mut at = 0;
        while at < standing.len() {
            let c = cell(standing[at].0);
            let end = at + standing[at..].iter().take_while(|r| cell(r.0) == c).count();
            if end - at >= 3 {
                match runs.last_mut() {
                    Some(run) if cell(run[run.len() - 1].0) + 1 >= c => run.extend_from_slice(&standing[at..end]),
                    _ => runs.push(standing[at..end].to_vec()),
                }
            }
            at = end;
        }
        for run in runs {
            let width = run[run.len() - 1].0 - run[0].0;
            if width > WIDEST_BARRIER {
                continue;
            }
            let mut heights: Vec<f64> = run.iter().map(|r| r.1).collect();
            heights.sort_by(f64::total_cmp);
            let point = BarrierPoint {
                station: section.station,
                offset: run.iter().map(|r| r.0).sum::<f64>() / run.len() as f64,
                width,
                height: heights[(heights.len() - 1) * 95 / 100],
            };
            let nearest = tracks
                .iter_mut()
                .filter(|track| track[track.len() - 1].station < point.station)
                .map(|track| ((track[track.len() - 1].offset - point.offset).abs(), track))
                .filter(|(distance, _)| *distance <= JOIN)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                Some((_, track)) => track.push(point),
                None => tracks.push(vec![point]),
            }
        }
    }
    let seen = |from: f64, to: f64| {
        sections
            .iter()
            .filter(|s| s.basis == Basis::Surveyed && s.station >= from && s.station <= to)
            .count()
    };
    let mut barriers: Vec<Barrier> = tracks
        .into_iter()
        .filter(|track| {
            let (from, to) = (track[0].station, track[track.len() - 1].station);
            to - from >= 30.0 && 2 * track.len() >= seen(from, to)
        })
        .map(|track| {
            // Each number the median of its five neighbours': what a
            // vehicle beside the barrier added to one section goes.
            let smooth = |n: usize, of: fn(&BarrierPoint) -> f64| {
                median(track[n.saturating_sub(2)..(n + 3).min(track.len())].iter().map(of).collect()).unwrap()
            };
            let points = (0..track.len())
                .map(|n| BarrierPoint {
                    station: track[n].station,
                    offset: smooth(n, |p| p.offset),
                    width: smooth(n, |p| p.width),
                    height: smooth(n, |p| p.height),
                })
                .collect();
            Barrier { points }
        })
        .collect();
    barriers.sort_by(|a, b| a.points[0].offset.total_cmp(&b.points[0].offset));
    barriers
}

/// The lines painted along the roadway, from how strongly the roadway
/// sends the pulse back.
///
/// The returns within 8 cm of the roadway's surface are sorted by
/// offset into cells 5 cm wide, over the whole surveyed deck, and the
/// mean intensity of each cell smoothed over three. A line is a peak
/// that stands at least 2% of the roadway's intensity above the lowest
/// cell within 0.6 m on each side of it: the middle of a lane, where
/// engines drip, stands out by up to 1.4% on the Dumbarton Bridge, and
/// a worn yellow line by as little, so a faint line is not told from a
/// stain and is left out. Its offset is the centre of
/// what stands above that. A line is taken to run parallel to the axis;
/// `spread` says how far it strays from that in each 500 m.
///
/// Whether a line is broken is told by folding: the returns on the
/// line are sorted by their station modulo a period, for every period
/// from 3 to 40 m, and a broken line has a period at which the folded
/// intensities differ far more than at most others.
pub fn markings(locals: &[Local], sections: &[Section], step: f64) -> Vec<Marking> {
    const CELL: f64 = 0.05;
    const REACH: f64 = 0.6;
    let on: Vec<(f64, f64, f64)> = surveyed(locals, sections, step)
        .into_iter()
        .flat_map(|(section, bin)| {
            bin.into_iter()
                .filter(|l| l.class != class::LOW_NOISE && l.class != class::HIGH_NOISE)
                .filter(move |l| above_roadway(section, l).is_some_and(|h| h.abs() < 0.08))
                .map(|l| (l.station, l.offset, l.intensity as f64))
        })
        .collect();
    if on.is_empty() {
        return Vec::new();
    }
    let (low, high) = on.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), r| (lo.min(r.1), hi.max(r.1)));
    let cells = ((high - low) / CELL) as usize + 1;
    // The smoothed profile of a set of returns; a cell needs 20.
    let profile = |returns: &mut dyn Iterator<Item = &(f64, f64, f64)>| -> Vec<Option<f64>> {
        let mut sums = vec![(0.0, 0u32); cells];
        for r in returns {
            let c = &mut sums[(((r.1 - low) / CELL) as usize).min(cells - 1)];
            *c = (c.0 + r.2, c.1 + 1);
        }
        let mean: Vec<Option<f64>> = sums.iter().map(|&(sum, n)| (n >= 20).then(|| sum / n as f64)).collect();
        (0..cells)
            .map(|n| {
                let around: Vec<f64> = mean[n.saturating_sub(1)..(n + 2).min(cells)].iter().flatten().copied().collect();
                (around.len() == 3 || (around.len() == 2 && (n == 0 || n + 1 == cells))).then(|| around.iter().sum::<f64>() / around.len() as f64)
            })
            .collect()
    };
    let whole = profile(&mut on.iter());
    let usual = median(whole.iter().flatten().copied().collect()).unwrap_or(1.0);
    let reach = (REACH / CELL) as usize;
    // The lowest cell within reach on one side, if every cell there has a value.
    let floor = |p: &[Option<f64>], from: usize, to: usize| -> Option<f64> {
        p[from..=to].iter().try_fold(f64::INFINITY, |low, v| v.map(|v| low.min(v)))
    };
    // The centre of what stands above the floor around a peak.
    let centre = |p: &[Option<f64>], n: usize, floor: f64| -> f64 {
        let (mut sum, mut weight) = (0.0, 0.0);
        for m in n.saturating_sub(reach / 2)..=(n + reach / 2).min(cells - 1) {
            let above = (p[m].unwrap_or(floor) - floor).max(0.0);
            sum += above * (low + (m as f64 + 0.5) * CELL);
            weight += above;
        }
        sum / weight
    };
    let mut peaks: Vec<(f64, f64)> = Vec::new();
    for n in reach..cells.saturating_sub(reach) {
        let Some(value) = whole[n] else { continue };
        let (Some(left), Some(right)) = (floor(&whole, n - reach, n - 1), floor(&whole, n + 1, n + reach)) else { continue };
        let highest = whole[n - reach / 2..=n + reach / 2].iter().flatten().all(|&v| v <= value);
        let base = left.max(right);
        if highest && value - base >= 0.02 * usual {
            let offset = centre(&whole, n, base);
            if peaks.last().is_none_or(|&(last, _)| offset - last > REACH / 2.0) {
                peaks.push((offset, (value - base) / base));
            }
        }
    }
    let (first, last) = on.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), r| (lo.min(r.0), hi.max(r.0)));
    peaks
        .into_iter()
        .map(|(offset, contrast)| {
            // Where the peak is in each 500 m of deck.
            let windows = ((last - first) / 500.0).ceil().max(1.0) as usize;
            let strays: Vec<f64> = (0..windows)
                .filter_map(|w| {
                    let (from, to) = (first + w as f64 * 500.0, first + (w + 1) as f64 * 500.0);
                    let p = profile(&mut on.iter().filter(|r| r.0 >= from && r.0 < to));
                    let n = (((offset - low) / CELL) as usize).clamp(reach, cells - 1 - reach);
                    let peak = (n - reach / 2..=n + reach / 2).filter(|&m| p[m].is_some()).max_by(|&a, &b| p[a].unwrap().total_cmp(&p[b].unwrap()))?;
                    let base = floor(&p, peak.saturating_sub(reach), peak)?.max(floor(&p, peak, (peak + reach).min(cells - 1))?);
                    (p[peak]? - base >= 0.005 * usual).then(|| centre(&p, peak, base) - offset)
                })
                .collect();
            let spread = (strays.iter().map(|s| s * s).sum::<f64>() / strays.len().max(1) as f64).sqrt();
            let line: Vec<(f64, f64)> = on.iter().filter(|r| (r.1 - offset).abs() < 0.15).map(|r| (r.0, r.2)).collect();
            Marking { offset, spread, contrast, dashes: dashes(&line) }
        })
        .collect()
}

/// The stripes of a line of returns `(station, intensity)`, if it is
/// broken. For each period the returns are folded into bins half a
/// metre of phase wide; the variance between the bins' means, over
/// what the scatter of single returns would give them, is near 1 for a
/// solid line at any period and for a broken one at the wrong period.
/// A line is broken if that reaches 8 times its median over all periods;
/// the period is the shortest that comes within a tenth of the highest
/// (twice and three times the cycle fold as well). A stripe is where the
/// folded intensity is above half way between its lowest and highest.
/// Stripes shorter than 15% of the cycle or longer than 60% are not a
/// broken line: reflectors set every few metres along a solid line fold
/// as well as stripes do.
fn dashes(line: &[(f64, f64)]) -> Option<Dashes> {
    if line.len() < 500 {
        return None;
    }
    let mean = line.iter().map(|r| r.1).sum::<f64>() / line.len() as f64;
    let scatter = line.iter().map(|r| (r.1 - mean).powi(2)).sum::<f64>() / line.len() as f64;
    let folded = |period: f64, bins: usize| -> Vec<(f64, u32)> {
        let mut sums = vec![(0.0, 0u32); bins];
        for &(station, intensity) in line {
            let c = &mut sums[((station.rem_euclid(period) / period * bins as f64) as usize).min(bins - 1)];
            *c = (c.0 + intensity, c.1 + 1);
        }
        sums
    };
    let statistic = |period: f64| -> f64 {
        let bins = (period / 0.5).round().max(4.0) as usize;
        let chi: f64 = folded(period, bins)
            .iter()
            .filter(|c| c.1 > 0)
            .map(|&(sum, n)| (sum / n as f64 - mean).powi(2) * n as f64 / scatter)
            .sum();
        chi / (bins - 1) as f64
    };
    // Fine enough that a stripe does not slip half a metre over the
    // surveyed length.
    let length = line.iter().map(|r| r.0).fold(f64::NEG_INFINITY, f64::max) - line.iter().map(|r| r.0).fold(f64::INFINITY, f64::min);
    let mut tried = Vec::new();
    let mut period = 3.0;
    while period <= 40.0 {
        tried.push(period);
        period += (0.25 * period / length.max(1.0)).max(0.001);
    }
    // Tens of thousands of periods, each a pass over the line's
    // returns: on every core, each period's statistic its own.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let periods: Vec<(f64, f64)> = std::thread::scope(|scope| {
        let statistic = &statistic;
        let folding: Vec<_> = tried
            .chunks(tried.len().div_ceil(threads).max(1))
            .map(|chunk| scope.spawn(move || chunk.iter().map(|&period| (period, statistic(period))).collect::<Vec<_>>()))
            .collect();
        folding.into_iter().flat_map(|thread| thread.join().expect("a thread of periods")).collect()
    });
    let usual = median(periods.iter().map(|p| p.1).collect())?;
    let highest = periods.iter().map(|p| p.1).fold(0.0, f64::max);
    if highest < 8.0 * usual.max(1.0) {
        return None;
    }
    // The shortest period that folds as well, at its own best.
    let first = periods.iter().position(|p| p.1 >= 0.9 * highest)?;
    let (cycle, _) = periods[first..]
        .iter()
        .take_while(|p| p.0 <= periods[first].0 * 1.05)
        .copied()
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let bins = (cycle / 0.1).round() as usize;
    let means: Vec<f64> = folded(cycle, bins).iter().map(|&(sum, n)| if n > 0 { sum / n as f64 } else { mean }).collect();
    // Smoothed over half a metre, around the cycle.
    let smooth: Vec<f64> = (0..bins).map(|n| (0..5).map(|k| means[(n + bins + k - 2) % bins]).sum::<f64>() / 5.0).collect();
    let (low, high) = smooth.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    let half = (low + high) / 2.0;
    let bright = smooth.iter().filter(|&&v| v > half).count();
    let begins = (0..bins).find(|&n| smooth[n] > half && smooth[(n + bins - 1) % bins] <= half)?;
    let share = bright as f64 / bins as f64;
    (0.15..=0.6).contains(&share).then_some(Dashes {
        cycle,
        stripe: share * cycle,
        phase: begins as f64 / bins as f64 * cycle,
    })
}

/// A mapped way's line as an axis of its own.
fn way_axis(extract: &Extract, id: i64) -> Result<Axis, String> {
    let way = extract.way(id).ok_or(format!("way {id} is not in the extract"))?;
    let line = extract.line(way).ok_or(format!("way {id} has nodes that are not in the extract"))?;
    let points: Vec<geodesy::Geodetic> = line
        .iter()
        .map(|&(lat, lon)| geodesy::Geodetic::from_degrees(lat, lon, 0.0))
        .collect();
    if points.len() < 2 {
        return Err(format!("way {id} has fewer than two nodes"));
    }
    Ok(Axis::new(&points, 0.0))
}

/// The first axis: midway between the mapped carriageways, running the
/// way the first of `ways` does. Ways that share an end node are one
/// carriageway; a carriageway that runs the other way is turned round.
pub fn mapped_axis(extract: &Extract, ways: &[i64], step: f64) -> Result<Axis, String> {
    // Chain the ways into carriageways by their end nodes.
    let mut chains: Vec<Vec<i64>> = Vec::new();
    for &id in ways {
        let way = extract.way(id).ok_or(format!("way {id} is not in the extract"))?;
        chains.push(way.nodes.clone());
    }
    loop {
        let joined = (0..chains.len())
            .flat_map(|a| (0..chains.len()).map(move |b| (a, b)))
            .find(|&(a, b)| a != b && chains[a].last() == chains[b].first());
        let Some((a, b)) = joined else { break };
        let tail = chains[b][1..].to_vec();
        chains[a].extend(tail);
        chains.remove(b);
    }
    let line = |nodes: &[i64]| -> Result<Vec<geodesy::Geodetic>, String> {
        nodes
            .iter()
            .map(|&id| {
                let node = extract.node(id).ok_or(format!("node {id} is not in the extract"))?;
                Ok(geodesy::Geodetic::from_degrees(node.lat, node.lon, 0.0))
            })
            .collect()
    };
    // The carriageway of the first way leads.
    let first = extract.way(ways[0]).map(|w| w.nodes[0]).unwrap_or_default();
    chains.sort_by_key(|chain| !chain.contains(&first));
    let lead = line(&chains[0])?;
    let heading = geodesy::to_ecef(lead[lead.len() - 1]) - geodesy::to_ecef(lead[0]);
    let lines: Vec<Axis> = chains
        .iter()
        .map(|chain| {
            let mut points = line(chain)?;
            if (geodesy::to_ecef(points[points.len() - 1]) - geodesy::to_ecef(points[0])).dot(heading) < 0.0 {
                points.reverse();
            }
            Ok(Axis::new(&points, 0.0))
        })
        .collect::<Result<_, String>>()?;
    Ok(midway(&lines, step))
}

/// A mapped way as the bridge's axis sees it.
pub fn way(extract: &Extract, id: i64, axis: &Axis, length: f64) -> Result<Way, String> {
    let tags = &extract.way(id).ok_or(format!("way {id} is not in the extract"))?.tags;
    let line = way_axis(extract, id)?;
    // A point of the way every 5 m, on the bridge's axis.
    let count = (line.last() / 5.0).ceil().max(1.0) as usize;
    let along: Vec<(f64, f64)> = (0..=count)
        .map(|n| {
            let g = line.position(line.last() * n as f64 / count as f64, 0.0);
            axis.locate(g.lat, g.lon)
        })
        .collect();
    let on: Vec<(f64, f64)> = along.iter().filter(|&&(s, _)| s >= 0.0 && s <= length).copied().collect();
    if on.is_empty() {
        return Err(format!("way {id} is not on the bridge"));
    }
    let forward = along[along.len() - 1].0 >= along[0].0;
    let oneway = match tags.get("oneway").map(String::as_str) {
        Some("yes") | Some("1") | Some("true") => 1,
        Some("-1") | Some("reverse") => -1,
        // A motorway is one-way unless it says otherwise.
        None if tags.get("highway").is_some_and(|h| h == "motorway") => 1,
        _ => 0,
    };
    let stations = along.iter().map(|&(s, _)| s);
    Ok(Way {
        id,
        highway: tags.get("highway").cloned().unwrap_or_default(),
        lanes: tags.get("lanes").and_then(|l| l.parse().ok()),
        direction: if forward { oneway } else { -oneway },
        stations: [stations.clone().fold(f64::INFINITY, f64::min), stations.fold(f64::NEG_INFINITY, f64::max)],
        offset: on.iter().map(|&(_, o)| o).sum::<f64>() / on.len() as f64,
    })
}

/// The axis down the middle of the surveyed deck, a point every `step`
/// with one where the deck begins, `approach` metres of road either
/// end; and the deck's length.
pub fn surveyed_axis(mapped: &Axis, returns: &[Return], step: f64, approach: f64) -> Result<(Axis, f64), String> {
    // Far enough beyond the mapped ends to find the deck's own.
    let search = mapped.extended(approach + 50.0, step);
    let centred = search.shifted(middle(&locals(&search, returns), &search, step)?);
    let (begin, end) = extent(&locals(&centred, returns), &centred)?;
    let before = (approach / step).ceil() * step;
    let axis = centred.resampled(begin - before, end + before, step, -before);
    Ok((axis, end - begin))
}

/// The surface of a level deck seen from above, for the tests: returns
/// a third of a metre apart.
#[cfg(test)]
fn deck_returns(from: f64, to: f64, left: f64, right: f64, height: impl Fn(f64, f64) -> f64) -> Vec<Local> {
    let mut returns = Vec::new();
    let mut station = from;
    while station < to {
        let mut offset = left;
        while offset <= right {
            returns.push(Local { station, offset, height: height(station, offset), class: class::BRIDGE_DECK, intensity: 0 });
            offset += 1.0 / 3.0;
        }
        station += 1.0 / 3.0;
    }
    returns
}

#[cfg(test)]
mod tests {
    use super::*;
    use geodesy::Geodetic;
    use glam::DVec3;

    fn axis() -> Axis {
        let local = geodesy::local(geodesy::to_ecef(Geodetic::from_degrees(37.5, -122.12, 0.0)));
        let points: Vec<Geodetic> = (-10..=110).map(|n| local.offset(DVec3::new(0.0, n as f64 * 5.0, 0.0))).collect();
        Axis::new(&points, -50.0)
    }

    /// A deck 500 m long, 20 m wide and a little off the axis, rising
    /// at 2% to a crest in a hole in the survey from 200 to 300 m, with
    /// a 2% crossfall, a barrier in the middle and a lorry.
    fn survey() -> Vec<Local> {
        let crest = |s: f64| 20.0 + 0.02 * s - 0.00004 * s * s;
        let surface = |s: f64, o: f64| crest(s) - 0.02 * o.abs() + if o.abs() < 0.3 { 0.9 } else { 0.0 };
        let mut returns: Vec<Local> = deck_returns(0.0, 500.0, -10.2, 9.8, surface)
            .into_iter()
            .filter(|l| !(200.0..300.0).contains(&l.station))
            // The lorry: 16 m of one lane with nothing of the deck in it.
            .filter(|l| !((100.0..116.0).contains(&l.station) && (2.0..4.6).contains(&l.offset)))
            .collect();
        // Water beside, and the ground the road runs onto at both ends.
        for l in deck_returns(-50.0, 550.0, -40.0, 40.0, |_, _| 1.0) {
            let on_deck = (0.0..500.0).contains(&l.station);
            if on_deck && (l.offset < -12.0 || l.offset > 12.0) {
                returns.push(Local { class: class::WATER, ..l });
            } else if !on_deck {
                returns.push(Local { class: class::GROUND, height: 20.0, ..l });
            }
        }
        // A footing under the deck at 150 m, and a lamp post at 400 m.
        returns.extend(deck_returns(147.0, 153.0, -11.0, 11.0, |_, _| 3.0).into_iter().map(|l| Local { class: 1, ..l }));
        returns.extend((0..20).map(|n| Local { station: 400.0, offset: 9.0, height: crest(400.0) + 3.5 + n as f64 * 0.4, class: 90, intensity: 0 }));
        returns
    }

    #[test]
    fn a_deck_is_measured_and_its_hole_filled() {
        let returns = survey();
        let axis = axis();
        let (begin, end) = extent(&returns, &axis).unwrap();
        assert!(begin.abs() < 0.4 && (end - 500.0).abs() < 0.4, "{begin} {end}");

        let (sections, unsurveyed) = sections(&returns, &axis, 500.0, 5.0).unwrap();
        assert_eq!(unsurveyed, vec![[200.0, 300.0]]);
        let crest = |s: f64| 20.0 + 0.02 * s - 0.00004 * s * s;
        for section in &sections {
            let s = section.station;
            match section.basis {
                Basis::Ground => assert!((section.height() - 20.0).abs() < 1e-6, "{s}: {}", section.height()),
                Basis::Surveyed => {
                    // The fit sees through the barrier and past the lorry.
                    assert!((section.height() - crest(s)).abs() < 0.01, "{s}: {}", section.height());
                    let [left, right] = section.edges.unwrap();
                    assert!((left + 10.2).abs() < 0.3 && (right - 9.8).abs() < 0.3, "{s}: {left} {right}");
                    let [l, r] = section.crossfall.unwrap();
                    assert!((l + 0.02).abs() < 1e-3 && (r + 0.02).abs() < 1e-3, "{s}: {l} {r}");
                    if (5.0..=495.0).contains(&s) {
                        let beside = section.beside.unwrap();
                        assert!((beside.height - 1.0).abs() < 1e-6 && beside.water == 1.0);
                    }
                }
                // The cubic carries a parabola across exactly. In the
                // middle of the hole the grades from both sides meet
                // 0.1 m above the crest, and the chord is 0.1 m below.
                Basis::Interpolated => {
                    assert!((section.height() - crest(s)).abs() < 0.01, "{s}: {}", section.height());
                    assert!(section.uncertainty > 0.0 && section.uncertainty < 0.11, "{s}: {}", section.uncertainty);
                    if s == 250.0 {
                        assert!((section.uncertainty - 0.1).abs() < 0.01, "{}", section.uncertainty);
                    }
                    assert!((200.0..300.0).contains(&s));
                }
                Basis::Rule => panic!("{s}: the surveyor gives no height by rule"),
            }
        }
        assert_eq!(sections.iter().filter(|s| s.basis == Basis::Interpolated).count(), 19);
        assert_eq!((sections[0].station, sections[sections.len() - 1].station), (-50.0, 550.0));

        let piers = piers(&returns, &sections);
        assert_eq!(piers.len(), 1, "{piers:?}");
        assert!((piers[0].station - 150.0).abs() < 0.5 && (piers[0].height - 3.0).abs() < 1e-6, "{:?}", piers[0]);
        assert!(piers[0].across[0] < -10.5 && piers[0].across[1] > 10.5);

        let poles = poles(&returns, &sections, 90);
        assert_eq!(poles.len(), 1, "{poles:?}");
        assert!((poles[0].station - 400.0).abs() < 1e-6 && (poles[0].above_deck - 11.1).abs() < 0.05, "{:?}", poles[0]);
        assert_eq!((poles[0].foot, poles[0].tip), (Some(9.0), Some(9.0)));

        // The barrier down the middle, and not the lorry.
        let barriers = barriers(&returns, &sections, 5.0);
        assert_eq!(barriers.len(), 1, "{barriers:?}");
        let points = &barriers[0].points;
        assert_eq!(points.len(), 82, "one for each surveyed section");
        for p in points {
            assert!(p.offset.abs() < 0.1 && (p.height - 0.9).abs() < 0.05 && p.width < 0.7, "{p:?}");
        }
    }

    #[test]
    fn painted_lines_are_found_and_their_stripes_measured() {
        // A level deck 400 m long: a solid line at -4 m, a line of 3 m
        // stripes every 12 m at +3.5 m, returns 5 cm apart across and
        // a quarter of a metre along, asphalt at 1000 and paint at 1500
        // with a scatter worked out from where the return is.
        let scatter = |s: f64, o: f64| ((s * 12.9898 + o * 78.233).sin() * 43758.5453).fract() * 100.0;
        let mut returns = Vec::new();
        for i in 0..1600 {
            for j in 0..321 {
                // Nowhere on the edge of a cell.
                let within = 0.3 + 0.4 * ((i as f64 * 7.1 + j as f64 * 3.3).sin() * 1e4).fract().abs();
                let (station, offset) = (i as f64 * 0.25, -8.0 + (j as f64 + within) * 0.05);
                let solid = (offset + 4.0).abs() < 0.08;
                let broken = (offset - 3.5).abs() < 0.08 && (station - 2.0).rem_euclid(12.0) < 3.0;
                let intensity = (if solid || broken { 1500.0 } else { 1000.0 } + scatter(station, offset)) as u16;
                returns.push(Local { station, offset, height: 20.0, class: class::BRIDGE_DECK, intensity });
            }
        }
        let sections: Vec<Section> = (0..=80)
            .map(|n| Section {
                station: n as f64 * 5.0,
                position: geodesy::to_ecef(Geodetic::from_degrees(37.5, -122.0, 20.0)).to_array(),
                edges: Some([-8.0, 8.0]),
                crossfall: Some([0.0, 0.0]),
                beside: None,
                basis: Basis::Surveyed,
                uncertainty: 0.0,
            })
            .collect();
        let lines = markings(&returns, &sections, 5.0);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!((lines[0].offset + 4.0).abs() < 0.03 && lines[0].dashes.is_none() && lines[0].spread < 0.03, "{:?}", lines[0]);
        let dashes = lines[1].dashes.expect("a broken line");
        assert!((lines[1].offset - 3.5).abs() < 0.03, "{:?}", lines[1]);
        assert!((dashes.cycle - 12.0).abs() < 0.03 && (dashes.stripe - 3.0).abs() < 0.4, "{dashes:?}");
        assert!((dashes.phase - 2.0).rem_euclid(12.0).min((2.0 - dashes.phase).rem_euclid(12.0)) < 0.4, "{dashes:?}");
    }

    #[test]
    fn the_middle_of_the_deck_is_found_off_a_mapped_line() {
        let returns = survey();
        let axis = axis();
        let offset = middle(&returns, &axis, 5.0).unwrap();
        for station in [-20.0, 50.0, 108.0, 250.0, 480.0, 540.0] {
            assert!((offset(station) + 0.2).abs() < 0.2, "{station}: {}", offset(station));
        }
    }

    #[test]
    fn a_line_is_fitted_past_what_stands_on_it() {
        let mut points: Vec<(f64, f64, f64)> = (0..400)
            .map(|n| ((n % 20) as f64 / 2.0, (n / 20) as f64 / 4.0))
            .map(|(x, y)| (x, y, 5.0 - 0.02 * x + 0.03 * y))
            .collect();
        points.extend((0..20).map(|n| (3.0 + n as f64 / 10.0, 2.0, 6.5)));
        let [a, b, c] = plane(&points).unwrap();
        assert!((a - 5.0).abs() < 1e-9 && (b + 0.02).abs() < 1e-9 && (c - 0.03).abs() < 1e-9, "{a} {b} {c}");
        assert!(plane(&points[..5]).is_none());
        let (value, slope) = parabola(&[(0.0, 1.0), (1.0, 2.0), (2.0, 5.0), (3.0, 10.0)], 2.0);
        assert!((value - 5.0).abs() < 1e-9 && (slope - 4.0).abs() < 1e-9, "{value} {slope}");
    }
}
