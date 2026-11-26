//! What is water on a grid of surveyed heights, from a map's coastline
//! and outlines (`shore`) and the heights themselves.
//!
//! The simulation has one sea level, the EGM2008 geoid, and no tide. So
//! the sea's edge is drawn where the still sea would stand at mean sea
//! level: not at the map's coastline, which is the high water line, and
//! not where a survey happened to meet the water.
//!
//! - **The sea** is what lies on the sea's side of the coastline and is
//!   not above sea level. Ground there that is above sea level, the
//!   upper part of a tidal flat or a marsh outside the levees, stays
//!   ground, at its surveyed height. Ground below sea level on the
//!   land's side of the coastline, behind a levee, stays dry.
//! - **A surface that is exactly level** on the sea's side is water at
//!   whatever height it has: lidar surveys flatten tidal water at the
//!   level they met it, which at high tide is above mean sea level
//!   (USGS Lidar Base Specification 2023 rev. A, "Hydro-flattening":
//!   tidal water bodies are flattened at the water surface at the time
//!   of collection, and may step between flight lines).
//! - **Where there is no survey**, only a relief model kilometres
//!   coarse, the coastline alone decides, and inland the relief model's
//!   own lakes stand.
//! - **A still water inland** is what lies inside its outline and is not
//!   above its surface, which is the median surveyed height inside the
//!   outline (`levels`): surveys flatten lakes and ponds too, so for
//!   most the median is the flattened level exactly. It is put at that
//!   level. One tagged tidal is at sea level.
//! - **A running water** is what lies inside its outline, at the heights
//!   the survey has, which fall along it.
//!
//! Each sample gets the share of its cell that is water, so that the
//! half-covered line, which is where the page draws the edge, follows
//! the outline or the contour between samples. Outlines are covered by
//! area, on `SUB` lines to a row; the contour by `SUB` x `SUB` points of
//! the heights interpolated between samples.
//!
//! Everything is worked out from whole-world sample indices, as the
//! heights are, so two blocks give a sample they share the same water.

use crate::elevation::Elevation;
use crate::shore::{Kind, Line, Shape, Shore, UNIT};
use crate::source::Bounds;

/// Lines to a row of samples, and points to a line, that coverage is
/// taken on.
const SUB: usize = 4;

/// How far above a still water's level a surveyed height may be and
/// still be its surface, m: the vertical accuracy of the lidar 3DEP is
/// made from, 19.6 cm at 95% confidence on open ground at quality
/// level 2 (USGS Lidar Base Specification 2023 rev. A,
/// "Absolute vertical accuracy requirements").
const LEVEL_TOLERANCE: f32 = 0.2;

/// Heights within this of each other are the same height, m: a
/// flattened surface is one value in the source, and reaches the grid
/// through interpolation and two geoid models whose difference changes
/// by well under a millimetre from one sample to the next.
const LEVEL: f32 = 0.002;

/// At most this many samples are taken of a still water to find its
/// level.
const LEVEL_SAMPLES: f64 = 20_000.0;

/// A square of the global sample grid of one quadtree level.
#[derive(Clone, Copy)]
pub struct Lattice {
    /// Degrees between samples.
    pub step: f64,
    /// Whole-world indices of the first column, counted east from the
    /// antimeridian, and the first row, counted north from the south
    /// pole.
    pub col: i64,
    pub row: i64,
    pub side: usize,
}

/// A point in the lattice's own measure: along a row in cells, each
/// sample's cell being from its whole-world index to the next, and
/// along a column in lines, `sub` to a row, each line at a half.
fn place(point: [i32; 2], step: f64, sub: usize) -> (f64, f64) {
    let (lat, lon) = (point[0] as f64 * UNIT, point[1] as f64 * UNIT);
    (((lat + 90.0) / step + 0.5) * sub as f64, (lon + 180.0) / step + 0.5)
}

