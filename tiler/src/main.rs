//! Builds the simulation's terrain data from published source data.

mod elevation;
mod geoid;
mod ocean;
mod preview;
mod raster;
mod source;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

use clap::{Parser, Subcommand, ValueEnum};
use terrain::{Geoid, Tile, TileId};

use elevation::{Elevation, Nad83Navd88, Wgs84Egm2008};
use ocean::OceanMask;
use raster::Raster;
use source::{Bounds, Source};

#[derive(Parser)]
#[command(about = "Builds the simulation's terrain data from published source data")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build one quadtree tile and every tile below it, down to a leaf level
    Block {
        /// Quadtree level of the block's top tile
        #[arg(long)]
        level: u8,
        /// The top tile's column, counted east from the antimeridian
        #[arg(long)]
        x: u32,
        /// The top tile's row, counted north from the south pole
        #[arg(long)]
        y: u32,
        /// Finest quadtree level to build
        #[arg(long)]
        leaf: u8,
        /// The datums the source elevation data is in
        #[arg(long, value_enum)]
        datum: Datum,
        /// GeoTIFF of the EGM2008 geoid model: sea level above the WGS 84 ellipsoid
        #[arg(long)]
        egm2008: PathBuf,
        /// GeoTIFF of the GEOID18 geoid model; needed for nad83-navd88 sources
        #[arg(long)]
        geoid18: Option<PathBuf>,
        /// Ocean mask of the source, from `ocean`; needed for a wgs84-egm2008 source
        #[arg(long)]
        ocean: Option<PathBuf>,
        /// GeoTIFF of a global relief model in wgs84-egm2008, used where the sources have no data
        #[arg(long, requires = "fallback_ocean")]
        fallback: Option<PathBuf>,
        /// Ocean mask of the fallback relief model
        #[arg(long)]
        fallback_ocean: Option<PathBuf>,
        /// Directory to write tiles into, at their tile paths
        #[arg(long)]
        out: PathBuf,
        /// GeoTIFF elevation models covering the block
        sources: Vec<PathBuf>,
    },
    /// Build the levels above a set's blocks from the blocks' top tiles
    Top {
        /// Quadtree level of the tile to build down from
        #[arg(long)]
        level: u8,
        /// That tile's column
        #[arg(long)]
        x: u32,
        /// That tile's row
        #[arg(long)]
        y: u32,
        /// Quadtree level of the blocks; tiles are built above it only
        #[arg(long)]
        block_level: u8,
        /// Directory to write tiles into, at their tile paths
        #[arg(long)]
        out: PathBuf,
        /// Directories of tiles, as written by `block`
        dirs: Vec<PathBuf>,
    },
    /// Find the open ocean in a global relief model
    Ocean {
        /// File to write the mask to
        #[arg(long)]
        out: PathBuf,
        /// GeoTIFF of a global relief model, heights above sea level
        source: PathBuf,
    },
    /// Thin a published global geoid model into the simulation's format
    Geoid {
        /// Grid resolution of the result
        #[arg(long)]
        cells_per_degree: usize,
        /// Largest difference from the source to accept, in metres
        #[arg(long)]
        max_error: f64,
        /// File to write
        #[arg(long)]
        out: PathBuf,
        /// GeoTIFF of a global geoid model
        source: PathBuf,
    },
    /// Draw a shaded relief map of built tiles
    Preview {
        /// Quadtree level to draw
        #[arg(long)]
        level: u8,
        /// The simulation's geoid model, to tell land from water
        #[arg(long)]
        sea_level: PathBuf,
        /// PNG file to write
        #[arg(long)]
        out: PathBuf,
        /// Directories of tiles, as written by `block` or `top`
        dirs: Vec<PathBuf>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Datum {
    /// Heights above NAVD 88 at NAD 83(2011) positions, as in USGS 3DEP
    Nad83Navd88,
    /// Heights above the EGM2008 geoid at WGS 84 positions, as in ETOPO 2022
    Wgs84Egm2008,
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, bytes))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn required<'a>(path: &'a Option<PathBuf>, flag: &str) -> Result<&'a Path, String> {
    path.as_deref().ok_or(format!("this datum needs --{flag}"))
}

fn covering(path: &Path, bounds: Bounds) -> Result<Source, String> {
    source::load(path, bounds)?.ok_or(format!("{}: does not cover the block", path.display()))
}

