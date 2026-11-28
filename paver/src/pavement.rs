//! An airport's pavement and paint (`landmark::pavement`) cut into the
//! tiles of roads, where the terrain's shader draws it with the roads
//! (`road::tile` has what a tile holds of it, `road::grid` how it is
//! read).
//!
//! An area is put into every tile of a level that comes within the
//! shader's widest margin of it, whole: the shader finds where a pixel
//! is by counting the sides it crosses, and the page works out where
//! a cell's reference is from all of an outline. For each depth of the
//! shader's table the outline is straightened to that depth's
//! tolerance (`road::grid::tolerance`) in the airport's plan, where a
//! metre is a metre, then put on the tile's fine lattice; depths whose
//! outlines come out the same share one version. A hole, or a whole
//! area, smaller than four tolerances square is left out of a version,
//! as is a mark from the depths whose tolerance is more than its longer
//! side. Above the finest level, the deepest depth is left out: a
//! finer tile is drawn before a pixel is small enough to read it.
//!
//! How far out an airport is seen: an area is in the levels whose
//! sample spacing is at most twice its size (the square root of its
//! area), and fades as a road does before the level above it would be
//! drawn instead (`road::rules`); a mark is in the levels whose spacing
//! is at most sixteen times the square root of its area, the share of a pixel that
//! level's smallest pixels can show. Both are in the finest level
//! whatever their size.

use std::collections::HashMap;

use landmark::pavement::{Pavement, kind};
use road::grid::{self, DEEPEST};
use road::tile::{Area, FINE, Mark, Paint, UNITS, Version, spacing, step};
use road::{Surface, simplify};
use terrain::TileId;

use crate::network::Region;

/// What a tile holds of the airports.
#[derive(Default)]
pub struct Cut {
    pub areas: Vec<Area>,
    pub marks: Vec<Mark>,
}

/// The coarsest level at or under `finest` whose sample spacing is at
/// most `most` metres.
fn first_level(most: f64, coarsest: u8, finest: u8) -> u8 {
    (coarsest..=finest).find(|&level| spacing(level) <= most).unwrap_or(finest + 1)
}

/// Fine-lattice coordinates of a point, counted from the antimeridian
/// and the south pole.
fn fine(level: u8, (lat, lon): (f64, f64)) -> [i64; 2] {
    let step = step(level) / FINE as f64;
    [((lon + 180.0) / step).round() as i64, ((lat + 90.0) / step).round() as i64]
}

/// Twice the area of a ring of lattice points, positive anticlockwise.
fn twice_area(ring: &[[i64; 2]]) -> i128 {
    (0..ring.len())
        .map(|n| {
            let (a, b) = (ring[n], ring[(n + 1) % ring.len()]);
            a[0] as i128 * b[1] as i128 - b[0] as i128 * a[1] as i128
        })
        .sum()
}

/// A ring of the plan straightened to `tolerance`, on the fine lattice
/// of a level: None if it is too small to keep, or has turned over.
fn ring(pavement: &Pavement, points: &[[f64; 2]], tolerance: f64, level: u8) -> Option<Vec<[i64; 2]>> {
    if landmark::pavement::twice_area(points).abs() / 2.0 < 16.0 * tolerance * tolerance {
        return None;
    }
    // Closed for the simplification, so that the first corner may go too.
    let closed: Vec<[f64; 2]> = points.iter().chain(points.first()).copied().collect();
    let kept = simplify::keep(&closed, tolerance);
    let mut out: Vec<[i64; 2]> = kept[..kept.len() - 1].iter().map(|&n| fine(level, pavement.geodetic(glam::DVec2::from_array(closed[n])))).collect();
    out.dedup();
    while out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    let sign = landmark::pavement::twice_area(points) > 0.0;
    (out.len() >= 3 && (twice_area(&out) > 0) == sign).then_some(out)
}

/// Every tile of `level` in the region within `margin` lattice steps
/// of the box from `lo` to `hi`, in fine-lattice steps.
fn tiles(level: u8, lo: [i64; 2], hi: [i64; 2], margin: f64, region: &Region) -> Vec<TileId> {
    let side = (UNITS * FINE) as f64;
    let grow = margin * FINE as f64;
    let span = |axis: usize| ((lo[axis] as f64 - grow) / side).floor() as i64..=((hi[axis] as f64 + grow) / side).floor() as i64;
    let mut out = Vec::new();
    for y in span(1) {
        for x in span(0) {
            if x < 0 || y < 0 || x >= (2i64 << level) || y >= (1i64 << level) {
                continue;
            }
            let id = TileId { level, x: x as u32, y: y as u32 };
            if region.has(id) {
                out.push(id);
            }
        }
    }
    out
}

