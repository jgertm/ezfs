//! Cuts landmarks' carves (`terrain::Carve`) into a block of tiles that
//! is already built, writing a copy of the block in which only the
//! tiles a carve reaches differ, the rest linked to the block's own.
//!
//! - *The leaves.* Each sample of the finest level inside a carve's
//!   outlines takes the carve's height; within its shoulder, a blend of
//!   the two by a smoothstep of the distance to the nearest sample
//!   inside, metres. A sample that is water is left, but where a carve
//!   of nodes raises it: there it becomes dry land, as a road's
//!   embankment out of the water. A sample is a pure
//!   function of where it is, its height before and the carve, so the
//!   two tiles that share an edge sample carve it alike.
//! - *The levels above.* A coarser level is made from the finer as
//!   `raster::halve` makes it: each sample the 1, 2, 1 blend of the 3 by
//!   3 finer samples about it. Only the samples whose finer samples
//!   changed are made again, from the finer tiles as they now are; every
//!   other sample, and every tile no carve reaches, is left as built, to
//!   the byte.
//! - *The pages* of the block are written again, from its files.
//!
//! A carve of outlines that reaches the edge of its block at the finest
//! level would need the neighbouring block's samples: the step fails and
//! names it. A carve of nodes (`CarveSurface::Nodes`) is read by every
//! block, and carves an edge sample alike in both. A coarser sample on a
//! block's edge is kept as built: the blend that makes it would need the
//! neighbour's finer samples, and both blocks keep it alike.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use terrain::{Carve, GRID, Tile, TileId, UNIT, metres_per_degree};

use crate::pages::{self, Paging};

const CELLS: i64 = (GRID - 1) as i64;

/// The tiles of the block being carved, by id, as they are read and
/// changed; and which changed.
struct Tiles<'a> {
    dir: &'a Path,
    block: TileId,
    loaded: HashMap<TileId, Option<Tile>>,
    changed: HashSet<TileId>,
}

impl Tiles<'_> {
    fn tile(&mut self, id: TileId) -> Result<Option<&mut Tile>, String> {
        if !self.loaded.contains_key(&id) {
            let path = self.dir.join(id.path());
            let tile = match fs::read(&path) {
                Ok(bytes) => Some(terrain::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))?),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(format!("{}: {e}", path.display())),
            };
            self.loaded.insert(id, tile);
        }
        Ok(self.loaded.get_mut(&id).and_then(|t| t.as_mut()))
    }

    /// The tiles of `level` that hold the world sample `(x, y)`, and
    /// where in each: one, or two or four on an edge or a corner.
    fn holders(level: u8, x: i64, y: i64) -> Vec<(TileId, usize, usize)> {
        let side = |v: i64| {
            let t = v.div_euclid(CELLS);
            let mut out = vec![(t, (v - t * CELLS) as usize)];
            if v.rem_euclid(CELLS) == 0 {
                out.push((t - 1, CELLS as usize));
            }
            out
        };
        let mut out = Vec::new();
        for (tx, i) in side(x) {
            for &(ty, j) in &side(y) {
                if tx >= 0 && ty >= 0 && tx < (2i64 << level) && ty < (1i64 << level) {
                    out.push((TileId { level, x: tx as u32, y: ty as u32 }, i, j));
                }
            }
        }
        out
    }

    /// Whether a world sample of `level` lies within the block, edges
    /// included.
    fn within(&self, level: u8, x: i64, y: i64) -> bool {
        let span = CELLS << (level - self.block.level);
        let (west, south) = (self.block.x as i64 * span, self.block.y as i64 * span);
        (west..=west + span).contains(&x) && (south..=south + span).contains(&y)
    }

    fn on_edge(&self, level: u8, x: i64, y: i64) -> bool {
        let span = CELLS << (level - self.block.level);
        let (west, south) = (self.block.x as i64 * span, self.block.y as i64 * span);
        x == west || x == west + span || y == south || y == south + span
    }

    /// A sample's height and water, in quanta and 0 to 255.
    fn get(&mut self, level: u8, x: i64, y: i64) -> Result<(i32, u8), String> {
        for (id, i, j) in Self::holders(level, x, y) {
            if let Some(tile) = self.tile(id)? {
                return Ok((tile.heights[j * GRID + i], tile.water[j * GRID + i]));
            }
        }
        Err(format!("no tile of level {level} holds sample {x}, {y} in block {}/{}/{}", self.block.level, self.block.x, self.block.y))
    }

    /// Makes a sample dry land in every tile that holds it.
    fn dry(&mut self, level: u8, x: i64, y: i64) -> Result<(), String> {
        for (id, i, j) in Self::holders(level, x, y) {
            if let Some(tile) = self.tile(id)? {
                if tile.water[j * GRID + i] != 0 {
                    tile.water[j * GRID + i] = 0;
                    self.changed.insert(id);
                }
            }
        }
        Ok(())
    }

    /// Sets a sample's height in every tile that holds it.
    fn set(&mut self, level: u8, x: i64, y: i64, quanta: i32) -> Result<(), String> {
        for (id, i, j) in Self::holders(level, x, y) {
            if let Some(tile) = self.tile(id)? {
                if tile.heights[j * GRID + i] != quanta {
                    tile.heights[j * GRID + i] = quanta;
                    self.changed.insert(id);
                }
            }
        }
        Ok(())
    }
}