/// Where `lines` cross each of the lines `first..first + count`: how
/// far along, and whether going north.
fn crossings(lines: &[Line], step: f64, sub: usize, first: i64, count: usize) -> Vec<Vec<(f64, bool)>> {
    let mut found = vec![Vec::new(); count];
    for line in lines {
        let mut points = line.iter().map(|&p| place(p, step, sub));
        let Some(mut from) = points.next() else { continue };
        for to in points {
            let (low, high) = (from.0.min(to.0), from.0.max(to.0));
            let start = ((low - 0.5).ceil() as i64).max(first);
            let end = ((high - 0.5).floor() as i64).min(first + count as i64 - 1);
            for line in start..=end {
                let at = line as f64 + 0.5;
                // A line through a point where two segments meet is
                // crossed by exactly one of them.
                if (from.0 <= at) != (to.0 <= at) {
                    let along = from.1 + (at - from.0) / (to.0 - from.0) * (to.1 - from.1);
                    found[(line - first) as usize].push((along, to.0 > from.0));
                }
            }
            from = to;
        }
    }
    for line in &mut found {
        line.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    found
}

/// Adds `weight` times the share of each cell of a row that lies
/// between `from` and `to`. `cells` starts at the whole-world column
/// `first`.
fn cover(cells: &mut [f32], first: i64, from: f64, to: f64, weight: f32) {
    let from = from.max(first as f64);
    let to = to.min((first + cells.len() as i64) as f64);
    if to <= from {
        return;
    }
    let (start, end) = (from.floor() as i64, (to.ceil() as i64).min(first + cells.len() as i64));
    for col in start..end {
        let share = to.min(col as f64 + 1.0) - from.max(col as f64);
        cells[(col - first) as usize] += weight * share.max(0.0) as f32;
    }
}

/// The share of each sample's cell that is on the sea's side of the
/// coastline.
fn seaward(coast: &[Line], lattice: &Lattice) -> Result<Vec<f32>, String> {
    let side = lattice.side;
    let mut sea = vec![0.0f32; side * side];
    if coast.is_empty() {
        return Ok(sea);
    }
    let first = lattice.row * SUB as i64;
    let lines = crossings(coast, lattice.step, SUB, first, side * SUB);
    for (n, line) in lines.iter().enumerate() {
        let latitude = ((first + n as i64) as f64 + 0.5) / SUB as f64 * lattice.step - lattice.step / 2.0 - 90.0;
        if line.is_empty() {
            return Err(format!(
                "no coastline crosses latitude {latitude:.5}: whether it is land or sea there is not known"
            ));
        }
        // The sea is on the right of a coastline: east of where one
        // goes north, as far as the next, which must come south. What
        // is west of the first follows from which way that one goes.
        let mut depth = 0i32;
        let lowest = line.iter().map(|&(_, north)| {
            depth += if north { 1 } else { -1 };
            depth
        });
        let mut depth = -lowest.min().unwrap_or(0).min(0);
        let cells = &mut sea[n / SUB * side..][..side];
        let mut from = f64::NEG_INFINITY;
        for &(along, north) in line {
            if depth > 0 {
                cover(cells, lattice.col, from, along, 1.0 / SUB as f32);
            }
            depth += if north { 1 } else { -1 };
            if depth > 1 {
                return Err(format!(
                    "the coastline is not one line at latitude {latitude:.5}, longitude {:.5}: sea on both its sides",
                    (along - 0.5) * lattice.step - 180.0
                ));
            }
            from = along;
        }
        if depth > 0 {
            cover(cells, lattice.col, from, f64::INFINITY, 1.0 / SUB as f32);
        }
    }
    Ok(sea)
}

/// The rows and columns of the lattice a shape reaches, in whole-world
/// indices, each a half-open range; `None` if it reaches none.
fn reach(shape: &Shape, lattice: &Lattice) -> Option<[i64; 4]> {
    let (mut south, mut west, mut north, mut east) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &point in shape.lines.iter().flatten() {
        let (row, col) = place(point, lattice.step, 1);
        (south, west, north, east) = (south.min(row), west.min(col), north.max(row), east.max(col));
    }
    let rows = [(south.floor() as i64).max(lattice.row), (north.floor() as i64 + 1).min(lattice.row + lattice.side as i64)];
    let cols = [(west.floor() as i64).max(lattice.col), (east.floor() as i64 + 1).min(lattice.col + lattice.side as i64)];
    (rows[0] < rows[1] && cols[0] < cols[1]).then_some([rows[0], rows[1], cols[0], cols[1]])
}

/// The share of a cell, the sample at (`col`, `row`) of a grid `side`
/// wide and the half step around it, where `value`, interpolated
/// between the samples, is at most `limit`.
fn share_below(value: &impl Fn(usize, usize) -> f32, side: usize, col: usize, row: usize, limit: f32) -> f32 {
    let around = |n: usize| [n.saturating_sub(1), n, (n + 1).min(side - 1)];
    let (cols, rows) = (around(col), around(row));
    let mut near = [[0.0f32; 3]; 3];
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    for (j, &row) in rows.iter().enumerate() {
        for (i, &col) in cols.iter().enumerate() {
            near[j][i] = value(col, row);
            (low, high) = (low.min(near[j][i]), high.max(near[j][i]));
        }
    }
    if high <= limit {
        return 1.0;
    }
    if low > limit {
        return 0.0;
    }
    // Points at the middles of SUB x SUB parts of the cell, each
    // between the sample and its neighbours on that side.
    let part = |n: usize| {
        let offset = (n as f32 + 0.5) / SUB as f32 - 0.5;
        if offset < 0.0 { (0, 1.0 + offset) } else { (1, offset) }
    };
    let mut below = 0;
    for j in 0..SUB {
        let (j0, v) = part(j);
        for i in 0..SUB {
            let (i0, u) = part(i);
            let south = near[j0][i0] * (1.0 - u) + near[j0][i0 + 1] * u;
            let north = near[j0 + 1][i0] * (1.0 - u) + near[j0 + 1][i0 + 1] * u;
            below += usize::from(south * (1.0 - v) + north * v <= limit);
        }
    }
    below as f32 / (SUB * SUB) as f32
}

/// Heights and water on a lattice.
pub struct Surface {
    /// Heights above the ellipsoid, m: of the ground, or of the water
    /// where a sample is mostly water.
    pub heights: Vec<f32>,
    /// The share of each sample's cell that is water.
    pub water: Vec<f32>,
}

/// What a lattice of source heights is under a shore: see the module.
/// `heights` and `sea` are above the ellipsoid; `source_water` is what
/// the source of an unsurveyed sample says of it.
pub fn surface(
    shore: &Shore,
    lattice: &Lattice,
    heights: Vec<f32>,
    source_water: &[f32],
    sea: &[f32],
    surveyed: &[bool],
) -> Result<Surface, String> {
    let side = lattice.side;
    let above_sea = |col: usize, row: usize| heights[row * side + col] - sea[row * side + col];
    let seaward = seaward(&shore.coast, lattice)?;

    // Level with every neighbour: a flattened water surface.
    let flat = |col: usize, row: usize| {
        let here = above_sea(col, row);
        let around = |n: usize| n.saturating_sub(1)..=(n + 1).min(side - 1);
        around(row).all(|row| around(col).all(|col| (above_sea(col, row) - here).abs() <= LEVEL))
    };

    let mut water = vec![0.0f32; side * side];
    // The level of the water a sample is mostly under, above sea level.
    let mut level = vec![f32::NAN; side * side];
    for row in 0..side {
        for col in 0..side {
            let n = row * side + col;
            let share = if !surveyed[n] {
                seaward[n] + (1.0 - seaward[n]) * source_water[n]
            } else if seaward[n] == 0.0 {
                0.0
            } else if flat(col, row) {
                seaward[n]
            } else {
                seaward[n] * share_below(&above_sea, side, col, row, 0.0)
            };
            water[n] = share;
            if share >= 0.5 && (surveyed[n] || seaward[n] >= 0.5) {
                level[n] = 0.0;
            }
        }
    }

    for shape in &shore.shapes {
        let Some([south, north, west, east]) = reach(shape, lattice) else { continue };
        let width = (east - west) as usize;
        let mut inside = vec![0.0f32; width * (north - south) as usize];
        let lines = crossings(&shape.lines, lattice.step, SUB, south * SUB as i64, (north - south) as usize * SUB);
        for (n, line) in lines.iter().enumerate() {
            let cells = &mut inside[n / SUB * width..][..width];
            for pair in line.chunks_exact(2) {
                cover(cells, west, pair[0].0, pair[1].0, 1.0 / SUB as f32);
            }
        }
        for (k, &inside) in inside.iter().enumerate() {
            let (col, row) = ((west - lattice.col) as usize + k % width, (south - lattice.row) as usize + k / width);
            let n = row * side + col;
            if inside == 0.0 || !surveyed[n] {
                continue;
            }
            let surface = match shape.kind {
                Kind::Still(level) => Some(level),
                Kind::Tidal => Some(0.0),
                Kind::Running => None,
            };
            let share = match surface {
                Some(surface) => inside * share_below(&above_sea, side, col, row, surface + LEVEL_TOLERANCE),
                None => inside,
            };
            if share > water[n] {
                water[n] = share;
                level[n] = if share >= 0.5 { surface.unwrap_or(f32::NAN) } else { f32::NAN };
            }
        }
    }

    let heights = heights
        .iter()
        .zip(&level)
        .zip(sea)
        .map(|((&ground, &level), &sea)| if level.is_nan() { ground } else { sea + level })
        .collect();
    Ok(Surface { heights, water })
}

/// What `levels` found.
pub struct Levels {
    /// Still waters given a level.
    pub found: usize,
    /// Still waters with no surveyed height inside them: left out.
    pub unsurveyed: usize,
}

/// Gives every still water of a shore its level, the median surveyed
/// height above sea level inside its outline, taken at the samples of a
/// grid `step` degrees apart, thinned for a large water. A water with
/// no surveyed sample inside is dropped: smaller than a cell, or
/// outside the survey. Only samples `within` the elevation data's
/// bounds are asked for.
pub fn levels(shore: &mut Shore, elevation: &dyn Elevation, within: Bounds, step: f64) -> Result<Levels, String> {
    let mut result = Levels { found: 0, unsurveyed: 0 };
    let mut kept = Vec::with_capacity(shore.shapes.len());
    for mut shape in std::mem::take(&mut shore.shapes) {
        if !matches!(shape.kind, Kind::Still(_)) {
            kept.push(shape);
            continue;
        }
        let (mut south, mut west, mut north, mut east) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &point in shape.lines.iter().flatten() {
            let (row, col) = place(point, step, 1);
            (south, west, north, east) = (south.min(row), west.min(col), north.max(row), east.max(col));
        }
        let (south, north) = (south.floor() as i64, north.floor() as i64 + 1);
        let stride = ((((north - south) as f64 * (east - west)) / LEVEL_SAMPLES).sqrt().floor() as i64).max(1);
        // A line through the middle of each row: the samples themselves.
        let lines = crossings(&shape.lines, step, 1, south, (north - south) as usize);
        let mut above_sea = Vec::new();
        for (n, line) in lines.iter().enumerate() {
            let row = south + n as i64;
            let lat = row as f64 * step - 90.0;
            if row % stride != 0 || lat < within.south || lat > within.north {
                continue;
            }
            let lons: Vec<f64> = line
                .chunks_exact(2)
                .flat_map(|pair| ((pair[0].0 - 0.5).ceil() as i64)..((pair[1].0 - 0.5).ceil() as i64))
                .filter(|col| col % stride == 0)
                .map(|col| col as f64 * step - 180.0)
                .filter(|&lon| lon >= within.west && lon <= within.east)
                .collect();
            if lons.is_empty() {
                continue;
            }
            let found = elevation.row(lat, &lons)?;
            above_sea.extend(
                (0..lons.len()).filter(|&k| found.surveyed[k]).map(|k| found.heights[k] - found.sea[k]),
            );
        }
        if above_sea.is_empty() {
            result.unsurveyed += 1;
            continue;
        }
        let middle = above_sea.len() / 2;
        let (_, &mut median, _) = above_sea.select_nth_unstable_by(middle, f32::total_cmp);
        shape.kind = Kind::Still(median);
        result.found += 1;
        kept.push(shape);
    }
    shore.shapes = kept;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shore::ATTRIBUTION;

    /// A lattice of 0.001 degrees whose sample (0, 0) is at 10 north,
    /// 20 east.
    const STEP: f64 = 0.001;

    fn lattice(side: usize) -> Lattice {
        Lattice { step: STEP, col: 200_000, row: 100_000, side }
    }

    /// A point `col` and `row` samples from the lattice's first.
    fn point(col: f64, row: f64) -> [i32; 2] {
        [((10.0 + row * STEP) / UNIT).round() as i32, ((20.0 + col * STEP) / UNIT).round() as i32]
    }

    fn shore(coast: Vec<Line>, shapes: Vec<Shape>) -> Shore {
        Shore { attribution: ATTRIBUTION.into(), snapshot: 0, coast, shapes }
    }

    #[test]
    fn the_sea_is_on_the_right_of_the_coastline() {
        // A coast running north along column 4.25: land to the west.
        let coast = vec![vec![point(4.25, -5.0), point(4.25, 20.0)]];
        let sea = seaward(&coast, &lattice(8)).unwrap();
        let row = &sea[3 * 8..4 * 8];
        assert_eq!(&row[..4], &[0.0; 4]);
        // The sample at 4 has its cell from 3.5 to 4.5: a quarter sea.
        assert!((row[4] - 0.25).abs() < 1e-4, "{row:?}");
        assert_eq!(&row[5..], &[1.0; 3]);
        // The same line the other way round has the sea to the west.
        let coast = vec![vec![point(4.25, 20.0), point(4.25, -5.0)]];
        let sea = seaward(&coast, &lattice(8)).unwrap();
        assert_eq!(&sea[3 * 8..3 * 8 + 4], &[1.0; 4]);
        assert!((sea[3 * 8 + 4] - 0.75).abs() < 1e-4);
    }

    #[test]
    fn an_island_is_land_and_a_coast_far_away_still_tells() {
        // The mainland's coast far to the west, going north: sea east of
        // it. An island, anticlockwise, around columns 2 to 5, rows 2 to 5.
        let coast = vec![
            vec![point(-500.0, -30.0), point(-500.0, 30.0)],
            vec![point(2.0, 2.0), point(5.0, 2.0), point(5.0, 5.0), point(2.0, 5.0), point(2.0, 2.0)],
        ];
        let sea = seaward(&coast, &lattice(8)).unwrap();
        assert_eq!(sea[3 * 8 + 3], 0.0);
        assert_eq!(sea[3 * 8 + 7], 1.0);
        assert_eq!(sea[7 * 8 + 3], 1.0);
        assert_eq!(sea[0], 1.0);
    }

    #[test]
    fn a_broken_coastline_is_refused() {
        // Two coasts both with the sea between them and beyond.
        let coast = vec![vec![point(2.0, -5.0), point(2.0, 20.0)], vec![point(5.0, -5.0), point(5.0, 20.0)]];
        assert!(seaward(&coast, &lattice(8)).is_err());
        // A coast that does not reach every row.
        let coast = vec![vec![point(2.0, -5.0), point(2.0, 3.0)]];
        assert!(seaward(&coast, &lattice(8)).is_err());
    }

    /// A surface from heights above a sea level of -30 m.
    fn made(shore: &Shore, side: usize, above_sea: impl Fn(usize, usize) -> f32, surveyed: bool) -> Surface {
        let heights = (0..side * side).map(|n| above_sea(n % side, n / side) - 30.0).collect();
        surface(shore, &lattice(side), heights, &vec![0.0; side * side], &vec![-30.0; side * side], &vec![surveyed; side * side])
            .unwrap()
    }

    #[test]
    fn the_seas_edge_is_where_the_ground_meets_sea_level() {
        // Everything is on the sea's side. The ground rises a metre a
        // sample from one below sea level at column 0, and is a little
        // rough, as mud is.
        let coast = vec![vec![point(-500.0, -30.0), point(-500.0, 30.0)]];
        let rough = |col: usize, row: usize| col as f32 - 1.5 + 0.01 * ((col * 7 + row * 3) % 5) as f32;
        let made = made(&shore(coast, Vec::new()), 8, rough, true);
        let row = 3 * 8;
        assert_eq!(made.water[row], 1.0);
        assert_eq!(made.heights[row], -30.0, "the sea is at sea level");
        // Sea level is crossed between columns 1 and 2.
        assert!(made.water[row + 1] > 0.5 && made.water[row + 2] < 0.5, "{:?}", &made.water[row..row + 8]);
        assert_eq!(made.water[row + 3], 0.0);
        assert!((made.heights[row + 3] + 30.0 - rough(3, 3)).abs() < 1e-5, "ground above the sea keeps its height");
    }

    #[test]
    fn level_water_on_the_seas_side_is_water_at_any_height() {
        let coast = vec![vec![point(-500.0, -30.0), point(-500.0, 30.0)]];
        // Flattened at 0.8 m above sea level, as met at high tide.
        let made = made(&shore(coast, Vec::new()), 8, |_, _| 0.8, true);
        assert_eq!(made.water[3 * 8 + 3], 1.0);
        assert_eq!(made.heights[3 * 8 + 3], -30.0);
    }

    #[test]
    fn low_ground_behind_the_coastline_stays_dry() {
        // The sea is west of column 2; the ground is 2 m below sea level
        // everywhere, and rough.
        let coast = vec![vec![point(2.0, 20.0), point(2.0, -5.0)]];
        let made = made(&shore(coast, Vec::new()), 8, |col, row| -2.0 - 0.01 * ((col + row) % 3) as f32, true);
        assert_eq!(made.water[3 * 8], 1.0);
        assert_eq!(made.water[3 * 8 + 5], 0.0);
        assert!(made.heights[3 * 8 + 5] < -31.9);
    }

    #[test]
    fn without_a_survey_the_coastline_decides() {
        let coast = vec![vec![point(2.0, 20.0), point(2.0, -5.0)]];
        // A relief model with a hill where the map has sea.
        let made = made(&shore(coast, Vec::new()), 8, |_, _| 40.0, false);
        assert_eq!(made.water[3 * 8], 1.0);
        assert_eq!(made.heights[3 * 8], -30.0);
        assert_eq!(made.water[3 * 8 + 5], 0.0);
        assert_eq!(made.heights[3 * 8 + 5], 10.0);
    }

    fn pond(kind: Kind) -> Shape {
        let ring = vec![point(1.0, 1.0), point(5.0, 1.0), point(5.0, 5.0), point(1.0, 5.0), point(1.0, 1.0)];
        Shape { kind, id: 1, lines: vec![ring] }
    }

    #[test]
    fn a_still_water_is_level_inside_its_outline_and_not_up_its_banks() {
        // Inland: the coast is far to the east, going north. A pond
        // flattened at 12 m, with a bank at column 5 inside the outline.
        let coast = vec![vec![point(500.0, -30.0), point(500.0, 30.0)]];
        let ground = |col: usize, _: usize| if col >= 5 { 15.0 } else { 12.0 };
        let made = made(&shore(coast, vec![pond(Kind::Still(12.0))]), 8, ground, true);
        let row = 3 * 8;
        assert_eq!(made.water[row + 3], 1.0);
        assert_eq!(made.heights[row + 3], -18.0);
        assert_eq!(made.water[row + 5], 0.0, "the bank is dry");
        assert_eq!(made.water[row], 0.0);
        // The outline's edge runs through the middle of column 1's cell.
        assert!((made.water[row + 1] - 0.5).abs() < 0.01 && made.water[row + 2] == 1.0);
    }

    #[test]
    fn a_running_water_keeps_the_grounds_heights() {
        let coast = vec![vec![point(500.0, -30.0), point(500.0, 30.0)]];
        let made = made(&shore(coast, vec![pond(Kind::Running)]), 8, |_, row| 20.0 - row as f32, true);
        assert_eq!(made.water[3 * 8 + 3], 1.0);
        assert_eq!(made.heights[3 * 8 + 3], -13.0);
        assert_eq!(made.heights[4 * 8 + 3], -14.0);
    }

    /// Ground at 7 m above a sea level of 2 m, surveyed west of 20.004
    /// east only.
    struct Plain;

    impl Elevation for Plain {
        fn row(&self, _: f64, lons: &[f64]) -> Result<crate::elevation::Row, String> {
            Ok(crate::elevation::Row {
                heights: vec![7.0; lons.len()],
                water: vec![0.0; lons.len()],
                sea: vec![2.0; lons.len()],
                surveyed: lons.iter().map(|&lon| lon < 20.004).collect(),
            })
        }
    }

    #[test]
    fn a_still_waters_level_is_the_median_of_the_survey_inside_it() {
        let far = Shape {
            lines: vec![vec![point(10.0, 1.0), point(14.0, 1.0), point(14.0, 5.0), point(10.0, 1.0)]],
            ..pond(Kind::Still(f32::NAN))
        };
        let mut shore = shore(Vec::new(), vec![pond(Kind::Still(f32::NAN)), pond(Kind::Running), far]);
        let found = levels(&mut shore, &Plain, Bounds::WORLD, STEP).unwrap();
        assert_eq!((found.found, found.unsurveyed), (1, 1));
        assert_eq!(shore.shapes.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::Still(5.0), Kind::Running]);
    }
}
