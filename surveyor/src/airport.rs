//! Measures an airport: `landmark::airport` says what is taken from
//! which source and how good it is; this is how.
//!
//! Everything is worked out in the airport's plan (`landmark::plan`),
//! with the lidar's returns sorted into cells of half a metre.

use std::collections::VecDeque;

use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::airport::{
    self, Airport, Building, FORMAT, Fence, HoldingPosition, LidarSource, Light, Line, MappedRunway, Object, OsmSource, Pavement, Roof, RoofHeights, RoofKind, Runway,
    RunwayEnd, RunwaySection, RunwaySurvey, Sources, Stand, Taxiway, TaxiwayKind, Terrace,
};
use landmark::faa::Facility;
use landmark::osm::{Extract, Kind, Tags, Way};
use landmark::pavement::{Tone, albedo, kind};
use landmark::plan::Plan;
use source::Source;

use crate::grid::Grid;
use crate::measure::median;
use crate::rings::rings_of;
use crate::stacked_roofs::{self, Frame, Scale};

/// The side of the cells the returns are sorted into, m: with twelve
/// returns a square metre, three to a cell.
pub const CELL: f64 = 0.5;

/// How far the traced outlines of the pavement may be from the cells'
/// edges, m: half a cell.
pub const TOLERANCE: f64 = 0.25;

/// How far around the airport's runways and mapped outline is measured, m.
pub const MARGIN: f64 = 80.0;

/// A published position, NAD 83 latitude and longitude in degrees and
/// an elevation in NAVD 88, in WGS 84: the geoid model that the
/// elevation is above gives the height above NAD 83's ellipsoid, and
/// `geodesy` the way from there.
pub fn published(lat: f64, lon: f64, elevation: f64, geoid18: &Source) -> Result<Geodetic, String> {
    let geoid = geoid18.at(lat, lon).ok_or(format!("GEOID18 does not cover {lat}, {lon}"))?;
    Ok(geodesy::nad83_to_wgs84(Geodetic::from_degrees(lat, lon, elevation + geoid)))
}

/// The plan coordinates of a mapped point, taken to be at `height`.
fn mapped(plan: &Plan, lat: f64, lon: f64, height: f64) -> DVec2 {
    plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, height))).truncate()
}

fn way_line(extract: &Extract, plan: &Plan, way: &Way, height: f64) -> Result<Vec<DVec2>, String> {
    let line = extract.line(way).ok_or(format!("way {}: a node is missing", way.id))?;
    Ok(line.into_iter().map(|(lat, lon)| mapped(plan, lat, lon, height)).collect())
}

fn arrays(line: &[DVec2]) -> Vec<[f64; 2]> {
    line.iter().map(|p| p.to_array()).collect()
}

/// A closed way's outline, anticlockwise, the first point not repeated.
fn outline(mut line: Vec<DVec2>) -> Option<Vec<[f64; 2]>> {
    if line.len() < 4 || line.first() != line.last() {
        return None;
    }
    line.pop();
    let mut outline = arrays(&line);
    if airport::area(&outline) < 0.0 {
        outline.reverse();
    }
    Some(outline)
}

/// The runways of the record with both ends placed, in the plan.
fn runways(facility: &Facility, plan: &Plan, geoid18: &Source) -> Result<Vec<Runway>, String> {
    facility
        .runways
        .iter()
        .filter(|runway| runway.ends.len() == 2 && runway.ends.iter().all(|end| end.lat.is_some() && end.lon.is_some()))
        .map(|runway| {
            let end = |end: &landmark::faa::End| -> Result<RunwayEnd, String> {
                let at = published(end.lat.unwrap(), end.lon.unwrap(), end.elevation.unwrap_or(facility.elevation), geoid18)?;
                let position = geodesy::to_ecef(at);
                Ok(RunwayEnd {
                    id: end.id.clone(),
                    position: position.to_array(),
                    xy: plan.of(position).truncate().to_array(),
                    height: at.height,
                    displaced: end.displaced,
                    true_alignment: end.true_alignment,
                    markings: end.markings.clone(),
                    glide_slope_indicator: end.glide_slope_indicator.clone(),
                    glide_angle: end.glide_angle,
                    threshold_crossing_height: end.threshold_crossing_height,
                    end_identifier_lights: end.end_identifier_lights,
                    approach_lights: end.approach_lights.clone(),
                    right_traffic: end.right_traffic,
                })
            };
            Ok(Runway {
                id: runway.id.clone(),
                length: runway.length,
                width: runway.width,
                surface: runway.surface.clone(),
                edge_lights: runway.edge_lights.clone(),
                ends: [end(&runway.ends[0])?, end(&runway.ends[1])?],
                surveyed: None,
                mapped: None,
            })
        })
        .collect()
}

/// A mask over a grid's cells.
#[derive(Clone)]
pub struct Mask {
    pub columns: usize,
    pub rows: usize,
    pub cells: Vec<bool>,
}

/// Fill independent raster rows in place. Each pass has one output
/// image, and every thread reads the same immutable source image.
fn raster<T: Default + Clone + Send>(columns: usize, rows: usize, at: impl Fn(usize, usize) -> T + Sync) -> Vec<T> {
    let mut out = vec![T::default(); columns * rows];
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let lines = rows.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (block, output) in out.chunks_mut(lines * columns).enumerate() {
            let at = &at;
            scope.spawn(move || {
                for (r, row) in output.chunks_mut(columns).enumerate() {
                    for (column, value) in row.iter_mut().enumerate() {
                        *value = at(column, block * lines + r);
                    }
                }
            });
        }
    });
    out
}

impl Mask {
    fn new(grid: &Grid, f: impl Fn(usize, usize) -> bool + Sync) -> Mask {
        let cells = raster(grid.columns, grid.rows, f);
        Mask { columns: grid.columns, rows: grid.rows, cells }
    }

    fn get(&self, column: i64, row: i64) -> bool {
        column >= 0 && row >= 0 && (column as usize) < self.columns && (row as usize) < self.rows && self.cells[row as usize * self.columns + column as usize]
    }

    /// Every cell within `radius` cells of a set one, by rows and then
    /// by columns: a square, which for closing gaps is as good as a disc.
    fn dilated(&self, radius: usize) -> Mask {
        // Scan contiguous rows in both directions. A counter per column
        // in the vertical pass avoids walking the image a column at a time.
        let mut horizontal = self.cells.clone();
        for (source, dest) in self.cells.chunks_exact(self.columns).zip(horizontal.chunks_exact_mut(self.columns)) {
            let mut remaining = 0;
            for (value, out) in source.iter().zip(dest.iter_mut()) {
                if *value { remaining = radius + 1; }
                *out = remaining > 0;
                remaining = remaining.saturating_sub(1);
            }
            remaining = 0;
            for (value, out) in source.iter().zip(dest.iter_mut()).rev() {
                if *value { remaining = radius + 1; }
                *out |= remaining > 0;
                remaining = remaining.saturating_sub(1);
            }
        }
        let mut vertical = horizontal.clone();
        let mut remaining = vec![0; self.columns];
        let visit = |input: &[bool], output: &mut [bool], remaining: &mut [usize]| {
            for ((&value, out), left) in input.iter().zip(output).zip(remaining) {
                if value { *left = radius + 1; }
                *out |= *left > 0;
                *left = left.saturating_sub(1);
            }
        };
        for (input, output) in horizontal.chunks_exact(self.columns).zip(vertical.chunks_exact_mut(self.columns)) {
            visit(input, output, &mut remaining);
        }
        remaining.fill(0);
        for (input, output) in horizontal.chunks_exact(self.columns).zip(vertical.chunks_exact_mut(self.columns)).rev() {
            visit(input, output, &mut remaining);
        }
        Mask { cells: vertical, ..*self }
    }

    /// Each cell as most of it and its eight neighbours are: an edge
    /// that wavers by a cell from row to row is made straight, and a
    /// straight edge stays where it is.
    fn settled(&self) -> Mask {
        let cells = raster(self.columns, self.rows, |column, row| {
            (-1..=1).flat_map(|dr| (-1..=1).map(move |dc| (dc, dr)))
                .filter(|&(dc, dr)| self.get(column as i64 + dc, row as i64 + dr)).count() >= 5
        });
        Mask { cells, ..*self }
    }

    fn inverted(&self) -> Mask {
        Mask { cells: self.cells.iter().map(|c| !c).collect(), ..*self }
    }

    /// With gaps up to `2 * radius` cells wide closed.
    fn closed(&self, radius: usize) -> Mask {
        self.dilated(radius).inverted().dilated(radius).inverted()
    }

    /// The cells joined to `seeds` through set cells, by their sides.
    fn joined(&self, seeds: impl IntoIterator<Item = usize>) -> Mask {
        let mut out = vec![false; self.cells.len()];
        let mut queue: VecDeque<usize> = seeds.into_iter().filter(|&n| self.cells[n]).collect();
        for &n in &queue {
            out[n] = true;
        }
        while let Some(n) = queue.pop_front() {
            let (column, row) = (n % self.columns, n / self.columns);
            let mut visit = |c: usize, r: usize| {
                let m = r * self.columns + c;
                if self.cells[m] && !out[m] {
                    out[m] = true;
                    queue.push_back(m);
                }
            };
            if column > 0 {
                visit(column - 1, row);
            }
            if column + 1 < self.columns {
                visit(column + 1, row);
            }
            if row > 0 {
                visit(column, row - 1);
            }
            if row + 1 < self.rows {
                visit(column, row + 1);
            }
        }
        Mask { cells: out, ..*self }
    }

    /// The groups of set cells joined by their sides.
    fn patches(&self) -> Vec<Vec<usize>> {
        let mut left = self.clone();
        let mut out = Vec::new();
        for start in 0..left.cells.len() {
            if !left.cells[start] {
                continue;
            }
            left.cells[start] = false;
            let mut group = vec![start];
            let mut next = 0;
            while next < group.len() {
                let n = group[next];
                next += 1;
                let (column, row) = (n % self.columns, n / self.columns);
                let beside = [(column > 0, n.wrapping_sub(1)), (column + 1 < self.columns, n + 1), (row > 0, n.wrapping_sub(self.columns)), (row + 1 < self.rows, n + self.columns)];
                for (_, m) in beside.into_iter().filter(|(inside, _)| *inside) {
                    if left.cells[m] {
                        left.cells[m] = false;
                        group.push(m);
                    }
                }
            }
            out.push(group);
        }
        out
    }

    /// The groups of unset cells joined by their sides that do not
    /// reach the mask's edge: holes.
    fn holes(&self) -> Vec<Vec<usize>> {
        let mut seen = self.cells.clone();
        let mut holes = Vec::new();
        for start in 0..seen.len() {
            if seen[start] {
                continue;
            }
            let (mut group, mut open) = (vec![start], false);
            seen[start] = true;
            let mut next = 0;
            while next < group.len() {
                let n = group[next];
                next += 1;
                let (column, row) = (n % self.columns, n / self.columns);
                open |= column == 0 || row == 0 || column + 1 == self.columns || row + 1 == self.rows;
                let mut visit = |m: usize| {
                    if !seen[m] {
                        seen[m] = true;
                        group.push(m);
                    }
                };
                if column > 0 {
                    visit(n - 1);
                }
                if column + 1 < self.columns {
                    visit(n + 1);
                }
                if row > 0 {
                    visit(n - self.columns);
                }
                if row + 1 < self.rows {
                    visit(n + self.columns);
                }
            }
            if !open {
                holes.push(group);
            }
        }
        holes
    }
}

/// How strongly the ground sends the pulse back around each cell: the
/// mean over the cell and its eight neighbours of those with ground
/// returns. Three returns to a cell are too few to tell paint from a
/// bright pebble.
fn smoothed(grid: &Grid) -> Vec<Option<f64>> {
    raster(grid.columns, grid.rows, |column, row| {
            if grid.cells[row * grid.columns + column].ground == 0 { return None; }
            let (mut sum, mut count) = (0.0, 0.0);
            for r in row.saturating_sub(1)..(row + 2).min(grid.rows) {
                for c in column.saturating_sub(1)..(column + 2).min(grid.columns) {
                    let cell = &grid.cells[r * grid.columns + c];
                    if let Some(i) = cell.intensity() {
                        sum += i * cell.ground as f64;
                        count += cell.ground as f64;
                    }
                }
            }
            Some(sum / count)
    })
}

/// The side of the blocks the local limits are worked out for, m, and how
/// far about each its pavement and its ground are looked at.
const LIMIT_BLOCK: f64 = 4.0;
const LIMIT_REACH: f64 = 60.0;

/// How much the airport's own mean counts among the blocks within reach,
/// as a share of them: what a limit rests on where one of the two is not
/// within reach.
const LIMIT_PRIOR: f64 = 0.05;

/// How far from a runway's centreline a limit may be under the airport's own,
/// m: as far as the centreline of the taxiway beside it, 400 ft for a large
/// aircraft (FAA AC 150/5300-13B, appendix G). What is lighter than the
/// strips is ground there. On an apron it may be concrete beside asphalt: at
/// San Francisco the limits took concrete at the gates for grass.
const LIMIT_BESIDE: f64 = 122.0;

/// The intensity that divides pavement from the ground at each block:
/// `SHARE` of the way from what the pavement about it sends back to what the
/// ground about it does. One limit for an airport divides neither: how much
/// comes back changes with the pass the lidar was on, and with how dry and how
/// thick the grass is. At San José one island of dry grass sends back
/// two thirds of what the next does, and one limit cut it into shreds.
///
/// Which blocks are pavement and which are ground is what the limits say,
/// so they are found in turns, from the airport's own (`own`: a runway's
/// pavement and the ground beside it) until few blocks change sides. Paint,
/// far above the ground, counts for neither. Where a limit is above
/// the airport's own, `paved` looks at what is about the cell too.
struct Limits {
    columns: usize,
    rows: usize,
    size: usize,
    limits: Vec<f64>,
}

impl Limits {
    const SHARE: f64 = 0.55;

