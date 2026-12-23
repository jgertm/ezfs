//! Paints what covers the ground on terrain tiles: `README.md`. Run by
//! `drawn_terrain` (defs.bzl), not by hand.

mod map;
mod paint;
mod styles;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use indexing::links::{link_dir, replace, unlink_pages};
use indexing::pages::{self, Paging};
use road_design::Jurisdiction;
use terrain::TileId;

#[derive(Parser)]
#[command(about)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Share out what an OpenStreetMap file says covers the ground among blocks
    Map {
        /// The OpenStreetMap file
        #[arg(long)]
        osm: PathBuf,
        /// Finest quadtree level of the set
        #[arg(long)]
        leaf: u8,
        /// Whose rules give a road's width where the map does not: "US", "US-CA"
        #[arg(long)]
        jurisdiction: String,
        /// A block's tile, "level,x,y", one for each `--out`
        #[arg(long = "block", required = true)]
        blocks: Vec<String>,
        /// The file of a block's share, in the blocks' order
        #[arg(long = "out", required = true)]
        outs: Vec<PathBuf>,
    },
    /// Copy a block of terrain tiles with the ground's covers in them
    Paint {
        /// The block's directory, named for its tile
        #[arg(long)]
        dir: PathBuf,
        /// Directory to write the copy to
        #[arg(long)]
        out: PathBuf,
        /// A directory of the block's finer ground, a directory for each root
        #[arg(long, requires_all = ["fine_out", "fine_leaf"])]
        fine: Option<PathBuf>,
        /// Directory to write the copy of the finer ground to; its roots' directories are named for it
        #[arg(long)]
        fine_out: Option<PathBuf>,
        /// Finest quadtree level of the finer ground
        #[arg(long)]
        fine_leaf: Option<u8>,
        /// Finest quadtree level of the set
        #[arg(long)]
        leaf: u8,
        /// Quadtree levels the set's index pages are rooted at
        #[arg(long, required = true, value_delimiter = ',')]
        page_levels: Vec<u8>,
        /// The block's share of the map, as `map` wrote it
        #[arg(long)]
        map: PathBuf,
        /// What covers the ground, region by region
        #[arg(long)]
        styles: PathBuf,
        /// The buildings in and about the block (`building::record`)
        buildings: Vec<PathBuf>,
    },
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn block_of(text: &str) -> Result<TileId, String> {
    let numbers: Vec<u32> = text.split(',').map(|n| n.parse().map_err(|e| format!("{text}: {e}"))).collect::<Result<_, _>>()?;
    match numbers[..] {
        [level, x, y] => Ok(TileId { level: level as u8, x, y }),
        _ => Err(format!("{text}: not level,x,y")),
    }
}

/// How far about a block the map and the buildings matter, degrees: at
/// the edge farther from the equator, where a metre is the most of them.
fn pad(block: TileId, leaf: u8) -> f64 {
    let (south, north) = (block.south(), block.south() + block.size());
    paint::pad(leaf, if south.abs() > north.abs() { south } else { north })
}

fn share(osm: &Path, leaf: u8, jurisdiction: &str, blocks: &[String], outs: &[PathBuf]) -> Result<(), String> {
    if blocks.len() != outs.len() {
        return Err("as many --out as --block".into());
    }
    let within = blocks
        .iter()
        .map(|b| block_of(b).map(|b| map::padded(b, pad(b, leaf))))
        .collect::<Result<Vec<_>, _>>()?;
    let all = within.iter().fold([90f64, 180f64, -90f64, -180f64], |a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
    let whole = map::read(&mapfile::Map::open(osm)?, all, Jurisdiction::named(jurisdiction)?)?;
    let items: Vec<_> = within.iter().zip(outs).collect();
    laps::parallel::map_singly(&items, |_, (within, out)| {
        fs::write(out, whole.share(**within).encode()).map_err(|e| format!("{}: {e}", out.display()))
    })
    .into_iter()
    .collect::<Result<(), _>>()?;
    laps::lap("ground: shares written");
    Ok(())
}

/// The tiles in a directory.
fn tiles_in(dir: &Path) -> Result<Vec<TileId>, String> {
    let names = |dir: &Path| -> Result<Vec<String>, String> {
        let mut names = fs::read_dir(dir)
            .and_then(|entries| entries.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned())).collect::<Result<Vec<_>, _>>())
            .map_err(|e| format!("{}: {e}", dir.display()))?;
        names.sort();
        Ok(names)
    };
    let mut tiles = Vec::new();
    for level in names(dir)? {
        for x in names(&dir.join(&level))? {
            for file in names(&dir.join(&level).join(&x))? {
                if let Some(y) = file.strip_suffix(".ter") {
                    tiles.push(block_of(&format!("{level},{x},{y}"))?);
                }
            }
        }
    }
    Ok(tiles)
}

