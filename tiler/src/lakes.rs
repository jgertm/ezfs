//! Lakes in a global relief model.
//!
//! A relief model gives the surface of most lakes, because it was
//! measured from above. Where a lake's bed has been surveyed it gives the
//! bed instead, and nothing in the model says which is which. Lake
//! outlines settle it: inside an outline the model should be flat. A lake
//! that is not flat needs its surface height stated, in a table kept with
//! the tile set, and its basin is then filled to that height. A lake that
//! is not flat and not in the table is an error, so none can be missed.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Deserialize;
use shapefile::dbase::FieldValue;
use shapefile::{Reader, Shape};

use crate::ocean::OceanMask;
use crate::source::{Bounds, Grid, Source};

/// How far the relief inside a lake's outline may dip below its typical
/// level, m, before the lake counts as not flat. Measured from the median
/// down to the 5th percentile, away from the shore. Only the low side
/// matters: a lake at its surface is flat at its lowest level, with any
/// islands and misplaced shore above it, while a lake bed falls away
/// below. A bed that is itself flat cannot be told from a surface; the
/// error is then the lake's depth.
const FLAT: f32 = 5.0;

/// How level the lowest part of a lake must be, m, to be taken for water
/// and not bed: from the 5th percentile down to the 1st. Where an
/// outline takes in a lot of land, the median is on the land and only
/// the lowest cells are the lake, but those are still level.
const LEVEL: f32 = 2.0;

/// Cells this close to the outline are left out when judging flatness:
/// outlines and relief do not line up to the cell.
const SHORE: i64 = 2;

/// The fewest cells away from the shore that a lake must have for its
/// flatness to be judged at all.
const JUDGEABLE: usize = 20;

/// A lake outline: rings of (longitude, latitude) in degrees. A point is
/// in the lake if it is inside an odd number of rings, which makes inner
/// rings islands.
struct Outline {
    name: String,
    rings: Vec<Vec<(f64, f64)>>,
}

/// What the table says about one lake.
#[derive(Deserialize)]
struct Entry {
    name: String,
    /// A point in the lake, as [latitude, longitude] in degrees.
    at: [f64; 2],
    /// Height of the lake's surface above sea level, m. Without one, the
    /// relief inside the outline is right as it is.
    surface: Option<f32>,
    /// For a lake with no outline: how far from `at` its basin may reach,
    /// in degrees. The basin is then filled from `at` alone.
    basin_within: Option<f64>,
}

#[derive(Deserialize)]
struct Table {
    #[serde(default)]
    lake: Vec<Entry>,
}

/// A row of cells to raise to a lake's surface: row, first and last
/// column, and the surface's height above sea level, m.
pub type Run = (u32, u32, u32, f32);

fn outlines(shapefile: &Path) -> Result<Vec<Outline>, String> {
    let describe = |e: shapefile::Error| format!("{}: {e}", shapefile.display());
    let mut reader = Reader::from_path(shapefile).map_err(describe)?;
    reader
        .iter_shapes_and_records()
        .map(|entry| {
            let (shape, record) = entry.map_err(describe)?;
            let Shape::Polygon(polygon) = shape else {
                return Err(format!("{}: not all polygons", shapefile.display()));
            };
            let name = match record.get("name") {
                Some(FieldValue::Character(Some(name))) => name.trim().to_string(),
                _ => String::new(),
            };
            Ok(Outline {
                name,
                rings: polygon
                    .rings()
                    .iter()
                    .map(|ring| ring.points().iter().map(|p| (p.x, p.y)).collect())
                    .collect(),
            })
        })
        .collect()
}