    fn of(grid: &Grid, intensity: &[Option<f64>], own: [f64; 2], runways: &[Runway]) -> Limits {
        let size = (LIMIT_BLOCK / grid.cell) as usize;
        let (columns, rows) = (grid.columns.div_ceil(size), grid.rows.div_ceil(size));
        let paint = 1.5 * own[1];
        let means: Vec<Option<f64>> = raster(columns, rows, |column, row| {
            let cells = (row * size..((row + 1) * size).min(grid.rows)).flat_map(|r| (column * size..((column + 1) * size).min(grid.columns)).map(move |c| r * grid.columns + c));
            let seen: Vec<f64> = cells.filter_map(|n| intensity[n]).filter(|i| *i < paint).collect();
            (2 * seen.len() >= size * size).then(|| seen.iter().sum::<f64>() / seen.len() as f64)
        });
        let between = |[paved, ground]: [f64; 2]| paved + Self::SHARE * (ground - paved);
        let mut limits = vec![between(own); columns * rows];
        let lines: Vec<Line> = runways.iter().map(|runway| runway.line()).collect();
        let least = raster(columns, rows, |column, row| {
            let (x, y) = grid.middle((column * size + size / 2).min(grid.columns - 1), (row * size + size / 2).min(grid.rows - 1));
            let beside = lines.iter().any(|line| {
                let (station, offset) = line.of(DVec2::new(x, y));
                (0.0..line.length).contains(&station) && offset.abs() < LIMIT_BESIDE
            });
            if beside { 0.0 } else { between(own) }
        });
        let reach = (LIMIT_REACH / LIMIT_BLOCK) as usize;
        let prior = LIMIT_PRIOR * ((2 * reach + 1) * (2 * reach + 1)) as f64;
        for _ in 0..20 {
            // The sums of either side's blocks from the first corner to each.
            let sides = [0, 1].map(|side| {
                let mut sums = vec![[0.0; 2]; (columns + 1) * (rows + 1)];
                for row in 0..rows {
                    let mut line = [0.0; 2];
                    for column in 0..columns {
                        let n = row * columns + column;
                        if let Some(mean) = means[n].filter(|mean| (*mean >= limits[n]) == (side == 1)) {
                            line = [line[0] + mean, line[1] + 1.0];
                        }
                        let below = sums[row * (columns + 1) + column + 1];
                        sums[(row + 1) * (columns + 1) + column + 1] = [line[0] + below[0], line[1] + below[1]];
                    }
                }
                sums
            });
            let next = raster(columns, rows, |column, row| {
                let (west, east) = (column.saturating_sub(reach), (column + reach + 1).min(columns));
                let (south, north) = (row.saturating_sub(reach), (row + reach + 1).min(rows));
                let limit = between([0, 1].map(|side| {
                    let at = |c: usize, r: usize| sides[side][r * (columns + 1) + c];
                    let within = |k: usize| at(east, north)[k] - at(west, north)[k] - at(east, south)[k] + at(west, south)[k];
                    (within(0) + prior * own[side]) / (within(1) + prior)
                }));
                limit.max(least[row * columns + column])
            });
            let changed = (0..next.len()).filter(|&n| means[n].is_some_and(|mean| (mean >= next[n]) != (mean >= limits[n]))).count();
            limits = next;
            if changed * 10_000 < means.len() {
                break;
            }
        }
        Limits { columns, rows, size, limits }
    }

    /// The limit at a cell, between those of the blocks about it.
    fn at(&self, column: usize, row: usize) -> f64 {
        let along = |cell: usize, end: usize| {
            let x = ((cell as f64 + 0.5) / self.size as f64 - 0.5).clamp(0.0, (end - 1) as f64);
            (x as usize, (x as usize + 1).min(end - 1), x.fract())
        };
        let ((west, east, x), (south, north, y)) = (along(column, self.columns), along(row, self.rows));
        let limit = |c: usize, r: usize| self.limits[r * self.columns + c];
        let line = |r: usize| limit(west, r) * (1.0 - x) + limit(east, r) * x;
        line(south) * (1.0 - y) + line(north) * y
    }
}

/// What the lidar says is paved.
pub struct Paved {
    pub mask: Mask,
    /// Ground cells brighter than that, with their neighbours and
    /// alone: a stripe one cell wide shows only in the second.
    pub bright: Mask,
    pub bright_alone: Mask,
    /// How strongly each cell's ground sends the pulse back, with its
    /// neighbours, and the ground beside the runways.
    intensity: Vec<Option<f64>>,
    beside: f64,
}

/// A patch of pavement in the grass, or of grass in the pavement, too
/// small to be one, m².
const CRUMB: f64 = 30.0;

/// The sea: what lies on the right of the mapped coastline
/// (OpenStreetMap, `natural=coastline`: "land on the left side and water on
/// the right"). Along a row, each crossing of the coastline says what is west
/// and what is east of it. A cell between two is sea if both say so, so that
/// a coastline that ends in the extract floods nothing.
///
/// Wet rock and mud send back as little of the pulse as asphalt does, and
/// at low tide the lidar classes them as ground.
fn sea(grid: &Grid, coast: &[Vec<DVec2>]) -> Mask {
    let mut cells = vec![false; grid.cells.len()];
    for (row, line) in cells.chunks_exact_mut(grid.columns).enumerate() {
        let (_, y) = grid.middle(0, row);
        // Where the coastline crosses, and whether the sea is east of it.
        let mut crossings: Vec<(f64, bool)> = coast
            .iter()
            .flat_map(|way| way.windows(2))
            .filter(|s| (s[0].y > y) != (s[1].y > y))
            .map(|s| (s[0].x + (y - s[0].y) / (s[1].y - s[0].y) * (s[1].x - s[0].x), s[1].y > s[0].y))
            .collect();
        if crossings.is_empty() {
            continue;
        }
        crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (column, cell) in line.iter_mut().enumerate() {
            let (x, _) = grid.middle(column, row);
            let next = crossings.partition_point(|c| c.0 <= x);
            *cell = (next == 0 || crossings[next - 1].1) && crossings.get(next).is_none_or(|c| !c.1);
        }
    }
    Mask { columns: grid.columns, rows: grid.rows, cells }
}

/// The mask without holes and patches under `CRUMB`; a hole with a mapped
/// building in it stays.
fn without_crumbs(mask: &Mask, housed: &Mask, cell: f64) -> Mask {
    let least = (CRUMB / (cell * cell)) as usize;
    let mut kept = mask.clone();
    for hole in mask.holes().into_iter().filter(|h| h.len() < least && !h.iter().any(|&n| housed.cells[n])) {
        for n in hole {
            kept.cells[n] = true;
        }
    }
    for patch in kept.patches().into_iter().filter(|p| p.len() < least) {
        for n in patch {
            kept.cells[n] = false;
        }
    }
    kept
}

/// The pavement joined to the runways.
///
/// Asphalt and concrete send back less of a near-infrared pulse than
/// grass does, and the runway says how much less here: the intensity
/// that divides them (`Limits`) is set first between the runway's own, beside its
/// centreline, and that of the ground 15 to 30 m outside its edges,
/// nearer the runway's: bare soil is darker than grass too.
/// Paint, which sends back more, and whatever stands on the pavement
/// leave gaps: gaps narrower than 4 m are closed, and so are holes of
/// less than 400 m² that are mostly without ground returns, where an
/// aircraft was parked. Its edge, which wavers by a cell where the
/// returns are few, is settled by what most of each cell's
/// neighbours are. What is left and joined to a runway is the
/// airport's pavement; where the map has the airport's outline, nothing
/// more than 30 m outside its grounds.
fn paved(grid: &Grid, runways: &[Runway], grounds: Option<&Grounds>, housed: &Mask) -> Result<Paved, String> {
    let intensity = smoothed(grid);
    laps::lap("paving: the intensity smoothed");
    let at = |p: DVec2| grid.index(p.x, p.y).and_then(|n| intensity[n]);
    let (mut asphalt, mut beside) = (Vec::new(), Vec::new());
    for runway in runways {
        let line = runway.line();
        let half = runway.width / 2.0;
        let mut station = 0.1 * line.length;
        while station < 0.9 * line.length {
            for side in [-1.0, 1.0] {
                asphalt.extend([0.25, 0.4, 0.55].iter().filter_map(|share| at(line.at(station, side * share * half))));
                beside.extend([15.0, 20.0, 25.0, 30.0].iter().filter_map(|out| at(line.at(station, side * (half + out)))));
            }
            station += 2.0;
        }
    }
    let (asphalt, beside) = (median(asphalt).ok_or("no lidar on a runway")?, median(beside).ok_or("no lidar beside a runway")?);
    if beside < 1.3 * asphalt {
        return Err(format!("the runway sends back {asphalt:.0} and the ground beside it {beside:.0}: too alike to tell pavement by"));
    }
    let threshold = asphalt + Limits::SHARE * (beside - asphalt);
    let limits = Limits::of(grid, &intensity, [asphalt, beside], runways);
    laps::lap("paving: the limits");

    // The inward test moves at most 30 m. Only edges that can cross
    // that strip of rows can contribute to either even-odd test.
    let boundary = grounds.map(|grounds| grounds.rings().map(|outline| {
        let middle = outline.iter().fold(DVec2::ZERO, |sum, p| sum + DVec2::from_array(*p)) / outline.len() as f64;
        let edges: Vec<_> = outline.iter().copied().zip(outline.iter().copied().cycle().skip(1)).collect();
        let rows: Vec<Vec<_>> = (0..grid.rows).map(|r| {
            let (_, y) = grid.middle(0, r);
            edges.iter().copied().filter(|(a,b)| a[1].min(b[1]) <= y + 30.0 && a[1].max(b[1]) >= y - 30.0).collect()
        }).collect();
        (middle, rows)
    }).collect::<Vec<_>>());
    let allowed = |column: usize, row: usize| {
        boundary.as_ref().is_none_or(|rings| rings.iter().any(|(middle, rows)| {
            if rows[row].is_empty() {
                return false;
            }
            let (x, y) = grid.middle(column, row);
            let p = DVec2::new(x, y);
            let inside = |q: DVec2| rows[row].iter().filter(|(a,b)| {
                (a[1] > q.y) != (b[1] > q.y) && q.x < a[0] + (q.y-a[1]) / (b[1]-a[1]) * (b[0]-a[0])
            }).count() % 2 == 1;
            inside(p) || inside(p + (*middle - p).normalize_or_zero() * 30.0)
        }))
    };
    let bright = Mask::new(grid, |c, r| intensity[r * grid.columns + c].is_some_and(|i| i >= threshold));
    laps::lap("paving: dark and bright");
    let standing = stood_on(grid, housed).dilated((2.0 / grid.cell) as usize);
    let seeds: Vec<usize> = runways
        .iter()
        .flat_map(|runway| {
            let line = runway.line();
            (0..=(line.length / grid.cell) as usize).filter_map(move |n| {
                let p = line.at(n as f64 * grid.cell, 0.0);
                grid.index(p.x, p.y)
            })
        })
        .collect();
    let bright_alone = Mask::new(grid, |c, r| grid.cells[r * grid.columns + c].intensity().is_some_and(|i| i >= threshold));
    let neck = (1.5 / grid.cell) as usize;
    let shaped = |limit: &(dyn Fn(usize, usize) -> f64 + Sync)| {
        let dark = Mask::new(grid, |c, r| intensity[r * grid.columns + c].is_some_and(|i| i < limit(c, r)) && grid.cells[r * grid.columns + c].building == 0 && allowed(c, r));
        let mut mask = dark.closed((2.0 / grid.cell) as usize);
        // Closing must not pave a building.
        for (n, cell) in grid.cells.iter().enumerate() {
            mask.cells[n] &= cell.building == 0;
        }
        // A hole is pavement when it is small, or when something stood on
        // it that is not a mapped building. An aircraft parked on an apron
        // when the lidar flew hides the pavement under it in its own shape:
        // the survey classes it a building (the ASPRS LAS 1.4 classes have
        // none for a vehicle), or, where no pulse came back, the ground is seen
        // in fewer than four cells in ten. The largest, an A380, is 79.8 m
        // across its wings and 72.7 m long, 845 m² of wing (Airbus, "A380
        // Aircraft Characteristics: Airport and Maintenance Planning",
        // section 2), about 1,600 m² with its fuselage and tail seen from
        // above; 2,500 m² with the edge the closing adds. An island of grass
        // is seen from the air, ground in nearly every cell and nothing
        // standing on it, and stays. A mapped building, whose cells
        // `housed` holds, is never filled, and bounds a hole as the
        // pavement does: an aircraft at a pier is its own hole.
        //
        // An aircraft whose hole runs on into pavement the threshold calls
        // bright (a stand's concrete, its paint) is less than half the hole
        // and has ground beside it in most of it: at San Francisco's
        // international gates, a hole of 986 m², 42 % building. Whatever the
        // hole, then, what stood in it, returns classed building that no
        // mapped building holds, with the edge the closing adds, is paved:
        // on an island of grass, the footprint of a shed the map does not
        // have, which is not drawn either.
        let bounded = Mask { cells: mask.cells.iter().zip(&housed.cells).map(|(a, b)| *a || *b).collect(), ..*housed };
        for hole in bounded.holes() {
            let area = hole.len() as f64 * grid.cell * grid.cell;
            let share = |f: &dyn Fn(&crate::grid::Cell) -> bool| hole.iter().filter(|&&n| f(&grid.cells[n])).count() as f64 / hole.len() as f64;
            let stood = share(&|c| c.building > 0) >= 0.5 || share(&|c| c.ground > 0) < 0.4;
            if area < 30.0 || (area < STOOD_ON && stood) {
                for n in hole {
                    mask.cells[n] = true;
                }
            } else {
                for n in hole.into_iter().filter(|&n| standing.cells[n]) {
                    mask.cells[n] = true;
                }
            }
        }
        // What hangs on the pavement by a neck narrower than 3 m is not
        // part of it: a patch of dark soil beside a taxiway's edge. The
        // mask is worn back by a metre and a half, what is still joined to
        // a runway is grown again by as much, and only that is kept.
        let joined = mask.joined(seeds.iter().copied());
        let core = joined.inverted().dilated(neck).inverted().joined(seeds.iter().copied()).dilated(neck);
        let kept = Mask { cells: joined.cells.iter().zip(&core.cells).map(|(a, b)| *a && *b).collect(), ..joined };
        kept.settled().settled()
    };
    let (mut mask, raised) = std::thread::scope(|scope| {
        let raised = scope.spawn(|| shaped(&|c, r| limits.at(c, r)));
        (shaped(&|c, r| limits.at(c, r).min(threshold)), raised.join().expect("the raised limits"))
    });
    laps::lap("paving: shaped");
    // A limit above the airport's own is that of pale concrete or of grass
    // about bare dry soil. Concrete is a part of an apron, with pavement
    // on most of its edge; the grass is not.
    let more = Mask { cells: raised.cells.iter().zip(&mask.cells).map(|(a, b)| *a && !b).collect(), ..mask };
    let mut kept = Vec::new();
    for patch in more.patches() {
        let (mut on, mut off) = (0, 0);
        for &n in &patch {
            let (column, row) = ((n % mask.columns) as i64, (n / mask.columns) as i64);
            for (dc, dr) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (c, r) = (column + dc, row + dr);
                on += mask.get(c, r) as usize;
                off += (!mask.get(c, r) && !more.get(c, r)) as usize;
            }
        }
        if on > off {
            kept.push(patch);
        }
    }
    for n in kept.into_iter().flatten() {
        mask.cells[n] = true;
    }
    laps::lap("paving: the pale concrete");
    Ok(Paved { mask, bright, bright_alone, intensity, beside })
}