/// The block's files under `to`, each a hard link to the file in `from`:
/// no byte is copied, and a tile the carve leaves is the same file. Across
/// mounts, where a link cannot go, each is a copy. A
/// file the carve writes is first unlinked (`replace`), so that the
/// block it came from is never written through its link.
fn link_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| format!("{}: {e}", from.display()))?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if source.is_dir() {
            link_dir(&source, &target)?;
        } else {
            // The file itself, not the link to it an action is given.
            let real = fs::canonicalize(&source).map_err(|e| format!("{}: {e}", source.display()))?;
            match fs::hard_link(&real, &target) {
                Ok(()) => {}
                // A sandbox can give the input on another mount, where
                // no link can reach: a copy has the same bytes.
                Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                    fs::copy(&real, &target).map_err(|e| format!("{}: {e}", real.display()))?;
                }
                Err(e) => return Err(format!("{}: {e}", real.display())),
            }
        }
    }
    Ok(())
}

/// Writes a file in place of the link `link_dir` made there.
fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", path.display())),
    }
    fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Every index page under `dir`, unlinked, for `pages::write` to write
/// anew.
fn unlink_pages(dir: &Path) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.is_dir() {
            unlink_pages(&path)?;
        } else if path.extension().is_some_and(|e| e == "page") {
            fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// Which samples of the window `x0..=x1`, `y0..=y1` of the lattice of
/// `step` degrees are inside the area's outlines, row by row from the
/// south: `CarveArea::inside` of each, by the even-odd crossings of each
/// ring along each row.
fn inside_mask(area: &terrain::CarveArea, step: f64, x0: i64, x1: i64, y0: i64, y1: i64) -> Vec<bool> {
    let (columns, rows) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let lon = |x: i64| x as f64 * step - 180.0;
    let mut inside = vec![false; rows * columns];
    for r in 0..rows {
        let lat = (y0 + r as i64) as f64 * step - 90.0;
        for span in area.spans(lat) {
            let first = ((span[0] + 180.0) / step).floor() as i64;
            for x in first.max(x0)..=x1 {
                let at = lon(x);
                if at >= span[1] {
                    break;
                }
                if at >= span[0] {
                    inside[r * columns + (x - x0) as usize] = true;
                }
            }
        }
    }
    inside
}

/// The samples of `level`'s lattice an area reaches, as world sample
/// indices from the antimeridian and the south pole, with how much of
/// the carve each takes and the carve's height there: 1 inside the
/// outlines; within the shoulder a smoothstep of the distance to the
/// nearest sample inside, metres. A pure function of the area and the
/// sample's place, so two tiles that share a sample carve it alike.
pub fn reach(area: &terrain::CarveArea, level: u8) -> Vec<(i64, i64, f64, f64)> {
    let step = TileId::size_at(level) / CELLS as f64;
    let [south, west, north, east] = area.bounds();
    let (x0, x1) = (((west + 180.0) / step).floor() as i64, ((east + 180.0) / step).ceil() as i64);
    let (y0, y1) = (((south + 90.0) / step).floor() as i64, ((north + 90.0) / step).ceil() as i64);
    let (columns, rows) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let inside = inside_mask(area, step, x0, x1, y0, y1);
    let (per_lat, per_lon) = metres_per_degree(0.5 * (south + north));
    let (dy, dx) = (step * per_lat, step * per_lon);
    let reach = (area.shoulder / dx.min(dy)).ceil() as i64;
    let mut out = Vec::new();
    for r in 0..rows as i64 {
        for c in 0..columns as i64 {
            let weight = if inside[(r as usize) * columns + c as usize] {
                1.0
            } else {
                // The distance to the nearest sample inside.
                let mut nearest = f64::MAX;
                for j in (r - reach).max(0)..=(r + reach).min(rows as i64 - 1) {
                    for i in (c - reach).max(0)..=(c + reach).min(columns as i64 - 1) {
                        if inside[j as usize * columns + i as usize] {
                            nearest = nearest.min((((i - c) as f64 * dx).powi(2) + ((j - r) as f64 * dy).powi(2)).sqrt());
                        }
                    }
                }
                if nearest >= area.shoulder {
                    continue;
                }
                let t = 1.0 - nearest / area.shoulder;
                t * t * (3.0 - 2.0 * t)
            };
            let (x, y) = (x0 + c, y0 + r);
            if let Some(height) = area.surface.height(y as f64 * step - 90.0, x as f64 * step - 180.0) {
                out.push((x, y, weight, height));
            }
        }
    }
    out
}

/// What carving a block did: samples changed at each level, tiles
/// written.
pub struct Carved {
    pub samples: Vec<(u8, usize)>,
    pub tiles: usize,
}

pub fn carve(dir: &Path, leaf: u8, paging: &Paging, carves: &[Carve], out: &Path) -> Result<Carved, String> {
    let block = pages::block_of(dir).ok_or(format!("{}: not named for a tile", dir.display()))?;
    link_dir(dir, out)?;
    laps::lap("carve: the block linked");
    let mut tiles = Tiles { dir: out, block, loaded: HashMap::new(), changed: HashSet::new() };
    let (block_south, block_west) = (block.south(), block.west());
    let block_size = block.size();

    // The leaves.
    let mut changed: HashSet<(i64, i64)> = HashSet::new();
    for carve in carves {
        for area in &carve.areas {
            let [south, west, north, east] = area.bounds();
            if north < block_south || south > block_south + block_size || east < block_west || west > block_west + block_size {
                continue;
            }
            if let terrain::CarveSurface::Nodes { level, x, y, heights } = &area.surface {
                if *level != leaf {
                    return Err(format!("{}: nodes of level {level}, not the leaf's, {leaf}", carve.name));
                }
                // Each sample the carve lists; one on the block's edge too,
                // which the neighbouring block carves alike.
                for ((&x, &y), &mm) in x.iter().zip(y).zip(heights) {
                    if !tiles.within(leaf, x, y) {
                        continue;
                    }
                    let (before, water) = tiles.get(leaf, x, y)?;
                    let after = (mm as f64 / 1000.0 / UNIT).round() as i32;
                    // Under water, a node raises the ground out of it
                    // or leaves the water as it is.
                    if water > 0 && after <= before {
                        continue;
                    }
                    if water > 0 {
                        tiles.dry(leaf, x, y)?;
                    }
                    if after != before {
                        tiles.set(leaf, x, y, after)?;
                        changed.insert((x, y));
                    }
                }
                continue;
            }
            let area = area.coarsened(carve.level.saturating_sub(leaf));
            for (x, y, weight, height) in reach(&area, leaf) {
                if !tiles.within(leaf, x, y) {
                    continue;
                }
                let (before, water) = tiles.get(leaf, x, y)?;
                if water > 0 {
                    continue;
                }
                let after = ((weight * height + (1.0 - weight) * before as f64 * UNIT) / UNIT).round() as i32;
                if after != before {
                    if tiles.on_edge(leaf, x, y) {
                        return Err(format!("{}: reaches the edge of block {}/{}/{}", carve.name, block.level, block.x, block.y));
                    }
                    tiles.set(leaf, x, y, after)?;
                    changed.insert((x, y));
                }
            }
        }
    }
    let mut samples = vec![(leaf, changed.len())];
    laps::lap("carve: the leaves");

    // The levels above, as `raster::halve` makes them.
    for level in (block.level..leaf).rev() {
        let mut coarse: Vec<(i64, i64)> = changed
            .iter()
            .flat_map(|&(x, y)| {
                // The coarse samples whose 3 by 3 finer ones hold (x, y).
                let near = |v: i64| [(v - 1).div_euclid(2), v.div_euclid(2), (v + 1).div_euclid(2)];
                near(x).into_iter().flat_map(move |cx| near(y).into_iter().map(move |cy| (cx, cy)))
            })
            .filter(|&(cx, cy)| [-1, 0, 1].iter().any(|dx| [-1, 0, 1].iter().any(|dy| changed.contains(&(2 * cx + dx, 2 * cy + dy)))))
            .collect();
        coarse.sort_unstable();
        coarse.dedup();
        let blend = |a: f32, b: f32, c: f32| (a + 2.0 * b + c) / 4.0;
        let mut next = HashSet::new();
        for &(x, y) in &coarse {
            // A coarse sample on the block's edge needs the neighbouring
            // block's finer samples: it is kept as built, in both blocks.
            if tiles.on_edge(level, x, y) {
                continue;
            }
            let mut fine = [[0f32; 3]; 3];
            for (j, dy) in [-1i64, 0, 1].iter().enumerate() {
                for (i, dx) in [-1i64, 0, 1].iter().enumerate() {
                    fine[j][i] = (tiles.get(level + 1, 2 * x + dx, 2 * y + dy)?.0 as f64 * UNIT) as f32;
                }
            }
            let line = |row: [f32; 3]| blend(row[0], row[1], row[2]);
            let metres = blend(line(fine[0]), line(fine[1]), line(fine[2]));
            let quanta = (metres as f64 / UNIT).round() as i32;
            if quanta != tiles.get(level, x, y)?.0 {
                tiles.set(level, x, y, quanta)?;
                next.insert((x, y));
            }
        }
        samples.push((level, next.len()));
        changed = next;
    }
    laps::lap("carve: the levels above");

    let mut written: Vec<TileId> = tiles.changed.iter().copied().collect();
    written.sort();
    // Each changed tile, on every core: its step chosen anew from its
    // heights as carved, and those inside it rounded to it; its edges,
    // which its neighbours share, stay as carved.
    let mut changed: Vec<Tile> = written.iter().map(|id| tiles.loaded.remove(id).flatten().expect("a changed tile is loaded")).collect();
    for tile in &mut changed {
        tile.quantise_to(terrain::FINE_GRADE);
    }
    let encoded = laps::parallel::map(&changed, |_, tile| terrain::encode(tile));
    for (id, bytes) in written.iter().zip(&encoded) {
        replace(&out.join(id.path()), bytes)?;
    }
    laps::lap("carve: tiles written");
    if !written.is_empty() {
        unlink_pages(out)?;
        pages::write(out, block, leaf, paging, &HashMap::new())?;
    }
    laps::lap("carve: pages written");
    Ok(Carved { samples, tiles: written.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_crossings_are_the_inside_test() {
        // Every sample of a ragged ring's box, by the scanline above
        // against `CarveArea::inside` point by point.
        let ring: Vec<[f64; 2]> = (0..40)
            .map(|k| {
                let a = k as f64 / 40.0 * std::f64::consts::TAU;
                let r = 0.004 * (1.0 + 0.3 * (5.0 * a).sin());
                [37.6 + r * a.sin(), -122.38 + r * a.cos()]
            })
            .collect();
        let area = terrain::CarveArea { outlines: vec![ring], shoulder: 0.0, surface: terrain::CarveSurface::Plane { lat: 37.6, lon: -122.38, height: 0.0, east: 0.0, north: 0.0 } };
        let step = TileId::size_at(13) / CELLS as f64;
        let [south, west, north, east] = area.bounds();
        let (x0, x1) = (((west + 180.0) / step).floor() as i64, ((east + 180.0) / step).ceil() as i64);
        let (y0, y1) = (((south + 90.0) / step).floor() as i64, ((north + 90.0) / step).ceil() as i64);
        let mask = inside_mask(&area, step, x0, x1, y0, y1);
        let columns = (x1 - x0 + 1) as usize;
        let mut count = 0;
        for (n, &m) in mask.iter().enumerate() {
            let (x, y) = (x0 + (n % columns) as i64, y0 + (n / columns) as i64);
            assert_eq!(m, area.inside(y as f64 * step - 90.0, x as f64 * step - 180.0), "sample {x}, {y}");
            count += m as usize;
        }
        assert!(count > 100, "{count}");
    }

    #[test]
    fn an_edge_sample_is_held_by_both_tiles() {
        let holders = Tiles::holders(13, 256 * 5, 256 * 7 + 3);
        let ids: Vec<(u32, u32, usize, usize)> = holders.iter().map(|(id, i, j)| (id.x, id.y, *i, *j)).collect();
        assert_eq!(ids, vec![(5, 7, 0, 3), (4, 7, 256, 3)]);
        assert_eq!(Tiles::holders(13, 256 * 5, 256 * 7).len(), 4);
        assert_eq!(Tiles::holders(13, 256 * 5 + 1, 256 * 7 + 1).len(), 1);
    }

    #[test]
    fn a_coarse_sample_is_halve_s_blend() {
        // halve's 1, 2, 1 weights: a lone metre at the centre of the
        // finer 3 by 3 comes to a quarter of a metre.
        let blend = |a: f32, b: f32, c: f32| (a + 2.0 * b + c) / 4.0;
        let fine = [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.0]];
        let line = |row: [f32; 3]| blend(row[0], row[1], row[2]);
        assert_eq!(blend(line(fine[0]), line(fine[1]), line(fine[2])), 0.25);
    }
}
