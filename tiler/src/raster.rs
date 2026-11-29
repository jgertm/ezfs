//! Heights on the global sample grid of one quadtree level, for a block
//! of tiles and a margin around it.

use std::fs;
use std::path::Path;
use std::rc::Rc;

use terrain::{GRID, Tile, TileId};

use crate::elevation::Elevation;
use crate::hydro::{self, Lattice};
use crate::shore::Shore;
use crate::source::Bounds;

const CELLS: usize = GRID - 1;

/// A square of heights covering the tile `block` at `level`'s sample
/// spacing, plus `margin` samples on every side. Row 0 is the southern
/// margin; samples run west to east.
pub struct Raster {
    pub block: TileId,
    pub level: u8,
    pub margin: usize,
    pub side: usize,
    /// Heights above the ellipsoid, m.
    pub data: Vec<f32>,
    /// Fraction of water, 0 to 1.
    pub water: Vec<f32>,
}

fn margin(block: TileId, level: u8) -> usize {
    1 << (level - block.level)
}

fn side(block: TileId, level: u8) -> usize {
    (CELLS << (level - block.level)) + 2 * margin(block, level) + 1
}

/// The ground a block's raster covers at `level`, margin included.
pub fn bounds(block: TileId, level: u8) -> Bounds {
    let reach = margin(block, level) as f64 * TileId::size_at(level) / CELLS as f64;
    Bounds {
        south: block.south() - reach,
        west: block.west() - reach,
        north: block.south() + block.size() + reach,
        east: block.west() + block.size() + reach,
    }
}

/// Samples elevation data onto the grid of `level`. Every sample must
/// get a height. With a shore, what is water is worked out from it and
/// the heights (`hydro`); without, it is what the elevation data says.
pub fn sample(block: TileId, level: u8, elevation: &dyn Elevation, shore: Option<&Shore>) -> Result<Raster, String> {
    let (margin, side) = (margin(block, level), side(block, level));
    let step = TileId::size_at(level) / CELLS as f64;
    // Positions come from whole-world sample indices, so two blocks
    // compute a shared sample from exactly the same coordinates. The
    // margin may reach past the antimeridian, where longitudes carry on
    // beyond 180, or past a pole, where the pole's own height stands in.
    let span = (CELLS as i64) << (level - block.level);
    let position = |tile_index: u32, n: usize| {
        (tile_index as i64 * span + n as i64 - margin as i64) as f64 * step
    };
    let lons: Vec<f64> = (0..side).map(|col| position(block.x, col) - 180.0).collect();

    let mut data = Vec::with_capacity(side * side);
    let mut water = Vec::with_capacity(side * side);
    let mut sea = Vec::with_capacity(side * side);
    let mut surveyed = Vec::with_capacity(side * side);
    for row in 0..side {
        let lat = (position(block.y, row) - 90.0).clamp(-90.0, 90.0);
        let surface = elevation.row(lat, &lons)?;
        if let Some(col) = surface.heights.iter().position(|h| h.is_nan()) {
            return Err(format!("no elevation data at {lat}, {}", lons[col]));
        }
        data.extend(surface.heights);
        water.extend(surface.water);
        sea.extend(surface.sea);
        surveyed.extend(surface.surveyed);
    }
    if let Some(shore) = shore {
        let lattice = Lattice {
            step,
            col: block.x as i64 * span - margin as i64,
            row: block.y as i64 * span - margin as i64,
            side,
        };
        let surface = hydro::surface(shore, &lattice, data, &water, &sea, &surveyed)?;
        (data, water) = (surface.heights, surface.water);
    }
    Ok(Raster {
        block,
        level,
        margin,
        side,
        data,
        water,
    })
}