/// The side of the tone's cells, m: the page's texel
/// (`landmark_paving::far_field::TEXEL`).
const TONE_CELL: f64 = 2.0;

/// How light the pavement is: how strongly it sends the pulse back, in
/// proportion, so that the runways are as light as the record's surface for
/// them is (`landmark::pavement::albedo`). At San José the pavement's
/// luminance in the USGS's aerial photograph (NAIP) grows with
/// the lidar's intensity from the darkest asphalt to the lightest concrete.
///
/// A cell has the intensity that two fifths of the returns' cells about it are
/// under: a line of paint covers less than half of them. One where nothing
/// is seen, under an aircraft that was parked, has its neighbours'.
fn tone(grid: &Grid, paved: &Paved, runways: &[Runway]) -> Option<Tone> {
    let size = (TONE_CELL / grid.cell).round() as usize;
    let (columns, rows) = (grid.columns.div_ceil(size), grid.rows.div_ceil(size));
    let cells = |column: usize, row: usize, margin: usize| {
        let of = move |at: usize, end: usize| (at * size).saturating_sub(margin)..((at + 1) * size + margin).min(end);
        of(row, grid.rows).flat_map(move |r| of(column, grid.columns).map(move |c| r * grid.columns + c))
    };
    let on = raster(columns, rows, |column, row| cells(column, row, 1).any(|n| paved.mask.cells[n]));
    let mut seen: Vec<Option<f64>> = raster(columns, rows, |column, row| {
        let mut own: Vec<f64> = cells(column, row, 1).filter(|&n| paved.mask.cells[n]).filter_map(|n| grid.cells[n].intensity()).collect();
        own.sort_by(f64::total_cmp);
        own.get(own.len() * 2 / 5).copied().filter(|_| on[row * columns + column])
    });
    // Outwards into what is not seen, a cell a turn.
    loop {
        let next = raster(columns, rows, |column, row| {
            let n = row * columns + column;
            if seen[n].is_some() || !on[n] {
                return seen[n];
            }
            let (near_columns, near_rows) = (column.saturating_sub(1)..(column + 2).min(columns), row.saturating_sub(1)..(row + 2).min(rows));
            let near: Vec<f64> = near_rows.flat_map(|r| near_columns.clone().map(move |c| r * columns + c)).filter_map(|m| seen[m]).collect();
            (!near.is_empty()).then(|| near.iter().sum::<f64>() / near.len() as f64)
        });
        if next == seen {
            break;
        }
        seen = next;
    }
    let scale = median(
        runways
            .iter()
            .filter(|r| paved_surface(&r.surface))
            .flat_map(|runway| {
                let line = runway.line();
                let kind = if runway.surface.starts_with("CONC") { kind::CONCRETE } else { kind::ASPHALT };
                let stations = (0..800).map(move |n| (0.1 + 0.001 * n as f64) * line.length);
                let places = stations.flat_map(move |station| [-0.35, -0.25, 0.25, 0.35].map(|share| line.at(station, share * runway.width)));
                let seen = &seen;
                places.filter_map(move |p| {
                    let (column, row) = (((p.x - grid.west) / TONE_CELL) as usize, ((p.y - grid.south) / TONE_CELL) as usize);
                    seen.get(row * columns + column).copied().flatten().filter(|i| *i > 0.0).map(|i| albedo(kind) / i)
                })
            })
            .collect(),
    )?;
    laps::lap("paving: its tone");
    let rows = seen.chunks(columns).map(|row| row.iter().map(|i| Tone::written(i.map(|i| (i * scale).clamp(TONES[0], TONES[1])))).collect()).collect();
    Some(Tone { west: grid.west, south: grid.south, cell: TONE_CELL, rows })
}

/// The darkest and the lightest pavement, new asphalt and new concrete
/// (American Concrete Pavement Association, "Albedo: A Measure of Pavement
/// Surface Reflectance", R&T Update 3.05, 2002).
const TONES: [f64; 2] = [0.05, 0.40];

/// How far from its line a stand's concrete is looked for, m: the widest
/// span of design group V (FAA AC 150/5300-13B, table 1-2: 214 ft).
const PAD_REACH: f64 = 65.0;

/// The concrete of the mapped stands whose lines leave the pavement: it
/// sends back more than asphalt does, near what grass does. A stand's line
/// is on it, so that the line says how much here: the ground about it, and
/// joined to it, that sends back less than half way from that to the
/// ground beside the runways. None where the two are within a twentieth.
fn pads(grid: &Grid, paved: &Paved, stands: &[Vec<DVec2>], housed: &Mask, standing: &Mask) -> Vec<usize> {
    let gap = (2.0 / grid.cell) as usize;
    stands.iter().flat_map(|line| {
        let along = line.windows(2).flat_map(|w| {
            let steps = (w[0].distance(w[1]) / grid.cell).ceil().max(1.0);
            // Beside its paint, which sends back more than what it is on.
            let beside = 2.0 * (w[1] - w[0]).normalize_or_zero().perp();
            (0..=steps as usize).flat_map(move |k| [beside, -beside].map(|off| w[0].lerp(w[1], k as f64 / steps) + off))
        });
        let bare: Vec<usize> = along.filter_map(|p| grid.index(p.x, p.y)).filter(|&n| !paved.mask.cells[n] && !housed.cells[n]).collect();
        let Some(own) = median(bare.iter().filter_map(|&n| paved.intensity[n]).collect()).filter(|own| *own < 0.95 * paved.beside) else { return Vec::new() };
        let limit = (own + paved.beside) / 2.0;
        // The cells about the line, as a mask of their own.
        let reach = (PAD_REACH / grid.cell) as usize;
        let (columns, rows): (Vec<usize>, Vec<usize>) = bare.iter().map(|&n| (n % grid.columns, n / grid.columns)).unzip();
        let bounds = |at: &[usize], end: usize| {
            let (low, high) = at.iter().fold((usize::MAX, 0), |(low, high), &x| (low.min(x), high.max(x)));
            (low.saturating_sub(reach), (high + reach + 1).min(end))
        };
        let ((west, east), (south, north)) = (bounds(&columns, grid.columns), bounds(&rows, grid.rows));
        let width = east - west;
        let whole = |k: usize| (south + k / width) * grid.columns + west + k % width;
        let cells = (0..width * (north - south)).map(whole);
        let near = Mask {
            columns: width,
            rows: north - south,
            cells: cells.map(|n| !housed.cells[n] && (paved.mask.cells[n] || standing.cells[n] || paved.intensity[n].is_some_and(|i| i < limit))).collect(),
        }.closed(gap);
        let seeds = bare.iter().map(|&n| (n / grid.columns - south) * width + n % grid.columns - west);
        // Not over a neck narrower than two gaps, as the pavement is.
        let core = near.inverted().dilated(gap).inverted().joined(seeds).dilated(gap);
        (0..core.cells.len()).filter(|&k| core.cells[k] && near.cells[k]).map(whole).filter(|&n| !housed.cells[n] && !paved.mask.cells[n]).collect()
    }).collect()
}

/// The largest group of returns classed building that is a parked
/// aircraft, m² (`paved`).
const STOOD_ON: f64 = 2500.0;

/// The cells of what stood on the pavement when the lidar flew: groups
/// of returns classed building that no mapped building holds, as small
/// as an aircraft. A viaduct, a guideway or a building the map lacks is
/// larger, and the ground under it is not known to be paved.
fn stood_on(grid: &Grid, housed: &Mask) -> Mask {
    let unhoused = Mask::new(grid, |c, r| {
        let n = r * grid.columns + c;
        grid.cells[n].building == 0 || housed.cells[n]
    });
    let mut standing = Mask { cells: vec![false; unhoused.cells.len()], ..unhoused };
    for group in unhoused.holes() {
        if (group.len() as f64 * grid.cell * grid.cell) < STOOD_ON {
            for n in group {
                standing.cells[n] = true;
            }
        }
    }
    standing
}

/// The mask's outlines as paved areas: each outer line with the holes
/// inside it.
fn traced(grid: &Grid, mask: &Mask, tolerance: f64) -> Vec<Pavement> {
    let rings: Vec<Vec<[f64; 2]>> = airport::borders(mask.columns, mask.rows, |c, r| mask.get(c, r))
        .into_iter()
        .map(|ring| {
            // The middles of the border's steps: a staircase at 45
            // degrees becomes the straight line it stands for.
            let corner = |&(c, r): &(i64, i64)| DVec2::new(grid.west + c as f64 * grid.cell, grid.south + r as f64 * grid.cell);
            let points: Vec<DVec2> = (0..ring.len()).map(|n| (corner(&ring[n]) + corner(&ring[(n + 1) % ring.len()])) / 2.0).collect();
            arrays(&airport::simplified(&points, tolerance))
        })
        .filter(|ring| ring.len() >= 3)
        .collect();
    let (outer, holes): (Vec<_>, Vec<_>) = rings.into_iter().partition(|ring| airport::area(ring) > 0.0);
    let mut paved: Vec<Pavement> = outer.into_iter().map(|outline| Pavement { outline, holes: Vec::new() }).collect();
    // The largest first, so that a hole goes to the smallest outline
    // that holds it.
    paved.sort_by(|a, b| airport::area(&b.outline).total_cmp(&airport::area(&a.outline)));
    for hole in holes {
        let inside = DVec2::from_array(hole[0]);
        if let Some(owner) = paved.iter_mut().rev().find(|p| airport::inside(&p.outline, inside)) {
            owner.holes.push(hole);
        }
    }
    paved
}

/// How far from `from`, going along `step`, the pavement goes on:
/// to the first metre of the way that is not paved. `None` if it is
/// still paved at `reach`.
fn edge(grid: &Grid, mask: &Mask, from: DVec2, step: DVec2, reach: f64) -> Option<f64> {
    let on = |d: f64| {
        let p = from + step * d;
        grid.index(p.x, p.y).is_some_and(|n| mask.cells[n])
    };
    let fine = grid.cell / 2.0;
    let mut d = 0.0;
    while d <= reach {
        if !on(d) && (1..=(1.0 / fine) as usize).all(|n| !on(d + n as f64 * fine)) {
            return Some(d);
        }
        d += fine;
    }
    None
}

/// Stretches of `flags`, `step` apart from `first`, that are set, as
/// from and to, with gaps shorter than `gap` closed and stretches
/// shorter than `least` left out.
fn stretches(flags: &[bool], first: f64, step: f64, gap: f64, least: f64) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::new();
    for (n, _) in flags.iter().enumerate().filter(|(_, set)| **set) {
        let (from, to) = (first + (n as f64 - 0.5) * step, first + (n as f64 + 0.5) * step);
        match out.last_mut() {
            Some(last) if from - last[1] < gap => last[1] = to,
            _ => out.push([from, to]),
        }
    }
    out.retain(|s| s[1] - s[0] >= least);
    out
}

fn survey(grid: &Grid, paved: &Paved, runway: &Runway) -> Option<RunwaySurvey> {
    let line = runway.line();
    let half = runway.width / 2.0;
    let mask = &paved.mask;
    let on = |station: f64, offset: f64| {
        let p = line.at(station, offset);
        grid.index(p.x, p.y).is_some_and(|n| mask.cells[n])
    };
    // The pavement on the line, outwards from the runway's middle.
    let before = edge(grid, mask, line.at(line.length / 2.0, 0.0), -line.along, line.length / 2.0 + 600.0)?;
    let after = edge(grid, mask, line.at(line.length / 2.0, 0.0), line.along, line.length / 2.0 + 600.0)?;
    let pavement = [line.length / 2.0 - before, line.length / 2.0 + after];
    let step = 5.0;
    let first = (pavement[0] / step).ceil() as i64;
    let last = (pavement[1] / step).floor() as i64;
    let sections: Vec<RunwaySection> = (first..=last)
        .map(|n| {
            let station = n as f64 * step;
            let side = |sign: f64| on(station, 0.0).then(|| edge(grid, mask, line.at(station, 0.0), line.right * sign, 1.5 * half)).flatten().map(|d| sign * d);
            let heights: Vec<f64> = [-1.0, -0.5, 0.0, 0.5, 1.0]
                .iter()
                .flat_map(|&across| [-0.5, 0.0, 0.5].map(|along| line.at(station + along, across)))
                .filter_map(|p| grid.at(p.x, p.y).and_then(|cell| cell.ground_height()))
                .collect();
            RunwaySection { station, left: side(-1.0), right: side(1.0), height: median(heights) }
        })
        .collect();
    let between: Vec<(f64, f64)> = sections.iter().filter(|s| s.station >= 0.0 && s.station <= line.length).filter_map(|s| Some((s.left?, s.right?))).collect();
    let width = median(between.iter().map(|(l, r)| r - l).collect())?;
    let offset = median(between.iter().map(|(l, r)| (l + r) / 2.0).collect())?;

    // Paint: ground brighter than pavement, on pavement.
    let bright = |station: f64, offset: f64| {
        let p = line.at(station, offset);
        grid.index(p.x, p.y).is_some_and(|n| paved.bright.cells[n] && mask.cells[n])
    };
    let fine = grid.cell;
    let count = ((pavement[1] - pavement[0]) / fine) as usize;
    let stations = |n: usize| pavement[0] + n as f64 * fine;
    let on_line: Vec<bool> = (0..count).map(|n| bright(stations(n), 0.0)).collect();
    let across: Vec<bool> = (0..count)
        .map(|n| {
            let offsets: Vec<f64> = (0..).map(|k| -0.8 * half + k as f64 * fine).take_while(|o| *o <= 0.8 * half).collect();
            offsets.iter().filter(|&&o| bright(stations(n), o)).count() as f64 >= 0.8 * offsets.len() as f64
        })
        .collect();
    let edge_paint = {
        let inside: Vec<&RunwaySection> = sections.iter().filter(|s| s.station > 0.05 * line.length && s.station < 0.95 * line.length).collect();
        let painted = |station: f64, edge: f64| {
        (2..=6).any(|n| {
            let p = line.at(station, edge - edge.signum() * n as f64 * 0.25);
            grid.index(p.x, p.y).is_some_and(|n| paved.bright_alone.cells[n] && mask.cells[n])
        })
    };
        let both = inside.iter().filter(|s| s.left.zip(s.right).is_some_and(|(l, r)| painted(s.station, l) && painted(s.station, r))).count();
        both as f64 / inside.len().max(1) as f64
    };
    Some(RunwaySurvey {
        step,
        sections,
        pavement,
        width,
        offset,
        paint: stretches(&on_line, pavement[0], fine, 1.0, 1.5),
        bars: stretches(&across, pavement[0], fine, 1.0, 1.0).iter().map(|s| (s[0] + s[1]) / 2.0).collect(),
        edge_paint,
    })
}