fn bounds<'a>(points: impl Iterator<Item = &'a [i64; 2]>) -> ([i64; 2], [i64; 2]) {
    points.fold(([i64::MAX; 2], [i64::MIN; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]))
}

/// Units of the shader's table to a lattice step.
fn units_per_step() -> f64 {
    grid::SIDE as f64 / UNITS as f64
}

/// The airport's pavement and paint in each tile of `level`. `leaf` is
/// the finest level: everything is in it, however small.
pub fn cut(pavement: &Pavement, level: u8, leaf: u8, region: &Region) -> HashMap<TileId, Cut> {
    let mut out: HashMap<TileId, Cut> = HashMap::new();
    // Above the finest level a finer tile is drawn before a pixel is a
    // quarter of a sample (README, "Roads"): the cells of the deepest
    // depth, for pixels of an eighth, are never read there.
    let deepest = if level < leaf { DEEPEST - 1 } else { DEEPEST };
    let local = |id: TileId, p: [i64; 2]| -> [i32; 2] {
        let corner = [id.x as i64 * (UNITS * FINE) as i64, id.y as i64 * (UNITS * FINE) as i64];
        [(p[0] - corner[0]) as i32, (p[1] - corner[1]) as i32]
    };
    for area in &pavement.areas {
        let min_level = first_level(2.0 * area.area().sqrt(), region.root_level, leaf).min(leaf);
        if level < min_level {
            continue;
        }
        // Finest first; depths that come out the same share a version.
        let mut versions: Vec<(u8, Vec<Vec<[i64; 2]>>)> = Vec::new();
        for depth in (0..=deepest).rev() {
            let tolerance = grid::tolerance(level, depth);
            let rings: Vec<Vec<[i64; 2]>> = match ring(pavement, &area.outline, tolerance, level) {
                Some(outline) => std::iter::once(outline).chain(area.holes.iter().filter_map(|hole| ring(pavement, hole, tolerance, level))).collect(),
                None => Vec::new(),
            };
            match versions.last_mut() {
                Some((coarsest, same)) if *same == rings => *coarsest = depth as u8,
                _ => versions.push((depth as u8, rings)),
            }
        }
        let Some((lo, hi)) = versions.iter().find(|(_, rings)| !rings.is_empty()).map(|(_, rings)| bounds(rings.iter().flatten())) else {
            continue;
        };
        let surface = if area.kind == kind::CONCRETE { Surface::Concrete } else { Surface::Asphalt };
        let margin = grid::margin(0) as f64 / units_per_step();
        for id in tiles(level, lo, hi, margin, region) {
            out.entry(id).or_default().areas.push(Area {
                surface,
                min_level,
                versions: versions
                    .iter()
                    .map(|(coarsest, rings)| Version { coarsest: *coarsest, rings: rings.iter().map(|ring| ring.iter().map(|p| local(id, *p)).collect()).collect() })
                    .collect(),
            });
        }
    }
    for mark in &pavement.marks {
        let longer = mark.longer();
        // Thin taxiway stripes can be many pixels long while covering only a
        // fraction of one pixel in total. Bound their projected coverage.
        let size = (landmark::pavement::twice_area(&mark.corners) / 2.0).sqrt();
        let min_level = first_level(16.0 * size, region.root_level, leaf).min(leaf);
        let Some(coarsest) = (0..=deepest).find(|&depth| grid::tolerance(level, depth) <= longer) else {
            continue;
        };
        if level < min_level {
            continue;
        }
        let corners = mark.corners.map(|c| fine(level, pavement.geodetic(glam::DVec2::from_array(c))));
        if twice_area(&corners) <= 0 {
            // Too thin for the lattice: under a centimetre.
            continue;
        }
        let paint = match mark.kind {
            kind::WHITE => Paint::White,
            kind::YELLOW => Paint::Yellow,
            _ => Paint::Black,
        };
        let (lo, hi) = bounds(corners.iter());
        let margin = grid::margin(coarsest) as f64 / units_per_step();
        for id in tiles(level, lo, hi, margin, region) {
            out.entry(id).or_default().marks.push(Mark { paint, min_level, coarsest: coarsest as u8, corners: corners.map(|p| local(id, p)) });
        }
    }
    out
}
