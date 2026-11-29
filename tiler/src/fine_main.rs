//! Ground finer than a set's leaf where a carve needs it (`_fine` in
//! `//terrain:tiles.bzl`): a set of its own under one block of the set,
//! its roots one level below the set's leaf.
//!
//! - *Its roots* are the tiles one level below the leaf that the
//!   outlines and shoulder of a carve finer than the leaf reach
//!   (`terrain::Carve::level`); each is a directory of its own,
//!   `<set>_<level>_<x>_<y>`, as a block is, with its index page, and
//!   the set is every one of them (`roots_from` in the index's layout,
//!   `tiler/src/index.rs`).
//! - *Its finest level* under a root is the finest level a carve
//!   reaching the root asks for. Its samples there are the set's ground
//!   as the page draws it, on the triangles of the leaf tile
//!   (`terrain::Surface::height`, and the water bilinearly), carved as
//!   `tiler carve` carves a leaf (`carve::reach`): the carve's grid
//!   coarsened to that level if it is finer. The levels between are
//!   halved from it (`raster::halve`), and each tile is held to the fine
//!   grade (`terrain::FINE_GRADE`), its edges to the unit.
//! - *Its edges* with the set: a root is reached by the carve's shoulder
//!   at most, and the samples of its edge that no carve reaches are on
//!   the leaf's triangles, the line the leaf's own tile draws there.
//!
//! A binary of its own: it reads the ground between samples as the page
//! does (`//terrain`), which what cuts the set's blocks does not, so that
//! a change to how the ground is read cuts no block again.

mod carve;
mod elevation;
mod hydro;
mod pages;
mod raster;
mod shore;
mod source;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use terrain::{Carve, GRID, Surface, Tile, TileId};

use elevation::{Elevation, Row};
use pages::Paging;

/// The finest level a fine set holds: the finest a carve may ask for.
const FINEST: u8 = 15;

#[derive(Parser)]
#[command(about = "Cuts tiles finer than a set's leaf where its carves need them")]
struct Cli {
    /// The set's block as cut, before its carves: `<name>_<level>_<x>_<y>`
    #[arg(long)]
    ground: PathBuf,
    /// The set's finest level
    #[arg(long)]
    leaf: u8,
    /// The fine set's name: its roots' directories are `<name>_<level>_<x>_<y>`
    #[arg(long)]
    name: String,
    /// The directory to write the roots' directories into
    #[arg(long)]
    out: PathBuf,
    /// The carves of the block (`terrain::Carve`); those no finer than the leaf are passed over
    carves: Vec<PathBuf>,
}

/// The set's leaves of one block, read as they are asked about.
struct Leaves {
    dir: PathBuf,
    block: TileId,
    leaf: u8,
    loaded: std::cell::RefCell<HashMap<TileId, Option<std::rc::Rc<Tile>>>>,
}

impl Leaves {
    fn tile(&self, id: TileId) -> Result<std::rc::Rc<Tile>, String> {
        if id.ancestor(self.block.level) != self.block {
            return Err(format!("the fine ground reaches past block {}/{}/{}", self.block.level, self.block.x, self.block.y));
        }
        let mut loaded = self.loaded.borrow_mut();
        if !loaded.contains_key(&id) {
            let path = self.dir.join(id.path());
            let tile = fs::read(&path).ok().map(|bytes| terrain::decode(&bytes).map(std::rc::Rc::new).map_err(|e| format!("{}: {e}", path.display()))).transpose()?;
            loaded.insert(id, tile);
        }
        loaded[&id].clone().ok_or(format!("{}: no tile {}", self.dir.display(), id.path()))
    }
}

impl Elevation for Leaves {
    fn row(&self, lat: f64, lons: &[f64]) -> Result<Row, String> {
        let mut row = Row { heights: Vec::with_capacity(lons.len()), water: Vec::with_capacity(lons.len()), sea: vec![0.0; lons.len()], surveyed: vec![true; lons.len()] };
        for &lon in lons {
            let tile = self.tile(TileId::containing(self.leaf, lat, lon))?;
            row.heights.push(tile.height(lat, lon) as f32);
            row.water.push(tile.water(lat, lon) as f32);
        }
        Ok(row)
    }
}

fn run(cli: Cli) -> Result<(), String> {
    let block = pages::block_of(&cli.ground).ok_or(format!("{}: not named for a tile", cli.ground.display()))?;
    let carves: Vec<Carve> = cli
        .carves
        .iter()
        .map(|path| {
            let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            Carve::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
        })
        .collect::<Result<_, _>>()?;
    let root_level = cli.leaf + 1;
    // Each root, and the finest level a carve reaching it asks for.
    let mut roots: BTreeMap<TileId, u8> = BTreeMap::new();
    for carve in carves.iter().filter(|c| c.level > cli.leaf) {
        if carve.level > FINEST {
            return Err(format!("{}: asks for level {}, finer than {FINEST}", carve.name, carve.level));
        }
        for area in &carve.areas {
            let [south, west, north, east] = area.bounds();
            let (sw, ne) = (TileId::containing(root_level, south, west), TileId::containing(root_level, north, east));
            for x in sw.x..=ne.x {
                for y in sw.y..=ne.y {
                    let level = roots.entry(TileId { level: root_level, x, y }).or_insert(carve.level);
                    *level = (*level).max(carve.level);
                }
            }
        }
    }
    fs::create_dir_all(&cli.out).map_err(|e| format!("{}: {e}", cli.out.display()))?;
    let leaves = Leaves { dir: cli.ground.clone(), block, leaf: cli.leaf, loaded: Default::default() };
    let paging = Paging { page_levels: &[root_level], leaf_level: FINEST, extension: "ter" };
    for (&root, &finest) in &roots {
        let mut raster = raster::sample(root, finest, &leaves, None)?;
        let span = ((GRID - 1) as i64) << (finest - root.level);
        let (west, south) = (root.x as i64 * span - raster.margin as i64, root.y as i64 * span - raster.margin as i64);
        for carve in carves.iter().filter(|c| c.level > cli.leaf) {
            for area in &carve.areas {
                let area = area.coarsened(carve.level.saturating_sub(finest));
                for (x, y, weight, height) in carve::reach(&area, finest) {
                    let (col, row) = (x - west, y - south);
                    if col < 0 || row < 0 || col >= raster.side as i64 || row >= raster.side as i64 {
                        continue;
                    }
                    let n = row as usize * raster.side + col as usize;
                    // A sample that is water is not carved, as in the
                    // leaf's tile: a share of 1 in 255 or more.
                    if raster.water[n] >= 0.5 / 255.0 {
                        continue;
                    }
                    raster.data[n] = (weight * height + (1.0 - weight) * raster.data[n] as f64) as f32;
                }
            }
        }
        let dir = cli.out.join(format!("{}_{}_{}_{}", cli.name, root.level, root.x, root.y));
        raster::write_levels(raster, root.level, terrain::FINE_GRADE, &dir)?;
        pages::write(&dir, root, FINEST, &paging, &HashMap::new())?;
    }
    eprintln!("{}: {} roots: {:?}", cli.name, roots.len(), roots.iter().map(|(r, l)| format!("{}/{}/{} to {l}", r.level, r.x, r.y)).collect::<Vec<_>>());
    Ok(())
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("tiler fine: {message}");
            ExitCode::FAILURE
        }
    }
}