/// The mapped runway whose ends are nearest a published one's, if they
/// are within a tenth of its length.
fn mapped_runway(extract: &Extract, plan: &Plan, height: f64, runway: &Runway) -> Option<MappedRunway> {
    let ends = runway.ends.clone().map(|end| DVec2::from_array(end.xy));
    extract
        .ways
        .iter()
        .filter(|way| way.tags.get("aeroway").is_some_and(|v| v == "runway"))
        .filter_map(|way| {
            let line = way_line(extract, plan, way, height).ok()?;
            let (a, b) = (*line.first()?, *line.last()?);
            let (straight, turned) = (a.distance(ends[0]) + b.distance(ends[1]), a.distance(ends[1]) + b.distance(ends[0]));
            let found = if straight <= turned { [a, b] } else { [b, a] };
            Some((straight.min(turned), way, found))
        })
        .filter(|(off, ..)| *off < 0.2 * runway.length)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, way, found)| MappedRunway {
            way: way.id,
            ends: found.map(|p| p.to_array()),
            width: way.tags.get("width").and_then(|w| w.parse().ok()),
            surface: way.tags.get("surface").cloned(),
        })
}

/// A line's points with others put between them so that none are more
/// than `spacing` apart, each with the unit vector along the line there.
fn sampled(line: &[DVec2], spacing: f64) -> Vec<(DVec2, DVec2)> {
    line.windows(2)
        .flat_map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let pieces = (a.distance(b) / spacing).ceil().max(1.0) as usize;
            (0..pieces).map(move |n| (a.lerp(b, (n as f64 + 0.5) / pieces as f64), (b - a).normalize_or_zero()))
        })
        .collect()
}

fn taxiways(extract: &Extract, plan: &Plan, height: f64, grid: &Grid, mask: &Mask) -> Result<Vec<Taxiway>, String> {
    extract
        .ways
        .iter()
        .filter_map(|way| {
            let kind = match way.tags.get("aeroway").map(String::as_str) {
                Some("taxiway") => TaxiwayKind::Taxiway,
                Some("taxilane") => TaxiwayKind::Taxilane,
                _ => return None,
            };
            Some((way, kind))
        })
        .map(|(way, kind)| {
            let line = way_line(extract, plan, way, height)?;
            let samples = sampled(&line, 5.0);
            let across: Vec<(f64, f64)> = samples
                .iter()
                .filter_map(|&(p, along)| {
                    let right = DVec2::new(along.y, -along.x);
                    Some((edge(grid, mask, p, -right, 30.0)?, edge(grid, mask, p, right, 30.0)?))
                })
                .filter(|(l, r)| l + r > 1.0)
                .collect();
            let bounded = across.len() as f64 >= 0.6 * samples.len() as f64 && !across.is_empty();
            Ok(Taxiway {
                way: way.id,
                kind,
                name: way.tags.get("ref").cloned(),
                line: arrays(&line),
                width: bounded.then(|| median(across.iter().map(|(l, r)| l + r).collect())).flatten(),
                offset: bounded.then(|| median(across.iter().map(|(l, r)| (r - l) / 2.0).collect())).flatten(),
            })
        })
        .collect()
}

/// The rectangle of least area that holds an outline: its middle, the
/// unit vector along its longer side and half its length and width. One
/// of its sides lies along a side of the outline's convex hull, so
/// trying every side of the outline finds it.
fn rectangle(outline: &[[f64; 2]]) -> ([f64; 2], [f64; 2], [f64; 2]) {
    let points: Vec<DVec2> = outline.iter().map(|p| DVec2::from_array(*p)).collect();
    let mut best: Option<(f64, DVec2, DVec2, DVec2)> = None;
    for n in 0..points.len() {
        let along = (points[(n + 1) % points.len()] - points[n]).normalize_or_zero();
        if along == DVec2::ZERO {
            continue;
        }
        let across = DVec2::new(-along.y, along.x);
        let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
        for p in &points {
            let q = DVec2::new(p.dot(along), p.dot(across));
            (lo, hi) = (lo.min(q), hi.max(q));
        }
        let size = hi - lo;
        if best.is_none_or(|(area, ..)| size.x * size.y < area) {
            let middle = (lo + hi) / 2.0;
            let centre = along * middle.x + across * middle.y;
            let (axis, half) = if size.x >= size.y { (along, size / 2.0) } else { (across, DVec2::new(size.y, size.x) / 2.0) };
            best = Some((size.x * size.y, centre, axis, half));
        }
    }
    let (_, centre, axis, half) = best.expect("an outline has sides");
    // One of the two directions, always the same: towards the east, or
    // north.
    let axis = if axis.x < -1e-9 || (axis.x.abs() <= 1e-9 && axis.y < 0.0) { -axis } else { axis };
    (centre.to_array(), axis.to_array(), half.to_array())
}

/// The least-squares fit of `z = sum of c[k] * f[k]` to samples, each
/// the values of the functions and z; and how far the samples are from
/// it, root mean square. By the normal equations, solved by Gauss's
/// elimination: at most three unknowns.
fn fit<const N: usize>(samples: &[([f64; N], f64)]) -> Option<([f64; N], f64)> {
    let mut a = [[0.0; N]; N];
    let mut b = [0.0; N];
    for (f, z) in samples {
        for i in 0..N {
            b[i] += f[i] * z;
            for j in 0..N {
                a[i][j] += f[i] * f[j];
            }
        }
    }
    for i in 0..N {
        let pivot = (i..N).max_by(|&m, &n| a[m][i].abs().total_cmp(&a[n][i].abs()))?;
        if a[pivot][i].abs() < 1e-9 {
            return None;
        }
        a.swap(i, pivot);
        b.swap(i, pivot);
        for row in i + 1..N {
            let factor = a[row][i] / a[i][i];
            for column in i..N {
                a[row][column] -= factor * a[i][column];
            }
            b[row] -= factor * b[i];
        }
    }
    let mut c = [0.0; N];
    for i in (0..N).rev() {
        c[i] = (b[i] - (i + 1..N).map(|j| a[i][j] * c[j]).sum::<f64>()) / a[i][i];
    }
    let squares: f64 = samples.iter().map(|(f, z)| (z - (0..N).map(|k| c[k] * f[k]).sum::<f64>()).powi(2)).sum();
    Some((c, (squares / samples.len() as f64).sqrt()))
}

/// A roof's shape from the cells with building returns inside its
/// outline, in the building's own axes.
fn roof(samples: &[(f64, f64, f64)], half: [f64; 2]) -> Option<Roof> {
    if samples.len() < 12 {
        return None;
    }
    let mut heights: Vec<f64> = samples.iter().map(|s| s.2).collect();
    heights.sort_by(f64::total_cmp);
    let at = |share: f64| heights[((heights.len() - 1) as f64 * share) as usize];
    let returns = samples.len() as u32;
    let (flat, flat_misfit) = fit(&samples.iter().map(|&(_, _, z)| ([1.0], z)).collect::<Vec<_>>())?;
    // Level to a decimetre and a half: flat, whatever else would fit.
    if flat_misfit < 0.15 || at(0.95) - at(0.05) < 0.4 {
        return Some(Roof { kind: RoofKind::Flat, eave: flat[0], top: flat[0], rise: None, misfit: flat_misfit, returns, heights: None });
    }
    let shed = fit(&samples.iter().map(|&(u, v, z)| ([1.0, u, v], z)).collect::<Vec<_>>());
    let gable = fit(&samples.iter().map(|&(_, v, z)| ([1.0, v.abs()], z)).collect::<Vec<_>>());
    let arch = fit(&samples.iter().map(|&(_, v, z)| ([1.0, v * v], z)).collect::<Vec<_>>());
    let mut candidates = Vec::new();
    if let Some((c, misfit)) = shed {
        let slope = DVec2::new(c[1], c[2]);
        let run = slope.x.abs() * half[0] + slope.y.abs() * half[1];
        candidates.push((misfit, Roof { kind: RoofKind::Shed, eave: c[0] - run, top: c[0] + run, rise: Some(slope.normalize_or_zero().to_array()), misfit, returns, heights: None }));
    }
    // A gable and an arch fall away from the ridge.
    if let Some((c, misfit)) = gable.filter(|(c, _)| c[1] < 0.0) {
        candidates.push((misfit, Roof { kind: RoofKind::Gable, eave: c[0] + c[1] * half[1], top: c[0], rise: None, misfit, returns, heights: None }));
    }
    if let Some((c, misfit)) = arch.filter(|(c, _)| c[1] < 0.0) {
        // An arch must beat a gable clearly to be believed.
        candidates.push((misfit / 0.8, Roof { kind: RoofKind::Arched, eave: c[0] + c[1] * half[1] * half[1], top: c[0], rise: None, misfit, returns, heights: None }));
    }
    let best = candidates.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, roof)| roof);
    Some(match best {
        Some(roof) if roof.misfit < 0.5 && roof.misfit < 0.8 * flat_misfit => roof,
        _ => Roof { kind: RoofKind::Other, eave: at(0.1), top: at(0.95), rise: None, misfit: flat_misfit, returns, heights: Some(roof_heights(samples, half)) },
    })
}

/// The side of the squares an irregular roof's heights are given in, m.
const ROOF_CELL: f64 = 2.0;

fn roof_heights(samples: &[(f64, f64, f64)], half: [f64; 2]) -> RoofHeights {
    let columns = (2.0 * half[0] / ROOF_CELL).ceil().max(1.0) as usize;
    let rows = (2.0 * half[1] / ROOF_CELL).ceil().max(1.0) as usize;
    let mut cells: Vec<Vec<f64>> = vec![Vec::new(); columns * rows];
    for &(u, v, z) in samples {
        let (column, row) = (((u + half[0]) / ROOF_CELL) as usize, ((v + half[1]) / ROOF_CELL) as usize);
        if column < columns && row < rows {
            cells[row * columns + column].push(z);
        }
    }
    RoofHeights { cell: ROOF_CELL, columns, rows, heights: cells.into_iter().map(median).collect() }
}

/// The least building whose roofs are told apart, m²: a terminal or a
/// hangar with lean-tos, not a shed.
const TERRACED: f64 = 1000.0;

/// How a large building's roofs are told apart: a step of 1 m is a
/// parapet's, and a roof under 60 m² is a plant room's.
const TERRACES: Scale = Scale { cell: 1.0, step: 0.7, least: 60.0, core: 20.0, tolerance: 1.2 };

/// How far a terrace's corner may be from a mapped wall it stands on, m:
/// a cell inside it, the cell a roof's returns keep clear of a wall, and
/// the tolerance.
const ON_WALL: f64 = 2.5;

/// A terrace's corner on the mapped wall beside it, at a mapped corner if
/// one is as near.
fn on_wall(p: DVec2, walls: &[&[[f64; 2]]]) -> DVec2 {
    let nearest = |points: &mut dyn Iterator<Item = DVec2>| points.min_by(|a, b| a.distance(p).total_cmp(&b.distance(p))).filter(|q| q.distance(p) < ON_WALL);
    let corners = &mut walls.iter().flat_map(|ring| ring.iter().map(|q| DVec2::from_array(*q)));
    let sides = &mut walls.iter().flat_map(|ring| {
        (0..ring.len()).map(|n| {
            let (a, b) = (DVec2::from_array(ring[n]), DVec2::from_array(ring[(n + 1) % ring.len()]));
            a + (b - a) * ((p - a).dot(b - a) / (b - a).length_squared().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0)
        })
    });
    nearest(corners).or_else(|| nearest(sides)).unwrap_or(p)
}

/// The roofs of a building of several, one above another. None if it has
/// one roof: its mapped outline has that one's walls.
fn terraces(samples: &[(f64, f64, f64)], ground: f64, frame: &Frame, walls: &[&[[f64; 2]]]) -> Vec<Terrace> {
    // A return lower than a storey is a jet bridge's foot or a vehicle.
    let points: Vec<DVec3> = samples.iter().filter(|s| s.2 > ground + 2.5).map(|&(u, v, z)| DVec3::new(u, v, z)).collect();
    let roofs = stacked_roofs::measure(&points, ground, &TERRACES);
    if roofs.len() < 2 {
        return Vec::new();
    }
    let ring = |ring: &Vec<DVec2>| {
        let mut ring: Vec<[f64; 2]> = ring.iter().map(|&q| on_wall(frame.at(q), walls).to_array()).collect();
        ring.dedup();
        while ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        ring
    };
    roofs
        .into_iter()
        .map(|t| Terrace {
            rings: t.rings.iter().map(ring).filter(|ring| ring.len() >= 3).collect(),
            bottom: t.bottom,
            // A shallow gable is level half way up from its own eaves: not
            // below the foot of a roof that stands on it.
            top: if t.gable.is_some() { (t.top + t.low) / 2.0 } else { t.top },
        })
        .filter(|t| t.top > t.bottom && !t.rings.is_empty())
        .collect()
}