/// A global relief model with its open ocean brought up to sea level.
fn relief(path: &Path, ocean: &Path, egm2008: &Path, bounds: Bounds) -> Result<Wgs84Egm2008, String> {
    let mut grid = source::open(path)?;
    let mask = OceanMask::read(ocean)?;
    if !mask.fits(&grid) {
        return Err(format!("{} is not the mask of {}", ocean.display(), path.display()));
    }
    let heights = grid
        .window(bounds)?
        .ok_or(format!("{}: does not cover the block", path.display()))?
        .map(|col, row, height| if mask.is_ocean(col, row) { 0.0 } else { height });
    Ok(Wgs84Egm2008 {
        heights,
        geoid: covering(egm2008, bounds)?,
    })
}

/// Writes every tile of a raster's level, then of each level above it up
/// to `top`.
fn write_levels(mut raster: Raster, top: u8, out: &Path) -> Result<(), String> {
    loop {
        for tile in raster.tiles() {
            write(&out.join(tile.id.path()), &terrain::encode(&tile))?;
        }
        if raster.level == top {
            return Ok(());
        }
        raster = raster::halve(&raster);
    }
}

/// Every tile at `level` under the given directories.
fn tiles_at(dirs: &[PathBuf], level: u8) -> Result<HashMap<TileId, Rc<Tile>>, String> {
    let entries = |dir: &Path| {
        fs::read_dir(dir)
            .and_then(|entries| entries.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>())
            .map_err(|e| format!("{}: {e}", dir.display()))
    };
    let mut tiles = HashMap::new();
    for dir in dirs {
        for column in entries(&dir.join(level.to_string()))? {
            for file in entries(&column)? {
                let bytes = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
                let tile = terrain::decode(&bytes).map_err(|e| format!("{}: {e}", file.display()))?;
                tiles.insert(tile.id, Rc::new(tile));
            }
        }
    }
    Ok(tiles)
}

fn run(command: Command) -> Result<(), String> {
    match command {
        Command::Block {
            level,
            x,
            y,
            leaf,
            datum,
            egm2008,
            geoid18,
            ocean,
            fallback,
            fallback_ocean,
            out,
            sources,
        } => {
            let block = TileId { level, x, y };
            if leaf < level {
                return Err("--leaf is above the block's level".into());
            }
            // Datums differ by a metre or two; a little slack covers it.
            let bounds = raster::bounds(block, leaf).grown(0.01);
            let fallback = match (&fallback, &fallback_ocean) {
                (Some(path), Some(ocean)) => {
                    Some(Box::new(relief(path, ocean, &egm2008, bounds)?) as Box<dyn Elevation>)
                }
                _ => None,
            };
            let elevation: Box<dyn Elevation> = match datum {
                Datum::Nad83Navd88 => Box::new(Nad83Navd88 {
                    heights: sources
                        .iter()
                        .map(|path| source::load(path, bounds))
                        .collect::<Result<Vec<_>, _>>()?
                        .into_iter()
                        .flatten()
                        .collect(),
                    geoid18: covering(required(&geoid18, "geoid18")?, bounds)?,
                    sea_level: covering(&egm2008, bounds)?,
                    fallback,
                }),
                Datum::Wgs84Egm2008 => {
                    let [path] = sources.as_slice() else {
                        return Err("a wgs84-egm2008 block takes exactly one source".into());
                    };
                    Box::new(relief(path, required(&ocean, "ocean")?, &egm2008, bounds)?)
                }
            };
            write_levels(raster::sample(block, leaf, elevation.as_ref())?, level, &out)
        }
        Command::Top {
            level,
            x,
            y,
            block_level,
            out,
            dirs,
        } => {
            if block_level <= level {
                return Err("--block-level must be below the tile's level".into());
            }
            let tiles = tiles_at(&dirs, block_level)?;
            let raster = raster::stitch(TileId { level, x, y }, block_level, |id| tiles.get(&id).cloned())?;
            write_levels(raster::halve(&raster), level, &out)
        }
        Command::Ocean { out, source } => ocean::find(&mut source::open(&source)?)?.write(&out),
        Command::Geoid {
            cells_per_degree,
            max_error,
            out,
            source,
        } => write(&out, &geoid::build(&source, cells_per_degree, max_error)?.encode()),
        Command::Preview {
            level,
            sea_level,
            out,
            dirs,
        } => {
            let bytes = fs::read(&sea_level).map_err(|e| format!("{}: {e}", sea_level.display()))?;
            let sea_level =
                Geoid::decode(&bytes).map_err(|e| format!("{}: {e}", sea_level.display()))?;
            preview::write(&dirs, level, &sea_level, &out)
        }
    }
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("tiler: {message}");
            ExitCode::FAILURE
        }
    }
}
