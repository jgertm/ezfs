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
    RunwayEnd, RunwaySection, RunwaySurvey, Sources, Taxiway, TaxiwayKind, Terrace,
};
use landmark::faa::Facility;
use landmark::osm::{Extract, Kind, Tags, Way};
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

/// What the lidar says is paved.
pub struct Paved {
    pub mask: Mask,
    /// Ground cells brighter than that, with their neighbours and
    /// alone: a stripe one cell wide shows only in the second.
    pub bright: Mask,
    pub bright_alone: Mask,
}

/// The pavement joined to the runways.
///
/// Asphalt and concrete send back less of a near-infrared pulse than
/// grass does, and the runway says how much less here: the intensity
/// that divides them is set between the runway's own, beside its
/// centreline, and that of the ground 15 to 30 m outside its edges,
/// nearer the runway's: bare soil is darker than grass too.
/// Paint, which sends back more, and whatever stands on the pavement
/// leave gaps: gaps narrower than 4 m are closed, and so are holes of
/// less than 400 m² that are mostly without ground returns, where an
/// aircraft was parked. Its edge, which wavers by a cell where the
/// returns are few, is settled by what most of each cell's
/// neighbours are. What is left and joined to a runway is the
/// airport's pavement; where the map has the airport's outline, nothing
/// more than 30 m outside it.
fn paved(grid: &Grid, runways: &[Runway], boundary: Option<&[[f64; 2]]>, housed: &Mask) -> Result<Paved, String> {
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
    let threshold = asphalt + 0.55 * (beside - asphalt);

    // The inward test moves at most 30 m. Only edges that can cross
    // that strip of rows can contribute to either even-odd test.
    let boundary = boundary.map(|outline| {
        let middle = outline.iter().fold(DVec2::ZERO, |sum, p| sum + DVec2::from_array(*p)) / outline.len() as f64;
        let edges: Vec<_> = outline.iter().copied().zip(outline.iter().copied().cycle().skip(1)).collect();
        let rows: Vec<Vec<_>> = (0..grid.rows).map(|r| {
            let (_, y) = grid.middle(0, r);
            edges.iter().copied().filter(|(a,b)| a[1].min(b[1]) <= y + 30.0 && a[1].max(b[1]) >= y - 30.0).collect()
        }).collect();
        (middle, rows)
    });
    let allowed = |column: usize, row: usize| {
        boundary.as_ref().is_none_or(|(middle, rows)| {
            let (x, y) = grid.middle(column, row);
            let p = DVec2::new(x, y);
            let inside = |q: DVec2| rows[row].iter().filter(|(a,b)| {
                (a[1] > q.y) != (b[1] > q.y) && q.x < a[0] + (q.y-a[1]) / (b[1]-a[1]) * (b[0]-a[0])
            }).count() % 2 == 1;
            inside(p) || inside(p + (*middle - p).normalize_or_zero() * 30.0)
        })
    };
    let dark = Mask::new(grid, |c, r| intensity[r * grid.columns + c].is_some_and(|i| i < threshold) && grid.cells[r * grid.columns + c].building == 0 && allowed(c, r));
    let bright = Mask::new(grid, |c, r| intensity[r * grid.columns + c].is_some_and(|i| i >= threshold));
    laps::lap("paving: dark and bright");
    let mut mask = dark.closed((2.0 / grid.cell) as usize);
    laps::lap("paving: closed");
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
    const STOOD_ON: f64 = 2500.0;
    // Only a group of such returns as small as an aircraft: a viaduct, a
    // guideway or a building the map lacks is larger, and the ground
    // under it is not known to be paved.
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
    let standing = standing.dilated((2.0 / grid.cell) as usize);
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
    laps::lap("paving: holes filled");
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
    // What hangs on the pavement by a neck narrower than 3 m is not
    // part of it: a patch of dark soil beside a taxiway's edge. The
    // mask is worn back by a metre and a half, what is still joined to
    // a runway is grown again by as much, and only that is kept.
    let neck = (1.5 / grid.cell) as usize;
    let joined = mask.joined(seeds.iter().copied());
    laps::lap("paving: joined");
    let core = joined.inverted().dilated(neck).inverted().joined(seeds).dilated(neck);
    laps::lap("paving: the core");
    let kept = Mask { cells: joined.cells.iter().zip(&core.cells).map(|(a, b)| *a && *b).collect(), ..joined };
    let mask = kept.settled().settled();
    laps::lap("paving: settled");
    Ok(Paved { mask, bright, bright_alone })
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
            // A shallow gable is level half way up.
            top: t.gable.map_or(t.top, |(axis, ridge, slope)| {
                let reach = t.rings[0].iter().map(|q| (q[axis] - ridge).abs()).fold(0.0, f64::max);
                t.top + slope * reach / 2.0
            }),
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
    let kind = match (tag("aeroway").as_deref(), tag("man_made").as_deref()) {
        (Some("hangar"), _) => "hangar".to_string(),
        (Some("terminal"), _) => "terminal".to_string(),
        (_, Some("tower")) => "tower".to_string(),
        _ => tag("building").unwrap_or_else(|| "yes".into()),
    };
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
    }
}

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
fn fill_apron(grid: &Grid, mask: &mut Mask, outline: &[[f64; 2]], take: impl Fn(&crate::grid::Cell) -> bool) {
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
                if x >= span[0] && x < span[1] && take(&grid.cells[n]) {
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
/// record's runways and the mapped outline, with a margin.
pub fn frame(facility: &Facility, extract: &Extract, geoid18: &Source) -> Result<(Plan, [f64; 4], Geodetic), String> {
    let reference = published(facility.lat, facility.lon, facility.elevation, geoid18)?;
    let plan = Plan::at(reference);
    let mut points: Vec<DVec2> = runways(facility, &plan, geoid18)?.iter().flat_map(|r| r.ends.clone().map(|e| DVec2::from_array(e.xy))).collect();
    if let Some(way) = aerodrome(extract, facility) {
        points.extend(way_line(extract, &plan, way, reference.height)?);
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
    let boundary = aerodrome(extract, &facility).map(|way| way_line(extract, &plan, way, height)).transpose()?.and_then(outline);
    let mut runways = runways(&facility, &plan, geoid18)?;
    // The cells inside a mapped building, which no hole in the
    // pavement under them is filled over.
    let mut housed = Mask { columns: grid.columns, rows: grid.rows, cells: vec![false; grid.cells.len()] };
    let mut footprints = footprints(extract, &plan, height);
    for footprint in &footprints {
        fill_apron(grid, &mut housed, &footprint.outline, |_| true);
    }
    let paved = paved(grid, &runways, boundary.as_deref(), &housed)?;
    laps::lap("classifying the pavement");
    for runway in &mut runways {
        runway.surveyed = survey(grid, &paved, runway);
        runway.mapped = mapped_runway(extract, &plan, height, runway);
    }
    // The record's runways are paved from end to end and edge to edge,
    // whatever the lidar made of worn or patched asphalt: the survey
    // above is the lidar's alone, the description's pavement is both.
    let mut paved = paved;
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
    let within = |p: DVec2| boundary.as_ref().map_or(grid.index(p.x, p.y).is_some(), |outline| airport::inside(outline, p));

    let aprons: Vec<_> = extract
        .ways
        .iter()
        .filter(|way| way.tags.get("aeroway").is_some_and(|v| v == "apron"))
        .filter_map(|way| outline(way_line(extract, &plan, way, height).ok()?))
        .collect();
    let mut taxiways = taxiways(extract, &plan, height, grid, &paved.mask)?;
    if let Some(width) = taxiway_width {
        if !width.is_finite() || width <= 0. {
            return Err("expected a positive published taxiway width".into());
        }
        for apron in &aprons {
            fill_apron(grid, &mut paved.mask, apron, |cell| cell.building == 0);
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

    footprints.retain(|f| f.outline.iter().all(|p| within(DVec2::from_array(*p))));
    let buildings: Vec<Building> = laps::parallel::map(&footprints, |_, footprint| building(grid, footprint, roof_accuracy));
    laps::lap("airport buildings");

    // A beacon or a wind cone may stand just outside the mapped outline.
    let near = |p: DVec2| {
        within(p) || boundary.as_ref().is_some_and(|outline| {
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
    let record = format!("FAA NASR, cycle {}", facility.cycle);
    let unplaced = |kind: &str| Object { kind: kind.into(), xy: None, ground: None, top: None, source: record.clone() };
    if facility.wind_indicator.is_some() && !objects.iter().any(|o| o.kind == "windsock") {
        objects.push(unplaced("windsock"));
    }
    if let Some(obstacle) = beacon {
        let xy = node_xy(obstacle.lat, obstacle.lon);
        let (ground, top) = standing(grid, xy);
        let ground = ground.ok_or("no ground returns at the published beacon position")?;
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
        pavement_tolerance: TOLERANCE,
        runways,
        taxiways,
        aprons,
        holding_positions,
        parking_positions: tagged("aeroway", "parking_position").map(|n| node_xy(n.lat, n.lon)).filter(|p| within(*p)).map(|p| p.to_array()).collect(),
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
        boundary,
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
        lights: runway_lights(&runways, &record),
        runways,
        taxiways: Vec::new(),
        aprons: Vec::new(),
        holding_positions: Vec::new(),
        parking_positions: Vec::new(),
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

/// How many samples across its narrowest runway a carve needs, to hold
/// the runway's crown and the bank it may be built up on: the crown is
/// two slopes meeting at the centreline, and with five samples across,
/// one is on the centreline or within a tenth of the width of it, and
/// two are on each slope. Palo Alto's runway, 21.3 m wide on a bank
/// half a metre high, is under three samples of the Bay Area's finest
/// level, 7.4 m apart, and the wheels rolled over the bank's aliasing
/// (`kpao_model_test`).
const ACROSS_A_RUNWAY: f64 = 5.0;

/// The finest level a carve goes to: samples 1.9 m apart at 37°.
const FINEST_CARVE: u8 = 15;

/// The level of terrain an airport's carve needs: the coarsest from the
/// set's `leaf` with `ACROSS_A_RUNWAY` samples across its narrowest
/// runway, the samples' spacing the shorter way, at most `FINEST_CARVE`.
pub fn carve_level(airport: &Airport, leaf: u8) -> u8 {
    let narrowest = airport.runways.iter().map(|r| r.width).fold(f64::MAX, f64::min);
    let g = geodesy::from_ecef(airport.plan.on_ellipsoid(DVec2::ZERO, 0.0));
    let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
    (leaf..=FINEST_CARVE).find(|&level| narrowest / terrain::TileId::containing(level, lat, lon).spacing() >= ACROSS_A_RUNWAY).unwrap_or(FINEST_CARVE)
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