/// A building as mapped: a closed way, or the largest outline of a
/// multipolygon relation and the courtyards inside it.
struct Footprint<'a> {
    id: i64,
    relation: bool,
    tags: &'a Tags,
    outline: Vec<[f64; 2]>,
    holes: Vec<Vec<[f64; 2]>>,
}

fn footprints<'a>(extract: &'a Extract, plan: &Plan, height: f64) -> Vec<Footprint<'a>> {
    let ways = extract.ways.iter().filter(|way| is_building(&way.tags)).filter_map(|way| {
        Some(Footprint { id: way.id, relation: false, tags: &way.tags, outline: outline(way_line(extract, plan, way, height).ok()?)?, holes: Vec::new() })
    });
    let relations = extract.relations.iter().filter(|r| is_building(&r.tags) && r.tags.get("type").is_some_and(|t| t == "multipolygon")).filter_map(|r| {
        let role = |inner: bool| {
            let ways = r.members.iter().filter(|m| m.kind == Kind::Way && (m.role == "inner") == inner).filter_map(|m| Some(extract.way(m.id)?.nodes.clone())).collect();
            rings_of(ways)
                .into_iter()
                .filter_map(|nodes| outline(way_line(extract, plan, &Way { id: r.id, nodes, tags: Tags::new() }, height).ok()?))
                .collect::<Vec<_>>()
        };
        let largest = role(false).into_iter().max_by(|a, b| airport::area(a).total_cmp(&airport::area(b)))?;
        let holes = role(true).into_iter().filter(|h| airport::inside(&largest, DVec2::from_array(h[0]))).map(|mut h| { h.reverse(); h }).collect();
        Some(Footprint { id: r.id, relation: true, tags: &r.tags, outline: largest, holes })
    });
    ways.chain(relations).collect()
}

fn building(grid: &Grid, footprint: &Footprint, accuracy: Option<[f64; 2]>) -> Building {
    let outline = footprint.outline.clone();
    let (centre, axis, half) = rectangle(&outline);
    let (c, a) = (DVec2::from_array(centre), DVec2::from_array(axis));
    let across = DVec2::new(-a.y, a.x);
    let reach = half[0].hypot(half[1]) + 4.0;
    let mut roof_samples = Vec::new();
    let mut interior = Vec::new();
    let (mut ground, mut built) = (Vec::new(), Vec::new());
    let cells = (reach / grid.cell).ceil() as i64;
    for dr in -cells..=cells {
        for dc in -cells..=cells {
            let p = c + DVec2::new(dc as f64, dr as f64) * grid.cell;
            let Some(n) = grid.index(p.x, p.y) else { continue };
            let cell = &grid.cells[n];
            let (column, row) = (n % grid.columns, n / grid.columns);
            let middle = DVec2::from(grid.middle(column, row));
            let (u, v) = ((middle - c).dot(a), (middle - c).dot(across));
            let outside = (u.abs() - half[0]).max(v.abs() - half[1]);
            if let Some([horizontal, _]) = accuracy && outside < -grid.cell && cell.nonground_count > 0 && airport::inside(&outline, middle) {
                let inset = horizontal + grid.cell / 2_f64.sqrt();
                let clear = outline.iter().zip(outline.iter().cycle().skip(1)).all(|(p, q)| {
                    let start = DVec2::from_array(*p);
                    let side = DVec2::from_array(*q) - start;
                    let along = ((middle - start).dot(side) / side.length_squared().max(f64::MIN_POSITIVE)).clamp(0., 1.);
                    middle.distance(start + side * along) > inset
                });
                if clear { interior.push((u, v, cell.nonground_height().expect("counted above"))); }
            }
            if let Some(height) = cell.roof().filter(|_| accuracy.is_none()) {
                if outside < 3.0 {
                    built.push(middle);
                }
                // Clear of the walls by a cell, so that a return from a
                // wall's face does not count as roof.
                if outside < -grid.cell && airport::inside(&outline, middle) && !footprint.holes.iter().any(|h| airport::inside(h, middle)) {
                    roof_samples.push((u, v, height));
                }
            } else if let Some(height) = cell.ground_height().filter(|_| outside > 0.5 && outside < 3.0) {
                ground.push(height);
            }
        }
    }
    let tag = |key: &str| footprint.tags.get(key).cloned();
    let kind = aeronautical(footprint.tags).map(str::to_string).or_else(|| tag("building")).unwrap_or_else(|| "yes".into());
    // Where the lidar's building is against the mapped one: the middle
    // of its cells against the middle of the outline's area.
    let displacement = |seen: DVec2| {
        let (mut area, mut centroid) = (0.0, DVec2::ZERO);
        for n in 0..outline.len() {
            let (p, q) = (DVec2::from_array(outline[n]), DVec2::from_array(outline[(n + 1) % outline.len()]));
            let cross = p.perp_dot(q);
            area += cross;
            centroid += (p + q) * cross;
        }
        seen - centroid / (3.0 * area)
    };
    let shift = (built.len() >= 12).then(|| displacement(built.iter().sum::<DVec2>() / built.len() as f64).to_array());
    let ground = median(ground);
    let measured = match accuracy {
        None => roof(&roof_samples, half),
        Some([horizontal, vertical]) => {
            let measure = || -> Result<Roof, &'static str> {
                let ground = ground.ok_or("no ground around the footprint")?;
                let shape = roof(&interior, half).ok_or("fewer than 12 interior cells or singular fit")?;
                let mean = interior.iter().map(|(u,v,_)| c + a * *u + across * *v).sum::<DVec2>() / interior.len() as f64;
                if displacement(mean).length() > horizontal { return Err("occupied-cell centroid outside horizontal accuracy"); }
                if shape.kind == RoofKind::Other || shape.misfit > 0.15 { return Err("spread exceeds the simple roof fit"); }
                if shape.eave <= ground + vertical { return Err("roof indistinguishable from ground"); }
                // The fit extrapolates to the eave across the eroded boundary.
                // Bound the vertical uncertainty from that unobserved horizontal span.
                let inset = horizontal + grid.cell / 2_f64.sqrt();
                let slope = (shape.top-shape.eave) / half[0].min(half[1]);
                if slope * inset > vertical { return Err("edge extrapolation exceeds vertical accuracy"); }
                Ok(shape)
            };
            match measure() {
                Ok(shape) => Some(shape),
                Err(reason) => { eprintln!("building {}: roof rejected: {reason}", footprint.id); None }
            }
        }
    };
    let walls: Vec<&[[f64; 2]]> = std::iter::once(&outline).chain(&footprint.holes).map(Vec::as_slice).collect();
    let several = accuracy.is_none() && airport::area(&outline) >= TERRACED && measured.as_ref().is_some_and(|r: &Roof| r.kind == RoofKind::Other);
    let terraces = ground.filter(|_| several).map_or_else(Vec::new, |ground| terraces(&roof_samples, ground, &Frame { origin: c, along: a }, &walls));
    Building {
        way: footprint.id,
        relation: footprint.relation,
        kind,
        name: tag("name"),
        roof: measured,
        unclassified_roof: accuracy.is_some(),
        centre,
        axis,
        half,
        ground,
        shift,
        part_base: tag("building:part").filter(|v| v != "no").map(|_| tag("min_height").and_then(|h| h.trim_end_matches(" m").parse().ok()).unwrap_or(0.)),
        mapped_height: tag("height").and_then(|h| h.trim_end_matches(" m").parse().ok()),
        holes: footprint.holes.clone(),
        terraces,
        outline,
        crown: None,
    }
}

/// How far from a control tower's middle its cab is looked for, m, how
/// high a return of it is, of the tower's height, and how many times as
/// high as wide a tower is that has a cab of its own on a shaft.
const CROWN_REACH: f64 = 20.0;
const CROWN_HEIGHT: f64 = 0.6;
const SLENDER: f64 = 2.0;

/// The cab of a control tower on a shaft: the disc of the highest
/// returns about it, no narrower than the shaft that the map has.
fn crown(grid: &Grid, tower: &Building) -> Option<airport::Crown> {
    if tower.kind != "tower" || tower.part_base.is_some_and(|base| base > 0.0) {
        return None;
    }
    let ground = tower.ground?;
    let height = tower.roof.as_ref().map(|roof| roof.top - ground).into_iter().chain(tower.mapped_height).fold(0.0, f64::max);
    if height < SLENDER * 2.0 * tower.half[0] {
        return None;
    }
    let middle = DVec2::from_array(tower.centre);
    let cells = (CROWN_REACH / grid.cell) as i64;
    let high: Vec<(DVec2, f64)> = (-cells..=cells)
        .flat_map(|r| (-cells..=cells).map(move |c| DVec2::new(c as f64, r as f64)))
        .filter(|offset| offset.length() * grid.cell < CROWN_REACH)
        .filter_map(|offset| {
            let p = middle + offset * grid.cell;
            let cell = grid.at(p.x, p.y).filter(|cell| cell.returns > 0)?;
            Some((p, f64::from(cell.top))).filter(|(_, top)| *top > ground + CROWN_HEIGHT * height)
        })
        .collect();
    let top = median(high.iter().map(|(_, top)| *top).collect())?;
    let radius = (high.len() as f64 * grid.cell * grid.cell / std::f64::consts::PI).sqrt();
    let (centre, radius) = if radius > tower.half[0] { (high.iter().map(|(p, _)| *p).sum::<DVec2>() / high.len() as f64, radius) } else { (middle, tower.half[0]) };
    Some(airport::Crown { centre: centre.to_array(), radius, top })
}

/// How far from the pavement a mapped lighting mast may be to be the
/// apron's, m: a choice.
const MAST_REACH: f64 = 30.0;

/// The ground at a point and the highest return within 2 m of it.
fn standing(grid: &Grid, p: DVec2) -> (Option<f64>, Option<f64>) {
    let (mut ground, mut top) = (Vec::new(), None::<f64>);
    let cells = (3.0 / grid.cell) as i64;
    for dr in -cells..=cells {
        for dc in -cells..=cells {
            let offset = DVec2::new(dc as f64, dr as f64) * grid.cell;
            let Some(cell) = grid.at(p.x + offset.x, p.y + offset.y) else { continue };
            ground.extend(cell.ground_height());
            if offset.length() <= 2.0 && cell.returns > 0 {
                top = Some(top.map_or(cell.top as f64, |t| t.max(cell.top as f64)));
            }
        }
    }
    (median(ground), top)
}

/// Fill cells inside a mapped apron or published taxiway strip. Visit
/// only its bounding rectangle and keep classified buildings clear.
fn fill(grid: &Grid, mask: &mut Mask, points: &[DVec2], margin: f64, contains: impl Fn(DVec2) -> bool) {
    let lo = points.iter().copied().fold(DVec2::splat(f64::INFINITY), DVec2::min) - DVec2::splat(margin);
    let hi = points.iter().copied().fold(DVec2::splat(f64::NEG_INFINITY), DVec2::max) + DVec2::splat(margin);
    for r in ((lo.y - grid.south) / grid.cell).floor() as usize..(((hi.y - grid.south) / grid.cell).ceil() as usize).min(grid.rows) {
        for c in ((lo.x - grid.west) / grid.cell).floor() as usize..(((hi.x - grid.west) / grid.cell).ceil() as usize).min(grid.columns) {
            let i = r * grid.columns + c;
            if grid.cells[i].building == 0 && contains(DVec2::from(grid.middle(c, r))) {
                mask.cells[i] = true;
            }
        }
    }
}

/// Rasterise an apron by the same even-odd crossings as airport::inside,
/// setting the cells `take` accepts.
fn fill_apron(grid: &Grid, mask: &mut Mask, outline: &[[f64; 2]], take: impl Fn(usize) -> bool) {
    let south = outline.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let north = outline.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    let start = ((south - grid.south) / grid.cell).floor() as usize;
    let end = (((north - grid.south) / grid.cell).ceil() as usize).min(grid.rows);
    let mut crossings = Vec::new();
    for row in start..end {
        let (_, y) = grid.middle(0, row);
        crossings.clear();
        for (a, b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
            if (a[1] > y) != (b[1] > y) {
                crossings.push(a[0] + (y-a[1]) / (b[1]-a[1]) * (b[0]-a[0]));
            }
        }
        crossings.sort_unstable_by(f64::total_cmp);
        for span in crossings.chunks_exact(2) {
            let start = ((span[0] - grid.west) / grid.cell).floor() as usize;
            let end = (((span[1] - grid.west) / grid.cell).ceil() as usize).min(grid.columns);
            for column in start..end {
                let (x, _) = grid.middle(column, row);
                let n = row * grid.columns + column;
                if x >= span[0] && x < span[1] && take(n) {
                    mask.cells[n] = true;
                }
            }
        }
    }
}

/// The tags the airport's buildings are made from: a building, or a part
/// of one with its height.
fn is_building(tags: &Tags) -> bool {
    tags.get("building").is_some_and(|v| v != "no") || (tags.get("building:part").is_some_and(|v| v != "no") && tags.contains_key("height"))
}

/// What an airport's building is for by its tags: a terminal, a hangar or
/// a control tower. None for any other.
fn aeronautical(tags: &Tags) -> Option<&'static str> {
    let tag = |key: &str| tags.get(key).map(String::as_str);
    match (tag("aeroway"), tag("building"), tag("man_made")) {
        (Some("hangar"), ..) | (_, Some("hangar"), _) => Some("hangar"),
        (Some("terminal"), ..) | (_, Some("terminal"), _) => Some("terminal"),
        (Some("tower"), ..) | (_, Some("control_tower"), _) | (.., Some("tower")) => Some("tower"),
        _ => None,
    }
}

/// How far from the mapped outline an apron, or a terminal, hangar or
/// control tower, is still the airport's, m: an outline follows a fence or
/// a kerb, which can pass a ramp of tenants by.
const BESIDE: f64 = 300.0;

/// The airport's grounds: its mapped outline, and the mapped aprons that
/// reach out of it.
struct Grounds {
    outline: Vec<[f64; 2]>,
    aprons: Vec<Vec<[f64; 2]>>,
}