/// Assembles the raster of `block` at `level` from tiles already built at
/// that level: the block's own, and its neighbours' for the margin. The
/// world wraps round in longitude; where there is no neighbour, as at the
/// poles or the edge of a tile set, the block's own edge stands in.
pub fn stitch(block: TileId, level: u8, tile: impl Fn(TileId) -> Option<Rc<Tile>>) -> Result<Raster, String> {
    let (margin, side) = (margin(block, level), side(block, level));
    let span = (CELLS as i64) << (level - block.level);
    let world_width = (CELLS as i64) << (level + 1);
    let (west, south) = (block.x as i64 * span, block.y as i64 * span);

    // The height at whole-world sample indices. A sample on a tile edge
    // belongs to the tiles on both sides, which hold the same height, so
    // take it from whichever exists.
    let cells = CELLS as i64;
    let at = |x: i64, y: i64| {
        let x = x.rem_euclid(world_width);
        let either_side = |v: i64| {
            let after = v.div_euclid(cells);
            [Some(after), (v % cells == 0).then_some(after - 1)]
        };
        either_side(x)
            .into_iter()
            .flatten()
            .flat_map(|tx| either_side(y).into_iter().flatten().map(move |ty| (tx, ty)))
            .filter(|&(_, ty)| ty >= 0)
            .find_map(|(tx, ty)| {
                let id = TileId {
                    level,
                    x: tx.rem_euclid(world_width / cells) as u32,
                    y: ty as u32,
                };
                // The world's east edge is its west edge again.
                let column = if tx < 0 { cells } else { x - tx * cells };
                let row = (y - ty * cells) as usize;
                tile(id).map(|t| (t.at(column as usize, row) as f32, t.water_at(column as usize, row) as f32))
            })
    };

    let mut data = Vec::with_capacity(side * side);
    let mut water = Vec::with_capacity(side * side);
    for row in 0..side {
        let y = south + row as i64 - margin as i64;
        for col in 0..side {
            let x = west + col as i64 - margin as i64;
            let inside = |v: i64, low: i64| v.clamp(low, low + span);
            let (height, wet) = (y >= 0)
                .then(|| at(x, y))
                .flatten()
                .or_else(|| at(inside(x, west), inside(y, south)))
                .ok_or(format!("no tile at level {level} for sample {x}, {y}"))?;
            data.push(height);
            water.push(wet);
        }
    }
    Ok(Raster {
        block,
        level,
        margin,
        side,
        data,
        water,
    })
}

/// The raster one level up: every other sample, each smoothed with its
/// neighbours so that detail too fine for the coarser grid is averaged
/// away instead of aliasing.
pub fn halve(fine: &Raster) -> Raster {
    let level = fine.level - 1;
    let side = side(fine.block, level);
    // Weights 1, 2, 1 around the centre; the outermost samples have no
    // neighbour beyond them and reuse the edge.
    let blend = |a: f32, b: f32, c: f32| (a + 2.0 * b + c) / 4.0;
    let around = |n: usize| (n.saturating_sub(1), n, (n + 1).min(fine.side - 1));
    let smooth = |values: &[f32]| {
        let at = |col: usize, row: usize| values[row * fine.side + col];
        let mut coarse = Vec::with_capacity(side * side);
        for row in 0..side {
            let (south, middle, north) = around(2 * row);
            coarse.extend((0..side).map(|col| {
                let (west, centre, east) = around(2 * col);
                let line = |row: usize| blend(at(west, row), at(centre, row), at(east, row));
                blend(line(south), line(middle), line(north))
            }));
        }
        coarse
    };
    Raster {
        block: fine.block,
        level,
        margin: margin(fine.block, level),
        side,
        data: smooth(&fine.data),
        water: smooth(&fine.water),
    }
}

impl Raster {
    /// The tiles of the block at this raster's level, held to steps of
    /// `grade` of their spacing.
    pub fn tiles(&self, grade: f64) -> impl Iterator<Item = Tile> + '_ {
        let span = 1u32 << (self.level - self.block.level);
        self.block.descendants(self.level).map(move |id| {
            let col = (id.x - self.block.x * span) as usize * CELLS + self.margin;
            let row = (id.y - self.block.y * span) as usize * CELLS + self.margin;
            let window = |values: &'_ [f32]| {
                (0..GRID)
                    .flat_map(|j| {
                        let start = (row + j) * self.side + col;
                        values[start..start + GRID].iter().copied()
                    })
                    .collect::<Vec<f32>>()
            };
            Tile::new_to(id, window(&self.data), window(&self.water), grade)
        })
    }
}

/// Writes every tile of a raster's level, then of each level above it up
/// to `top`, each held to steps of `grade` of its spacing (`Tile::quantise_to`).
pub fn write_levels(mut raster: Raster, top: u8, grade: f64, out: &Path) -> Result<(), String> {
    loop {
        // Packing and deflating the tiles is half a block's work: on
        // every core, written in order.
        let tiles: Vec<_> = raster.tiles(grade).collect();
        laps::lap(&format!("level {}: the tiles made", raster.level));
        let files = laps::parallel::map(&tiles, |_, tile| terrain::encode(tile));
        laps::lap(&format!("level {}: encoded", raster.level));
        for (tile, file) in tiles.iter().zip(&files) {
            let path = out.join(tile.id.path());
            path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&path, file)).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        laps::lap(&format!("level {}: written", raster.level));
        if raster.level == top {
            return Ok(());
        }
        raster = halve(&raster);
        laps::lap(&format!("level {}: halved", raster.level));
    }
}