/// The grid cells whose values lie inside an outline.
fn cells(outline: &Outline, grid: &Grid) -> HashSet<(i64, i64)> {
    // Where each row of values crosses the outline's edges.
    let mut crossings: HashMap<i64, Vec<f64>> = HashMap::new();
    for ring in &outline.rings {
        let points: Vec<(f64, f64)> = ring.iter().map(|&(lon, lat)| grid.fractional(lat, lon)).collect();
        for edge in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (edge[0], edge[1]);
            let (low, high) = (y0.min(y1), y0.max(y1));
            for row in low.ceil() as i64..high.ceil() as i64 {
                let t = (row as f64 - y0) / (y1 - y0);
                crossings.entry(row).or_default().push(x0 + t * (x1 - x0));
            }
        }
    }
    crossings
        .into_iter()
        .flat_map(|(row, mut xs)| {
            xs.sort_by(f64::total_cmp);
            xs.chunks_exact(2)
                .flat_map(|pair| pair[0].ceil() as i64..=pair[1].floor() as i64)
                .map(move |col| (col, row))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Latitude and longitude box around some cells, with room to spare.
fn bounds(cells: &HashSet<(i64, i64)>, grid: &Grid) -> Bounds {
    let range = |axis: fn(&(i64, i64)) -> i64| {
        let values = cells.iter().map(axis);
        (
            values.clone().min().unwrap_or(0).max(0) as usize,
            values.max().unwrap_or(0).max(0) as usize,
        )
    };
    let ((west, east), (north, south)) = (range(|c| c.0), range(|c| c.1));
    let (north, west) = grid.position(west, north);
    let (south, east) = grid.position(east, south.min(grid.height - 1));
    Bounds {
        south,
        west,
        north,
        east,
    }
    .grown(1.0)
}

fn percentile(sorted: &[f32], p: f64) -> f32 {
    sorted[((sorted.len() - 1) as f64 * p).round() as usize]
}

const NEIGHBOURS: [(i64, i64); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

/// The height of a cell with the ocean at sea level: a lagoon open to
/// the sea is part of it, and is already where it should be.
fn surface_height(relief: &Source, ocean: &OceanMask, &(col, row): &(i64, i64)) -> Option<f32> {
    let (col, row) = (usize::try_from(col).ok()?, usize::try_from(row).ok()?);
    let height = relief.cell(col, row).filter(|h| !h.is_nan())?;
    Some(if ocean.is_ocean(col, row) { 0.0 } else { height })
}

/// Every cell below `surface` that connects to one of the `from` cells
/// through other such cells: the part of a basin that is under water when
/// the lake stands at that height.
fn flood(
    from: impl IntoIterator<Item = (i64, i64)>,
    surface: f32,
    height: &impl Fn(&(i64, i64)) -> Option<f32>,
) -> HashSet<(i64, i64)> {
    let under = |cell: &(i64, i64)| height(cell).is_some_and(|h| h < surface);
    let mut flooded: HashSet<(i64, i64)> = from.into_iter().filter(under).collect();
    let mut pending: Vec<(i64, i64)> = flooded.iter().copied().collect();
    while let Some((col, row)) = pending.pop() {
        for (dx, dy) in NEIGHBOURS {
            let next = (col + dx, row + dy);
            if under(&next) && flooded.insert(next) {
                pending.push(next);
            }
        }
    }
    flooded
}

/// Finds the cells to raise so that every lake in the outlines is at its
/// surface in a relief grid whose values are heights above sea level.
pub fn find(
    grid: &mut Grid,
    ocean: &OceanMask,
    shapefile: &Path,
    table: &Path,
) -> Result<Vec<Run>, String> {
    let text = std::fs::read_to_string(table).map_err(|e| format!("{}: {e}", table.display()))?;
    let table: Table = toml::from_str(&text).map_err(|e| format!("{}: {e}", table.display()))?;
    let mut unused: HashSet<usize> = (0..table.lake.len()).collect();

    let mut runs = Vec::new();
    let mut filled = Vec::new();
    let mut unexplained = Vec::new();
    for outline in outlines(shapefile)? {
        let inside = cells(&outline, grid);
        if inside.is_empty() {
            continue;
        }
        let Some(relief) = grid.window(bounds(&inside, grid))? else {
            continue;
        };
        let height = |cell: &(i64, i64)| surface_height(&relief, ocean, cell);

        let listed = table.lake.iter().position(|entry| {
            let (col, row) = grid.nearest(entry.at[0], entry.at[1]);
            inside.contains(&(col as i64, row as i64))
        });
        if let Some(n) = listed {
            unused.remove(&n);
        }
        match listed.map(|n| table.lake[n].surface) {
            // The relief is right as it is.
            Some(None) => {}
            // Fill the basin: every cell below the surface that connects
            // to the lake through other such cells is under water.
            // Fill the basin, once every listed outline is known.
            Some(Some(surface)) => filled.push((outline.name, surface, inside, relief)),
            None => {
                let mut core: Vec<f32> = inside
                    .iter()
                    .filter(|&&(col, row)| {
                        (-SHORE..=SHORE).all(|dx| {
                            (-SHORE..=SHORE).all(|dy| inside.contains(&(col + dx, row + dy)))
                        })
                    })
                    .filter_map(height)
                    .collect();
                core.sort_by(f32::total_cmp);
                if core.len() >= JUDGEABLE {
                    let (low, high) = (percentile(&core, 0.05), percentile(&core, 0.95));
                    let floor = low - percentile(&core, 0.01);
                    if percentile(&core, 0.5) - low > FLAT && floor > LEVEL {
                        let &(col, row) = inside.iter().min().unwrap_or(&(0, 0));
                        let (lat, lon) = grid.position(col.max(0) as usize, row.max(0) as usize);
                        unexplained.push(format!(
                            "  {} at {lat:.4}, {lon:.4}: {} cells from {low:.0} to {high:.0} m, \
                             median {:.0} m",
                            if outline.name.is_empty() { "(unnamed)" } else { &outline.name },
                            core.len(),
                            percentile(&core, 0.5),
                        ));
                    }
                }
            }
        }
    }

    // Fill each listed lake's basin to its surface. Where one body of
    // water has several outlines, the fill from one runs into the others;
    // what it must not do is run far beyond all of them.
    let outlined: HashSet<(i64, i64)> = filled.iter().flat_map(|(_, _, inside, _)| inside.iter().copied()).collect();
    for (name, surface, inside, relief) in &filled {
        let height = |cell: &(i64, i64)| surface_height(&relief, ocean, cell);
        let flooded = flood(inside.iter().copied(), *surface, &height);
        let beyond = flooded.difference(&outlined).count();
        if beyond > inside.len() / 2 + 2000 {
            return Err(format!(
                "filling {name} to {surface} m floods {beyond} cells beyond the lake outlines; \
                 is the surface height right?"
            ));
        }
        runs.extend(flooded.into_iter().map(|(col, row)| (row as u32, col as u32, col as u32, *surface)));
    }

    // Lakes the outlines leave out are filled from a point in them.
    let mut unused: Vec<usize> = unused.into_iter().collect();
    unused.sort();
    for n in unused {
        let entry = &table.lake[n];
        let (Some(surface), Some(reach)) = (entry.surface, entry.basin_within) else {
            return Err(format!("no lake outline contains the table's {}", entry.name));
        };
        let [lat, lon] = entry.at;
        let around = Bounds {
            south: lat - reach,
            west: lon - reach,
            north: lat + reach,
            east: lon + reach,
        };
        let relief = grid
            .window(around)?
            .ok_or(format!("{} is off the relief model", entry.name))?;
        let height = |cell: &(i64, i64)| surface_height(&relief, ocean, cell);
        let (col, row) = grid.nearest(lat, lon);
        let flooded = flood([(col as i64, row as i64)], surface, &height);
        // A cell with no relief beside a flooded one is the window's edge.
        let spilled = flooded.iter().any(|&(col, row)| {
            NEIGHBOURS.iter().any(|&(dx, dy)| height(&(col + dx, row + dy)).is_none())
        });
        if flooded.is_empty() || spilled {
            return Err(format!(
                "filling {} to {surface} m from {lat}, {lon} {}",
                entry.name,
                if spilled { "runs beyond its basin_within" } else { "floods nothing" }
            ));
        }
        runs.extend(flooded.into_iter().map(|(col, row)| (row as u32, col as u32, col as u32, surface)));
    }
    if !unexplained.is_empty() {
        unexplained.sort();
        return Err(format!(
            "{} lakes are not flat in the relief model and not in the table of lake surfaces:\n{}",
            unexplained.len(),
            unexplained.join("\n")
        ));
    }
    Ok(runs)
}