/// Copies a directory of tiles with the covers `levels` have in them,
/// and writes its pages anew.
fn covered(dir: &Path, out: &Path, top: TileId, paging: &Paging, levels: &[paint::Level]) -> Result<usize, String> {
    link_dir(dir, out)?;
    let tiles = tiles_in(dir)?;
    let changed = laps::parallel::map(&tiles, |_, &id| -> Result<bool, String> {
        let mut ground = levels.iter().find(|l| l.holds(id.level)).unwrap_or(&levels[0]).tile(id);
        if ground.iter().all(|&g| g == 0) {
            return Ok(false);
        }
        let path = dir.join(id.path());
        let mut tile = terrain::decode(&read(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        ground.iter_mut().zip(&tile.water).filter(|(_, water)| **water > 0).for_each(|(g, _)| *g = 0);
        if ground.iter().all(|&g| g == 0) {
            return Ok(false);
        }
        tile.ground = ground;
        replace(&out.join(id.path()), &terrain::encode(&tile))?;
        Ok(true)
    })
    .into_iter()
    .collect::<Result<Vec<bool>, _>>()?;
    let count = changed.iter().filter(|&&c| c).count();
    if count > 0 {
        unlink_pages(out)?;
        pages::write(out, top, paging.leaf_level, paging, &HashMap::new())?;
    }
    Ok(count)
}

fn run(args: Args) -> Result<(), String> {
    laps::lap("start");
    match args.command {
        Command::Map { osm, leaf, jurisdiction, blocks, outs } => share(&osm, leaf, &jurisdiction, &blocks, &outs),
        Command::Paint { dir, out, fine, fine_out, fine_leaf, leaf, page_levels, map, styles, buildings } => {
            let block = pages::block_of(&dir).ok_or(format!("{}: not named for a tile", dir.display()))?;
            let map = map::Map::decode(&read(&map)?).map_err(|e| format!("{}: {e}", map.display()))?;
            let styles = styles::parse(&String::from_utf8_lossy(&read(&styles)?)).map_err(|e| format!("{}: {e}", styles.display()))?;
            let within = map::padded(block, pad(block, leaf));
            let plans = buildings
                .iter()
                .map(|path| building::record::decode_buildings(&read(path)?).map_err(|e| format!("{}: {e}", path.display())))
                .collect::<Result<Vec<_>, String>>()?
                .concat();
            let plans = laps::parallel::map(&plans, |_, b| paint::Plan::new(b)).into_iter().filter(|p| p.reaches(within)).collect::<Vec<_>>();
            laps::lap("ground: read");
            let finest = paint::finest(block, leaf, &paint::Sources::new(&map, &plans, &styles));
            let levels = paint::levels(finest, block);
            let paging = Paging { page_levels: &page_levels, leaf_level: leaf, extension: "ter" };
            let count = covered(&dir, &out, block, &paging, &levels)?;
            eprintln!("{}: {count} tiles with covers", out.display());
            if let (Some(fine), Some(fine_out), Some(fine_leaf)) = (fine, fine_out, fine_leaf) {
                fs::create_dir_all(&fine_out).map_err(|e| format!("{}: {e}", fine_out.display()))?;
                let name = fine_out.file_name().ok_or("--fine-out has no name")?.to_string_lossy().into_owned();
                for entry in fs::read_dir(&fine).map_err(|e| format!("{}: {e}", fine.display()))? {
                    let from = entry.map_err(|e| format!("{}: {e}", fine.display()))?.path();
                    let root = pages::block_of(&from).ok_or(format!("{}: not named for a tile", from.display()))?;
                    let to = fine_out.join(format!("{name}_{}_{}_{}", root.level, root.x, root.y));
                    let paging = Paging { page_levels: &[root.level], leaf_level: fine_leaf, extension: "ter" };
                    covered(&from, &to, root, &paging, &levels[..1])?;
                }
            }
            laps::lap("ground: tiles written");
            Ok(())
        }
    }
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("ground: {message}");
            ExitCode::FAILURE
        }
    }
}