impl Grounds {
    fn of(extract: &Extract, facility: &Facility, plan: &Plan, height: f64) -> Result<Option<Grounds>, String> {
        let way = aerodrome(extract, facility).map(|way| way_line(extract, plan, way, height)).transpose()?;
        let Some(outline) = way.and_then(outline) else { return Ok(None) };
        let beyond = |ring: &Vec<[f64; 2]>| ring.iter().any(|p| !airport::inside(&outline, DVec2::from_array(*p))) && ring.iter().any(|p| beside(&outline, *p));
        let aprons = aprons(extract, plan, height).into_iter().filter(beyond).collect();
        Ok(Some(Grounds { outline, aprons }))
    }

    fn rings(&self) -> impl Iterator<Item = &Vec<[f64; 2]>> {
        std::iter::once(&self.outline).chain(&self.aprons)
    }

    fn holds(&self, p: DVec2) -> bool {
        self.rings().any(|ring| airport::inside(ring, p))
    }

    /// Whether a building is the airport's: it stands on the grounds, or on
    /// or against an apron that reaches out of the outline, or its tags say
    /// that an aerodrome needs it and it is beside the outline.
    fn has(&self, footprint: &Footprint) -> bool {
        let points = || footprint.outline.iter().map(|p| DVec2::from_array(*p));
        points().all(|p| self.holds(p))
            || points().any(|p| self.aprons.iter().any(|apron| airport::inside(apron, p) || to_ring(apron, p) < 1.0))
            || (aeronautical(footprint.tags).is_some_and(|kind| kind != "tower" || footprint.tags.contains_key("aeroway") || footprint.tags.contains_key("building"))
                && footprint.outline.iter().any(|p| beside(&self.outline, *p)))
    }
}

/// The distance from a point to the nearest side of a closed outline, m.
fn to_ring(ring: &[[f64; 2]], p: DVec2) -> f64 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(a, b)| {
            let (a, side) = (DVec2::from_array(*a), DVec2::from_array(*b) - DVec2::from_array(*a));
            p.distance(a + side * ((p - a).dot(side) / side.length_squared().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0))
        })
        .fold(f64::INFINITY, f64::min)
}

fn beside(outline: &[[f64; 2]], p: [f64; 2]) -> bool {
    let p = DVec2::from_array(p);
    airport::inside(outline, p) || to_ring(outline, p) < BESIDE
}

/// The mapped aprons, in the plan.
fn aprons(extract: &Extract, plan: &Plan, height: f64) -> Vec<Vec<[f64; 2]>> {
    extract
        .ways
        .iter()
        .filter(|way| way.tags.get("aeroway").is_some_and(|v| v == "apron"))
        .filter_map(|way| outline(way_line(extract, plan, way, height).ok()?))
        .collect()
}

/// What the measuring is given.
pub struct Given<'a> {
    pub facility: Facility,
    pub extract: &'a Extract,
    pub geoid18: &'a Source,
    pub survey: String,
    pub taxiway_width: Option<f64>,
    pub roof_accuracy: Option<[f64; 2]>,
    pub beacon: Option<crate::dof::Obstacle>,
}

/// The plan of an airport and the rectangle of it to measure: the
/// record's runways, the airport's grounds and its buildings, with a margin.
pub fn frame(facility: &Facility, extract: &Extract, geoid18: &Source) -> Result<(Plan, [f64; 4], Geodetic), String> {
    let reference = published(facility.lat, facility.lon, facility.elevation, geoid18)?;
    let plan = Plan::at(reference);
    let mut points: Vec<DVec2> = runways(facility, &plan, geoid18)?.iter().flat_map(|r| r.ends.clone().map(|e| DVec2::from_array(e.xy))).collect();
    if let Some(grounds) = Grounds::of(extract, facility, &plan, reference.height)? {
        let buildings: Vec<_> = footprints(extract, &plan, reference.height).into_iter().filter(|f| grounds.has(f)).map(|f| f.outline).collect();
        points.extend(grounds.rings().chain(&buildings).flatten().map(|p| DVec2::from_array(*p)));
    }
    if points.is_empty() {
        return Err(format!("{}: no runway with both ends placed, and no mapped outline", facility.ident));
    }
    let (lo, hi) = points.iter().fold((DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    Ok((plan, [lo.x - MARGIN, lo.y - MARGIN, hi.x + MARGIN, hi.y + MARGIN], reference))
}

/// The mapped outline of the airport: the `aeroway=aerodrome` way
/// tagged with its identifier.
fn aerodrome<'a>(extract: &'a Extract, facility: &Facility) -> Option<&'a Way> {
    extract.ways.iter().find(|way| {
        way.tags.get("aeroway").is_some_and(|v| v == "aerodrome")
            && (way.tags.get("faa").is_some_and(|v| *v == facility.ident) || way.tags.get("icao") == facility.icao.as_ref())
    })
}

pub fn measure(given: Given, plan: Plan, reference: Geodetic, grid: &Grid, crs: String, returns: u64) -> Result<Airport, String> {
    let Given { facility, extract, geoid18, survey: survey_name, taxiway_width, beacon, roof_accuracy } = given;
    let height = reference.height;
    let grounds = Grounds::of(extract, &facility, &plan, height)?;
    let mut runways = runways(&facility, &plan, geoid18)?;
    // The cells inside a mapped building, which no hole in the
    // pavement under them is filled over.
    let mut housed = Mask { columns: grid.columns, rows: grid.rows, cells: vec![false; grid.cells.len()] };
    let mut footprints = footprints(extract, &plan, height);
    for footprint in &footprints {
        fill_apron(grid, &mut housed, &footprint.outline, |_| true);
    }
    let paved = paved(grid, &runways, grounds.as_ref(), &housed)?;
    laps::lap("classifying the pavement");
    for runway in &mut runways {
        runway.surveyed = survey(grid, &paved, runway);
        runway.mapped = mapped_runway(extract, &plan, height, runway);
    }
    let coast: Vec<Vec<DVec2>> = extract
        .ways
        .iter()
        .filter(|way| way.tags.get("natural").is_some_and(|v| v == "coastline"))
        .map(|way| way_line(extract, &plan, way, height))
        .collect::<Result<_, _>>()?;
    let sea = sea(grid, &coast);
    // The record's runways are paved from end to end and edge to edge,
    // whatever the lidar made of worn or patched asphalt: the survey
    // above is the lidar's alone, the description's pavement is both.
    let mut paved = paved;
    for (cell, sea) in paved.mask.cells.iter_mut().zip(&sea.cells) {
        *cell &= !sea;
    }
    for runway in runways.iter().filter(|r| !matches!(r.surface.as_str(), "TURF" | "DIRT" | "GRAVEL" | "GRVL" | "WATER" | "SAND")) {
        let line = runway.line();
        for row in 0..grid.rows {
            for column in 0..grid.columns {
                let (x, y) = grid.middle(column, row);
                let (station, offset) = line.of(DVec2::new(x, y));
                if station >= 0.0 && station <= line.length && offset.abs() <= runway.width / 2.0 {
                    paved.mask.cells[row * grid.columns + column] = true;
                }
            }
        }
    }
    let within = |p: DVec2| grounds.as_ref().map_or(grid.index(p.x, p.y).is_some(), |grounds| grounds.holds(p));

    let aprons = aprons(extract, &plan, height);
    let mut taxiways = taxiways(extract, &plan, height, grid, &paved.mask)?;
    if let Some(width) = taxiway_width {
        if !width.is_finite() || width <= 0. {
            return Err("expected a positive published taxiway width".into());
        }
        let standing = stood_on(grid, &housed);
        for apron in &aprons {
            fill_apron(grid, &mut paved.mask, apron, |n| grid.cells[n].building == 0 || standing.cells[n]);
        }
        for taxi in taxiways.iter_mut().filter(|t| t.kind == TaxiwayKind::Taxiway) {
            let width = *taxi.width.get_or_insert(width);
            for segment in taxi.line.windows(2) {
                let a = DVec2::from_array(segment[0]);
                let b = DVec2::from_array(segment[1]);
                let d = b - a;
                if d.length_squared() == 0. {
                    continue;
                }
                fill(grid, &mut paved.mask, &[a, b], width / 2., |p| {
                    let nearest = a + d * ((p - a).dot(d) / d.length_squared()).clamp(0., 1.);
                    nearest.distance_squared(p) <= (width / 2.).powi(2)
                });
            }
        }
    }
    let flat = |lat: f64, lon: f64| mapped(&plan, lat, lon, height);
    let around = landmark::stands::Around::of(extract, &flat);
    let mut lead_ins = around.lead_ins(extract, &flat);
    lead_ins.retain(|stand| stand.line.iter().all(|&p| within(p)));
    let stands: Vec<Vec<DVec2>> = lead_ins.iter().map(|stand| stand.line.clone()).collect();
    let pads = pads(grid, &paved, &stands, &housed, &stood_on(grid, &housed));
    eprintln!("the stands' own concrete: {} m²", (pads.len() as f64 * grid.cell * grid.cell).round());
    for n in pads {
        paved.mask.cells[n] = true;
    }
    paved.mask = without_crumbs(&paved.mask, &housed, grid.cell);
    laps::lap("mapped pavement and taxiways");
    let node_xy = |lat: f64, lon: f64| mapped(&plan, lat, lon, height);
    let tagged = |key: &'static str, value: &'static str| extract.nodes.iter().filter(move |n| n.tags.get(key).is_some_and(|v| v == value));
    let nearest_line = |p: DVec2, lines: &mut dyn Iterator<Item = Vec<DVec2>>| -> Option<usize> {
        lines
            .map(|line| line.windows(2).map(|w| {
                let chord = w[1] - w[0];
                let t = ((p - w[0]).dot(chord) / chord.length_squared().max(1e-12)).clamp(0.0, 1.0);
                p.distance(w[0] + chord * t)
            }).fold(f64::INFINITY, f64::min))
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, d)| *d < 150.0)
            .map(|(n, _)| n)
    };
    let holding_positions = tagged("aeroway", "holding_position")
        .map(|node| {
            let xy = node_xy(node.lat, node.lon);
            HoldingPosition {
                node: node.id,
                xy: xy.to_array(),
                taxiway: nearest_line(xy, &mut taxiways.iter().map(|t| t.line.iter().map(|p| DVec2::from_array(*p)).collect())).filter(|&n| {
                    // On it, not merely near it.
                    taxiways[n].line.windows(2).any(|w| {
                        let (a, b) = (DVec2::from_array(w[0]), DVec2::from_array(w[1]));
                        let t = ((xy - a).dot(b - a) / (b - a).length_squared().max(1e-12)).clamp(0.0, 1.0);
                        xy.distance(a.lerp(b, t)) < 2.0
                    })
                }),
                runway: nearest_line(xy, &mut runways.iter().map(|r| r.ends.iter().map(|e| DVec2::from_array(e.xy)).collect())),
            }
        })
        .collect();

    footprints.retain(|f| grounds.as_ref().map_or_else(|| f.outline.iter().all(|p| within(DVec2::from_array(*p))), |grounds| grounds.has(f)));
    // The map has no number for a hangar that it lacks: theirs are negative.
    let shed: Tags = [("building".to_string(), "hangar".to_string())].into_iter().collect();
    let mut lacking = sheds(grid, &housed);
    lacking.retain(|ring| ring.iter().all(|p| within(DVec2::from_array(*p))));
    footprints.extend(lacking.into_iter().zip(1..).map(|(outline, n)| Footprint { id: -n, relation: false, tags: &shed, outline, holes: Vec::new() }));
    let buildings: Vec<Building> = laps::parallel::map(&footprints, |_, footprint| {
        let built = building(grid, footprint, roof_accuracy);
        Building { crown: crown(grid, &built), ..built }
    });
    laps::lap("airport buildings");

    // A beacon or a wind cone may stand just outside the mapped outline.
    let near = |p: DVec2| {
        within(p) || grounds.as_ref().is_some_and(|Grounds { outline, .. }| {
            let middle = outline.iter().fold(DVec2::ZERO, |sum, q| sum + DVec2::from_array(*q)) / outline.len() as f64;
            airport::inside(outline, p + (middle - p).normalize_or_zero() * 150.0)
        })
    };
    let mut objects: Vec<Object> = Vec::new();
    for (kind, key, value) in [("windsock", "aeroway", "windsock"), ("beacon", "man_made", "beacon")] {
        for node in tagged(key, value) {
            let xy = node_xy(node.lat, node.lon);
            if !near(xy) {
                continue;
            }
            let (ground, top) = standing(grid, xy);
            objects.push(Object { kind: kind.into(), xy: Some(xy.to_array()), ground, top, source: format!("OpenStreetMap node {}", node.id) });
        }
    }
    // A mast of floodlights over the apron. One farther from the pavement
    // is for a car park or a road.
    for node in tagged("tower:type", "lighting").filter(|n| !n.tags.contains_key("highway")) {
        let xy = node_xy(node.lat, node.lon);
        let cells = (MAST_REACH / grid.cell) as i64;
        let beside = (-cells..=cells).flat_map(|r| (-cells..=cells).map(move |c| DVec2::new(c as f64, r as f64) * grid.cell)).filter(|d| d.length() <= MAST_REACH)
            .any(|d| grid.index(xy.x + d.x, xy.y + d.y).is_some_and(|n| paved.mask.cells[n]));
        if near(xy) && beside {
            let (ground, top) = standing(grid, xy);
            objects.push(Object { kind: "floodlight".into(), xy: Some(xy.to_array()), ground, top, source: format!("OpenStreetMap node {}", node.id) });
        }
    }
    let record = format!("FAA NASR, cycle {}", facility.cycle);
    let unplaced = |kind: &str| Object { kind: kind.into(), xy: None, ground: None, top: None, source: record.clone() };
    if facility.wind_indicator.is_some() && !objects.iter().any(|o| o.kind == "windsock") {
        objects.push(unplaced("windsock"));
    }
    if let Some(obstacle) = beacon {
        let xy = node_xy(obstacle.lat, obstacle.lon);
        let (ground, top) = standing(grid, xy);
        // A beacon on a roof is above the ground about its building.
        let ground = ground
            .or_else(|| buildings.iter().find(|b| airport::inside(&b.outline, xy)).and_then(|b| b.ground))
            .ok_or("no ground returns at the published beacon position")?;
        // The obstacle's height is above local ground, independent of a
        // vertical datum. A narrow pole can fall between lidar pulses.
        let top = top.filter(|z| (z - ground - obstacle.agl).abs() < 3.).unwrap_or(ground + obstacle.agl);
        objects.retain(|o| o.kind != "beacon");
        objects.push(Object {
            kind: "beacon".into(),
            xy: Some(xy.to_array()),
            ground: Some(ground),
            top: Some(top),
            source: format!(
                "FAA Digital Obstacle File {}, verified tower supporting the charted airport beacon",
                obstacle.number
            ),
        });
    }
    if facility.beacon.is_some() && !objects.iter().any(|o| o.kind == "beacon") {
        objects.push(unplaced("beacon"));
    }
    if facility.segmented_circle {
        objects.push(unplaced("segmented_circle"));
    }

    let mut lights = runway_lights(&runways, &record);
    if let Some(lens) = &facility.beacon {
        let colour = match lens.as_str() {
            "WG" => Some("white-green"),
            "WY" => Some("white-yellow"),
            "WGY" => Some("white-green-yellow"),
            "SWG" => Some("split white-green"),
            "W" => Some("white"),
            "Y" => Some("yellow"),
            "G" => Some("green"),
            _ => None,
        };
        let at = objects.iter().find(|o| o.kind == "beacon").and_then(|o| o.xy);
        let detail = format!("{lens}, {}", facility.beacon_schedule.clone().unwrap_or_default());
        let source = objects.iter().find(|o| o.kind == "beacon" && o.xy.is_some()).map_or(record.clone(), |o| format!("{record}; position: {}", o.source));
        lights.push(light("beacon", None, at, colour, detail, &source));
    }
    if facility.wind_indicator.as_deref() == Some("Y-L") {
        lights.push(light("wind_indicator", None, None, None, "Y-L".into(), &record));
    }

    let mut attribution = vec![extract.attribution.clone()];
    attribution.dedup();
    Ok(Airport {
        format: FORMAT,
        name: facility.name.clone(),
        ident: facility.ident.clone(),
        icao: facility.icao.clone(),
        attribution,
        sources: Sources {
            record: record.clone(),
            osm: Some(OsmSource { snapshot: extract.snapshot.clone() }),
            lidar: Some(LidarSource { survey: survey_name, crs, returns, cell: grid.cell }),
        },
        plan,
        reference: geodesy::to_ecef(reference).to_array(),
        elevation: height,
        pavement: traced(grid, &paved.mask, TOLERANCE),
        tone: tone(grid, &paved, &runways),
        pavement_tolerance: TOLERANCE,
        runways,
        taxiways,
        aprons,
        holding_positions,
        parking_positions: tagged("aeroway", "parking_position").map(|n| node_xy(n.lat, n.lon)).filter(|p| within(*p)).map(|p| p.to_array()).collect(),
        stands: lead_ins.into_iter().map(|stand| Stand {
            way: stand.way,
            name: stand.name,
            ground: [stand.line[0], stand.line[stand.line.len() - 1]].map(|p| standing(grid, p).0),
            line: arrays(&stand.line),
        }).collect(),
        jet_bridges: around.bridges.iter().filter(|(_, line)| line.iter().all(|&p| within(p))).map(|(_, line)| arrays(line)).collect(),
        buildings,
        objects,
        fences: extract
            .ways
            .iter()
            .filter(|way| way.tags.get("barrier").is_some_and(|v| v == "fence"))
            .filter_map(|way| Some((way.id, way_line(extract, &plan, way, height).ok()?)))
            .filter(|(_, line)| line.iter().any(|p| within(*p)))
            .map(|(way, line)| Fence { way, line: arrays(&line) })
            .collect(),
        lights,
        boundary: grounds.map(|grounds| grounds.outline),
        faa: facility,
    })
}

/// A light the record names, placed or not.
fn light(kind: &str, runway: Option<&str>, xy: Option<[f64; 2]>, colour: Option<&str>, detail: String, source: &str) -> Light {
    Light { kind: kind.into(), runway: runway.map(str::to_string), xy, colour: colour.map(str::to_string), detail, source: source.to_string() }
}

/// The lights the record names on its runways: edge lights, end
/// identifier lights, glide slope indicators and approach lights,
/// unplaced; the rules place them (`landmark::aerodrome`).
fn runway_lights(runways: &[Runway], record: &str) -> Vec<Light> {
    let mut lights = Vec::new();
    for runway in runways {
        if let Some(code) = &runway.edge_lights {
            lights.push(light("runway_edge", Some(&runway.id), None, None, code.clone(), record));
        }
        for end in &runway.ends {
            if end.end_identifier_lights {
                lights.push(light("runway_end_identifier", Some(&end.id), None, None, "RWY_END_LGTS_FLAG Y".into(), record));
            }
            if let Some(code) = &end.glide_slope_indicator {
                let detail = format!(
                    "{code}, {} degrees, threshold crossing height {} m",
                    end.glide_angle.map_or("unknown".into(), |a| a.to_string()),
                    end.threshold_crossing_height.map_or("unknown".into(), |h| format!("{h:.2}"))
                );
                lights.push(light("glide_slope_indicator", Some(&end.id), None, None, detail, record));
            }
            if let Some(code) = &end.approach_lights {
                lights.push(light("approach", Some(&end.id), None, None, code.clone(), record));
            }
        }
    }
    lights
}

/// The small hangars that the map lacks, m² and m: larger than a lorry's box
/// (14 m by 2.6 m), smaller than `STOOD_ON`, and with nine tenths of the
/// returns of the roof within `LEVEL_ROOF`, which an aircraft has not.
/// Trailers side by side and the beam of a people mover are also such groups.
/// Small hangars differ from them: they are a set of one model. Thus a group
/// counts if `ALIKE` others within `SET_REACH` have its area and its height.
const LEAST_SHED: f64 = 50.0;
const SHED_HEIGHT: [f64; 2] = [2.5, 15.0];
const LEVEL_ROOF: f64 = 1.5;
const ALIKE: usize = 4;
const SET_REACH: f64 = 100.0;
const SAME_AREA: f64 = 0.15;
const SAME_HEIGHT: f64 = 0.25;

/// The outlines of the small hangars in the lidar that no mapped building has.
fn sheds(grid: &Grid, housed: &Mask) -> Vec<Vec<[f64; 2]>> {
    let unhoused = Mask::new(grid, |c, r| {
        let n = r * grid.columns + c;
        grid.cells[n].building == 0 || housed.cells[n]
    });
    let area = |cells: usize| cells as f64 * grid.cell * grid.cell;
    let found: Vec<(Vec<[f64; 2]>, DVec2, f64, f64)> = unhoused.holes().into_iter().filter(|group| (LEAST_SHED..STOOD_ON).contains(&area(group.len()))).filter_map(|group| {
        let mut roof: Vec<f64> = group.iter().filter_map(|&n| grid.cells[n].roof()).collect();
        roof.sort_by(f64::total_cmp);
        let share = |f: f64| roof[((roof.len() - 1) as f64 * f) as usize];
        if share(0.95) - share(0.05) > LEVEL_ROOF {
            return None;
        }
        // The ground within 3 m.
        let reach = (3.0 / grid.cell) as usize;
        let (columns, rows): (Vec<usize>, Vec<usize>) = group.iter().map(|&n| (n % grid.columns, n / grid.columns)).unzip();
        let bounds = |at: &[usize], end: usize| (at.iter().min().expect("a group has cells").saturating_sub(reach), (at.iter().max().expect("a group has cells") + reach + 1).min(end));
        let ((west, east), (south, north)) = (bounds(&columns, grid.columns), bounds(&rows, grid.rows));
        let ground = median((south..north).flat_map(|r| (west..east).map(move |c| r * grid.columns + c)).filter_map(|n| grid.cells[n].ground_height()).collect())?;
        let height = share(0.5) - ground;
        if !(SHED_HEIGHT[0]..SHED_HEIGHT[1]).contains(&height) {
            return None;
        }
        let of: std::collections::HashSet<usize> = group.iter().copied().collect();
        let has = |c: i64, r: i64| of.contains(&((r + south as i64) as usize * grid.columns + (c + west as i64) as usize));
        let borders = airport::borders(east - west, north - south, has);
        let corner = |&(c, r): &(i64, i64)| DVec2::new(grid.west + (c + west as i64) as f64 * grid.cell, grid.south + (r + south as i64) as f64 * grid.cell);
        let outline = borders.into_iter().map(|ring| {
            let points: Vec<DVec2> = (0..ring.len()).map(|n| (corner(&ring[n]) + corner(&ring[(n + 1) % ring.len()])) / 2.0).collect();
            arrays(&airport::simplified(&points, 2.0 * grid.cell))
        }).filter(|ring| ring.len() >= 3).max_by(|a, b| airport::area(a).total_cmp(&airport::area(b)))?;
        let first = corner(&((columns[0] - west) as i64, (rows[0] - south) as i64));
        Some((outline, first, area(group.len()), height))
    }).collect();
    let alike = |a: &(Vec<[f64; 2]>, DVec2, f64, f64)| found.iter().filter(|b| a.1.distance(b.1) < SET_REACH && (a.2 - b.2).abs() < SAME_AREA * a.2 && (a.3 - b.3).abs() < SAME_HEIGHT).count() > ALIKE;
    found.iter().filter(|a| alike(a)).map(|a| a.0.clone()).collect()
}

/// Whether a record's surface code is pavement: asphalt or concrete,
/// alone or as part of a mixed runway's code (`ASPH-TURF`), and none of
/// turf, dirt, gravel, sand or water.
pub fn paved_surface(code: &str) -> bool {
    let parts: Vec<&str> = code.split('-').collect();
    parts.iter().any(|p| matches!(*p, "ASPH" | "CONC" | "PEM")) && !parts.iter().any(|p| matches!(*p, "TURF" | "DIRT" | "GRAVEL" | "GRVL" | "WATER" | "SAND"))
}

/// An airport from its record alone, where there is no survey of it:
/// its runways as published; as its pavement, the rectangle of each
/// paved runway's ends and published width; the lights the record names
/// on its runways, which the rules place. No map and no lidar: nothing
/// else of the airport, and nothing the record does not say.
pub fn from_record(facility: Facility, geoid18: &Source) -> Result<Airport, String> {
    let reference = published(facility.lat, facility.lon, facility.elevation, geoid18)?;
    let plan = Plan::at(reference);
    let runways = runways(&facility, &plan, geoid18)?;
    let pavement: Vec<Pavement> = runways
        .iter()
        .filter(|r| paved_surface(&r.surface))
        .map(|r| {
            let line = r.line();
            let half = r.width / 2.0;
            // Anticlockwise seen from above: along the right edge, back
            // along the left.
            let corners = [(0.0, half), (line.length, half), (line.length, -half), (0.0, -half)].map(|(station, offset)| line.at(station, offset).to_array());
            let mut outline = corners.to_vec();
            if airport::area(&outline) < 0.0 {
                outline.reverse();
            }
            Pavement { outline, holes: Vec::new() }
        })
        .collect();
    if pavement.is_empty() {
        return Err(format!("{}: no paved runway with both ends placed", facility.ident));
    }
    let record = format!("FAA NASR, cycle {}", facility.cycle);
    Ok(Airport {
        format: airport::FORMAT,
        name: facility.name.clone(),
        ident: facility.ident.clone(),
        icao: facility.icao.clone(),
        attribution: Vec::new(),
        sources: Sources { record: record.clone(), osm: None, lidar: None },
        plan,
        reference: geodesy::to_ecef(reference).to_array(),
        elevation: reference.height,
        pavement,
        pavement_tolerance: 0.0,
        tone: None,
        lights: runway_lights(&runways, &record),
        runways,
        taxiways: Vec::new(),
        aprons: Vec::new(),
        holding_positions: Vec::new(),
        parking_positions: Vec::new(),
        stands: Vec::new(),
        jet_bridges: Vec::new(),
        buildings: Vec::new(),
        objects: Vec::new(),
        fences: Vec::new(),
        boundary: None,
        faa: facility,
    })
}

/// A runway's line, for whoever measures along it.
#[allow(dead_code)]
pub fn line(runway: &Runway) -> Line {
    runway.line()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(rows: &[&str]) -> Mask {
        // The first string is the northernmost row.
        let cells = rows.iter().rev().flat_map(|row| row.chars().map(|c| c == '#')).collect();
        Mask { columns: rows[0].len(), rows: rows.len(), cells }
    }

    fn borders(mask: &Mask) -> Vec<Vec<(i64, i64)>> {
        airport::borders(mask.columns, mask.rows, |c, r| mask.get(c, r))
    }

    #[test]
    fn borders_run_round_the_set_cells_and_their_holes() {
        let rings = borders(&mask(&["#####", "#.###", "#####", ".....", "..#.."]));
        let area = |ring: &Vec<(i64, i64)>| airport::area(&ring.iter().map(|&(c, r)| [c as f64, r as f64]).collect::<Vec<_>>());
        let mut areas: Vec<f64> = rings.iter().map(area).collect();
        areas.sort_by(f64::total_cmp);
        assert_eq!(areas, [-1.0, 1.0, 15.0]);
        // Two cells that touch by a corner are two outlines.
        assert_eq!(borders(&mask(&["#.", ".#"])).len(), 2);
    }

    #[test]
    fn a_staircase_becomes_a_line() {
        // A diagonal edge as cells have it, 20 steps of half a metre.
        let mut ring: Vec<DVec2> = (0..20).flat_map(|n| [DVec2::new(n as f64, n as f64), DVec2::new(n as f64 + 1.0, n as f64)]).map(|p| p * 0.5).collect();
        ring.extend([DVec2::new(10.0, 10.0), DVec2::new(10.0, -5.0), DVec2::new(0.0, -5.0)]);
        let simple = airport::simplified(&ring, 0.36);
        assert!(simple.len() <= 6, "{simple:?}");
        let before = airport::area(&arrays(&ring));
        assert!((airport::area(&arrays(&simple)) - before).abs() < 4.0);
    }

    #[test]
    fn closing_fills_gaps_and_keeps_edges() {
        let closed = mask(&["#######", "#######", ".......", "#######", "#######"]).closed(1);
        assert!(closed.cells.iter().all(|c| *c));
        let apart = mask(&["#######", ".......", ".......", ".......", "#######"]).closed(1);
        assert_eq!(apart.cells.iter().filter(|c| **c).count(), 14);
        let holed = mask(&["#####", "#...#", "#.#.#", "#...#", "#####"]);
        assert_eq!(holed.holes().len(), 1);
        assert_eq!(holed.joined([0]).cells.iter().filter(|c| **c).count(), 16);
    }

    #[test]
    fn roofs_are_told_apart() {
        let cells = |f: &dyn Fn(f64, f64) -> f64| -> Vec<(f64, f64, f64)> {
            (-20..=20).flat_map(|u| (-8..=8).map(move |v| (u as f64 * 0.5, v as f64 * 0.5))).map(|(u, v)| (u, v, f(u, v))).collect()
        };
        let half = [10.0, 4.0];
        let kind = |f: &dyn Fn(f64, f64) -> f64| roof(&cells(f), half).unwrap();
        assert_eq!(kind(&|_, _| 5.0).kind, RoofKind::Flat);
        let gable = kind(&|_, v| 6.0 - 0.3 * v.abs());
        assert_eq!(gable.kind, RoofKind::Gable);
        assert!((gable.top - 6.0).abs() < 1e-6 && (gable.eave - 4.8).abs() < 1e-6);
        let shed = kind(&|_, v| 5.0 + 0.2 * v);
        assert_eq!(shed.kind, RoofKind::Shed);
        assert!((shed.eave - 4.2).abs() < 1e-6 && (shed.top - 5.8).abs() < 1e-6 && shed.rise.unwrap()[1] > 0.99);
        assert_eq!(kind(&|_, v| 6.0 - 0.1 * v * v).kind, RoofKind::Arched);
        assert_eq!(kind(&|u, v| if (u * 0.7 + v).sin() > 0.0 { 9.0 } else { 3.0 }).kind, RoofKind::Other);
    }

    #[test]
    fn the_rectangle_lies_along_the_outline() {
        // 20 by 6, turned 30 degrees.
        let (sin, cos) = 30f64.to_radians().sin_cos();
        let turn = |x: f64, y: f64| [100.0 + x * cos - y * sin, 50.0 + x * sin + y * cos];
        let (centre, axis, half) = rectangle(&[turn(-10.0, -3.0), turn(10.0, -3.0), turn(10.0, 3.0), turn(-10.0, 3.0)]);
        assert!((centre[0] - 100.0).abs() < 1e-9 && (centre[1] - 50.0).abs() < 1e-9);
        assert!((axis[0] - cos).abs() < 1e-9 && (axis[1] - sin).abs() < 1e-9);
        assert!((half[0] - 10.0).abs() < 1e-9 && (half[1] - 3.0).abs() < 1e-9);
    }
}

/// How far outside its pavement an airport's carve is blended back into
/// the terrain, m: three samples of the finest terrain, so that the
/// pavement's edge, whose own sample may fall either side of it, is on
/// the lidar's ground.
const CARVE_SHOULDER: f64 = 30.0;

/// How far the carved ground on a runway may be from the lidar's, m, and
/// its rise over 10 m from the lidar's rise: what the wheels are held to
/// (`carve_test`).
const PROFILE: f64 = 0.10;
const STEP: f64 = 0.07;

/// The finest level a carve goes to: samples 1.9 m apart at 37°.
const FINEST_CARVE: u8 = 15;

/// The airport's carve at the coarsest level, from the set's `leaf` to
/// `FINEST_CARVE`, on which each runway has the lidar's profile. A flat
/// runway needs no finer ground than the country about it. A narrow one on
/// a bank does: Palo Alto's, 21.3 m wide, is under three samples of the
/// Bay Area's finest level, and the bank's aliasing is under the wheels.
/// A finer level is finer for the whole airport, its pavement included.
pub fn fitting_carve(airport: &Airport, grid: &Grid, leaf: u8, source: &str) -> terrain::Carve {
    let leaf = leaf.min(FINEST_CARVE);
    let mut carved = carve(airport, grid, leaf, source);
    while carved.level < FINEST_CARVE && !follows(airport, grid, &carved) {
        carved = carve(airport, grid, carved.level + 1, source);
    }
    carved
}

/// Whether the carved ground has the lidar's profile along each runway's
/// centreline: at the sections of its survey, or, on a runway with none,
/// at the lidar's cells each 5 m.
fn follows(airport: &Airport, grid: &Grid, carve: &terrain::Carve) -> bool {
    airport.runways.iter().fold(true, |all, runway| {
        let line = runway.line();
        let lidar: Vec<(f64, f64)> = match &runway.surveyed {
            Some(survey) => survey.sections.iter().filter(|s| (0.0..=line.length).contains(&s.station)).filter_map(|s| Some((s.station, s.height?))).collect(),
            None => (0..=(line.length / 5.0) as usize).map(|n| n as f64 * 5.0).filter_map(|s| Some((s, about(grid, line.at(s, 0.0))?))).collect(),
        };
        let errors: Vec<f64> = lidar
            .iter()
            .filter_map(|&(station, height)| {
                let at = geodesy::from_ecef(airport.plan.on_ellipsoid(line.at(station, 0.0), 0.0));
                let carved = carve.areas.iter().find_map(|area| drawn(&area.surface, at.lat.to_degrees(), at.lon.to_degrees()))?;
                Some(carved - height)
            })
            .collect();
        let worst = errors.iter().fold(0.0f64, |worst, e| worst.max(e.abs()));
        let step = errors.windows(3).fold(0.0f64, |step, w| step.max((w[2] - w[0]).abs()));
        eprintln!("{} at level {}: within {worst:.3} m of the lidar, its rise over 10 m within {step:.3} m", runway.id, carve.level);
        all && worst <= PROFILE && step <= STEP
    })
}

/// The height of a carve's grid on the triangles its terrain is drawn
/// with (`terrain::Surface::height`), if it has the triangle's corners.
fn drawn(surface: &terrain::CarveSurface, lat: f64, lon: f64) -> Option<f64> {
    let terrain::CarveSurface::Grid { south, west, step, columns, rows, heights } = surface else { return surface.height(lat, lon) };
    let (u, v) = ((lon - west) / step[1], (lat - south) / step[0]);
    let node = |c: usize, r: usize| (c < *columns && r < *rows).then(|| heights[r * columns + c]).flatten().map(|mm| f64::from(mm) / 1000.0);
    if u < 0.0 || v < 0.0 {
        return None;
    }
    let (c, r) = (u as usize, v as usize);
    let (fu, fv) = (u.fract(), v.fract());
    let (sw, ne) = (node(c, r)?, node(c + 1, r + 1)?);
    if fu >= fv {
        let se = node(c + 1, r)?;
        Some(sw + fu * (se - sw) + fv * (ne - se))
    } else {
        let nw = node(c, r + 1)?;
        Some(sw + fv * (nw - sw) + fu * (ne - nw))
    }
}

/// The mean ground of the cells about a point.
fn about(grid: &Grid, p: DVec2) -> Option<f64> {
    let near = |k: i32| f64::from(k) * grid.cell;
    let ground: Vec<f64> = (-1..=1).flat_map(|r| (-1..=1).map(move |c| (c, r))).filter_map(|(c, r)| grid.at(p.x + near(c), p.y + near(r))?.ground_height()).collect();
    (!ground.is_empty()).then(|| ground.iter().sum::<f64>() / ground.len() as f64)
}

/// The airport's pavement as a carve of the terrain (`terrain::Carve`):
/// its outlines without their holes, on the lattice of `level`. A node on the pavement is the mean of the lidar's ground in
/// the cells its sample stands for: the height of the cell of terrain
/// that best fits it. A node inside the
/// outlines off the pavement, in the grass between the taxiways, is
/// drawn smoothly from the pavement about it (Laplace's equation, by
/// over-relaxation): its ditches are narrower than a sample and could
/// not be drawn on the terrain's lattice. A node of the shoulder is the
/// lidar's ground, as on the pavement. Where water is, there is none.
pub fn carve(airport: &Airport, grid: &Grid, level: u8, source: &str) -> terrain::Carve {
    let plan = &airport.plan;
    let degrees = |p: [f64; 2]| {
        let g = geodesy::from_ecef(plan.on_ellipsoid(DVec2::from_array(p), 0.0));
        [g.lat.to_degrees(), g.lon.to_degrees()]
    };
    let ring = |r: &[[f64; 2]]| r.iter().map(|&q| degrees(q)).collect::<Vec<[f64; 2]>>();
    // Each area of pavement as rings, its outline and then its holes.
    let paved: Vec<Vec<Vec<[f64; 2]>>> = airport.pavement.iter().map(|p| std::iter::once(ring(&p.outline)).chain(p.holes.iter().map(|h| ring(h))).collect()).collect();
    let outlines: Vec<Vec<[f64; 2]>> = paved.iter().map(|rings| rings[0].clone()).collect();
    let area = terrain::CarveArea { outlines, shoulder: CARVE_SHOULDER, surface: terrain::CarveSurface::Plane { lat: 0.0, lon: 0.0, height: 0.0, east: 0.0, north: 0.0 } };
    let [south, west, north, east] = area.bounds();
    let step = terrain::TileId::size_at(level) / (terrain::GRID - 1) as f64;
    let (x0, x1) = (((west + 180.0) / step).floor() as i64 - 1, ((east + 180.0) / step).ceil() as i64 + 1);
    let (y0, y1) = (((south + 90.0) / step).floor() as i64 - 1, ((north + 90.0) / step).ceil() as i64 + 1);
    let (columns, rows) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let (per_lat, per_lon) = terrain::metres_per_degree(0.5 * (south + north));
    let (half_y, half_x) = (0.5 * step * per_lat, 0.5 * step * per_lon);
    // What each node is: 0 shoulder, 1 inside the outlines off the
    // pavement, 2 on the pavement; by even-odd crossings along its row.
    #[derive(Clone, Copy, PartialEq)]
    enum On { Shoulder, Grass, Pavement }
    let rows_of: Vec<usize> = (0..rows).collect();
    let on: Vec<On> = laps::parallel::map(&rows_of, |_, &r| {
        let lat = (y0 + r as i64) as f64 * step - 90.0;
        let crossings = |rings: &[Vec<[f64; 2]>]| {
            let mut c: Vec<f64> = rings
                .iter()
                .flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)))
                .filter(|(a, b)| (a[0] > lat) != (b[0] > lat))
                .map(|(a, b)| a[1] + (lat - a[0]) / (b[0] - a[0]) * (b[1] - a[1]))
                .collect();
            c.sort_unstable_by(f64::total_cmp);
            c
        };
        let pavement: Vec<Vec<f64>> = paved.iter().map(|rings| crossings(rings)).collect();
        let outline: Vec<Vec<f64>> = paved.iter().map(|rings| crossings(&rings[..1])).collect();
        let odd = |c: &[f64], lon: f64| c.iter().filter(|&&x| lon < x).count() % 2 == 1;
        (0..columns)
            .map(|c| {
                let lon = (x0 + c as i64) as f64 * step - 180.0;
                if pavement.iter().any(|p| odd(p, lon)) {
                    On::Pavement
                } else if outline.iter().any(|o| odd(o, lon)) {
                    On::Grass
                } else {
                    On::Shoulder
                }
            })
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect();
    let mut heights: Vec<Option<f64>> = laps::parallel::map(&rows_of, |_, &r| {
        (0..columns)
            .map(|c| {
                if on[r * columns + c] == On::Grass {
                    return None;
                }
                let (lat, lon) = ((y0 + r as i64) as f64 * step - 90.0, (x0 + c as i64) as f64 * step - 180.0);
                let at = plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0)));
                let mut ground = Vec::new();
                let mut y = at.y - half_y + 0.5 * grid.cell;
                while y < at.y + half_y {
                    let mut x = at.x - half_x + 0.5 * grid.cell;
                    while x < at.x + half_x {
                        ground.extend(grid.index(x, y).and_then(|i| grid.cells[i].ground_height()));
                        x += grid.cell;
                    }
                    y += grid.cell;
                }
                (!ground.is_empty()).then(|| ground.iter().sum::<f64>() / ground.len() as f64)
            })
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect();
    // The grass, and pavement the lidar did not see the ground of (under
    // an aircraft), from what is about it: over-relaxation of Laplace's
    // equation, from the mean of the known, until it changes by under a
    // millimetre.
    let free: Vec<usize> = (0..rows * columns).filter(|&n| heights[n].is_none() && on[n] != On::Shoulder).collect();
    let known: Vec<f64> = heights.iter().flatten().copied().collect();
    let start = known.iter().sum::<f64>() / known.len().max(1) as f64;
    for &n in &free {
        heights[n] = Some(start);
    }
    const OMEGA: f64 = 1.9;
    for _ in 0..2000 {
        let mut most = 0.0f64;
        for &n in &free {
            let (r, c) = (n / columns, n % columns);
            let around: Vec<f64> = [(0i64, 1i64), (0, -1), (1, 0), (-1, 0)]
                .iter()
                .filter_map(|(dc, dr)| {
                    let (c, r) = (c as i64 + dc, r as i64 + dr);
                    (c >= 0 && r >= 0 && (c as usize) < columns && (r as usize) < rows).then(|| heights[r as usize * columns + c as usize]).flatten()
                })
                .collect();
            if around.is_empty() {
                continue;
            }
            let old = heights[n].unwrap();
            let new = old + OMEGA * (around.iter().sum::<f64>() / around.len() as f64 - old);
            most = most.max((new - old).abs());
            heights[n] = Some(new);
        }
        if most < 0.001 {
            break;
        }
    }
    terrain::Carve {
        format: terrain::CARVE_FORMAT,
        name: airport.ident.clone(),
        source: source.into(),
        level,
        areas: vec![terrain::CarveArea {
            surface: terrain::CarveSurface::Grid {
                south: y0 as f64 * step - 90.0,
                west: x0 as f64 * step - 180.0,
                step: [step, step],
                columns,
                rows,
                heights: heights.into_iter().map(|h| h.map(|m| (m * 1000.0).round() as i32)).collect(),
            },
            ..area
        }],
    }
}
