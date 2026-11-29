//! Builds the simulation's terrain data from published source data.

mod carve;
mod elevation;
mod geoid;
mod hydro;
mod index;
mod lakes;
mod ocean;
mod pages;
mod preview;
mod raster;
mod shore;
mod source;
mod water;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

use clap::{Parser, Subcommand, ValueEnum};
use terrain::{Geoid, Tile, TileId};

use elevation::{Elevation, Nad83Navd88, Wgs84Egm2008};
use pages::Paging;
use water::Water;
use raster::Raster;
use shore::Shore;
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
        /// Water file of the source, from `water`; needed for a wgs84-egm2008 source
        #[arg(long)]
        water: Option<PathBuf>,
        /// GeoTIFF of a global relief model in wgs84-egm2008, used where the sources have no data
        #[arg(long, requires = "fallback_water")]
        fallback: Option<PathBuf>,
        /// Water file of the fallback relief model
        #[arg(long)]
        fallback_water: Option<PathBuf>,
        /// Shore file, from `shore`: the map's coastline and waters, which with
        /// the heights say what is water; needed for nad83-navd88 sources
        #[arg(long)]
        shore: Option<PathBuf>,
        /// Quadtree levels the set's index pages are rooted at, from its root level down
        #[arg(long, required = true, value_delimiter = ',')]
        page_levels: Vec<u8>,
        /// Directory to write tiles into, at their tile paths, and their index pages
        #[arg(long)]
        out: PathBuf,
        /// GeoTIFF elevation models covering the block
        sources: Vec<PathBuf>,
    },
    /// Cut landmarks' carves into a built block: a copy of the block in
    /// which only the tiles a carve reaches differ (`carve`)
    Carve {
        /// The block's directory, as `block` wrote it, named for its tile
        #[arg(long)]
        dir: PathBuf,
        /// Finest quadtree level of the set
        #[arg(long)]
        leaf: u8,
        /// Quadtree levels the set's index pages are rooted at
        #[arg(long, required = true, value_delimiter = ',')]
        page_levels: Vec<u8>,
        /// Directory to write the carved block to
        #[arg(long)]
        out: PathBuf,
        /// Carve files, `<name>.carve.json`; those that reach no part of
        /// the block do nothing
        carves: Vec<PathBuf>,
    },
    /// Cut the coastline and the waters out of an OpenStreetMap file, and find
    /// the level of each still water in the elevation data
    Shore {
        /// South, west, north and east edges of the tiles to be built, degrees
        #[arg(long, value_delimiter = ',', allow_negative_numbers = true)]
        bounds: Vec<f64>,
        /// Finest quadtree level to be built: levels are taken on its grid
        #[arg(long)]
        leaf: u8,
        /// The datums the source elevation data is in
        #[arg(long, value_enum)]
        datum: Datum,
        /// GeoTIFF of the EGM2008 geoid model
        #[arg(long)]
        egm2008: PathBuf,
        /// GeoTIFF of the GEOID18 geoid model; needed for nad83-navd88 sources
        #[arg(long)]
        geoid18: Option<PathBuf>,
        /// An OpenStreetMap file, .osm.pbf
        #[arg(long)]
        osm: PathBuf,
        /// File to write
        #[arg(long)]
        out: PathBuf,
        /// GeoTIFF elevation models of the survey
        sources: Vec<PathBuf>,
    },
    /// Write the root of the terrain index: its sets, and the digest of each one's top pages
    Index {
        /// The sets and their root tiles, as the build wrote them
        #[arg(long)]
        layout: PathBuf,
        /// File to write the root of the index to
        #[arg(long)]
        out: PathBuf,
        /// Every directory of tiles of every set in the index
        dirs: Vec<PathBuf>,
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
        /// Finest quadtree level of the set
        #[arg(long)]
        leaf: u8,
        /// Quadtree levels the set's index pages are rooted at, from its root level down
        #[arg(long, required = true, value_delimiter = ',')]
        page_levels: Vec<u8>,
        /// Directory to write tiles into, at their tile paths, and their index pages
        #[arg(long)]
        out: PathBuf,
        /// Directories of tiles and index pages, as written by `block`
        dirs: Vec<PathBuf>,
    },
    /// Find the ocean and the lakes in a global relief model
    Water {
        /// Shapefile of lake outlines
        #[arg(long)]
        lakes: PathBuf,
        /// TOML table of the surface heights of lakes that are not flat in the model
        #[arg(long)]
        lake_surfaces: PathBuf,
        /// File to write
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

/// A survey in the United States' datums, cut to `bounds`.
fn survey(
    sources: &[PathBuf],
    geoid18: &Path,
    egm2008: &Path,
    fallback: Option<Box<dyn Elevation>>,
    bounds: Bounds,
) -> Result<Nad83Navd88, String> {
    Ok(Nad83Navd88 {
        heights: sources
            .iter()
            .map(|path| source::load(path, bounds))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect(),
        geoid18: covering(geoid18, bounds)?,
        sea_level: covering(egm2008, bounds)?,
        fallback,
    })
}

/// A global relief model with its water brought up to the surface.
fn relief(path: &Path, water: &Path, egm2008: &Path, bounds: Bounds) -> Result<Wgs84Egm2008, String> {
    let mut grid = source::open(path)?;
    let surface = Water::read(water)?;
    if !surface.fits(&grid) {
        return Err(format!("{} is not the water of {}", water.display(), path.display()));
    }
    let relief = grid
        .window(bounds)?
        .ok_or(format!("{}: does not cover the block", path.display()))?;
    let wet = |col: usize, row: usize, height: f32| if surface.is_water(col, row, height) { 1.0 } else { 0.0 };
    Ok(Wgs84Egm2008 {
        water: relief.clone().map(wet),
        heights: relief.map(|col, row, height| surface.surface(col, row, height)),
        geoid: covering(egm2008, bounds)?,
    })
}

/// Writes every tile of a raster's level, then of each level above it up
/// to `top`.
fn write_levels(mut raster: Raster, top: u8, out: &Path) -> Result<(), String> {
    loop {
        // Packing and deflating the tiles is half a block's work: on
        // every core, written in order.
        let tiles: Vec<_> = raster.tiles().collect();
        let files = laps::parallel::map(&tiles, |_, tile| terrain::encode(tile));
        for (tile, file) in tiles.iter().zip(&files) {
            write(&out.join(tile.id.path()), file)?;
        }
        if raster.level == top {
            return Ok(());
        }
        raster = raster::halve(&raster);
    }
}

/// Every tile at `level` under the given directories. Index pages lie
/// beside the tiles and are passed over.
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
                if file.extension().is_none_or(|extension| extension != "ter") {
                    continue;
                }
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
        Command::Carve { dir, leaf, page_levels, out, carves } => {
            let carves = carves
                .iter()
                .map(|path| {
                    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
                    terrain::Carve::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let paging = Paging { page_levels: &page_levels, leaf_level: leaf, extension: "ter" };
            let carved = carve::carve(&dir, leaf, &paging, &carves, &out)?;
            if carved.tiles > 0 {
                let levels: Vec<String> = carved.samples.iter().map(|(level, n)| format!("{n} at level {level}")).collect();
                eprintln!("{}: {} tiles carved; samples changed: {}", out.display(), carved.tiles, levels.join(", "));
            }
            Ok(())
        }
        Command::Block {
            level,
            x,
            y,
            leaf,
            datum,
            egm2008,
            geoid18,
            water,
            fallback,
            fallback_water,
            shore,
            page_levels,
            out,
            sources,
        } => {
            let block = TileId { level, x, y };
            if leaf < level {
                return Err("--leaf is above the block's level".into());
            }
            // Datums differ by a metre or two; a little slack covers it.
            let bounds = raster::bounds(block, leaf).grown(0.01);
            let fallback = match (&fallback, &fallback_water) {
                (Some(path), Some(water)) => {
                    Some(Box::new(relief(path, water, &egm2008, bounds)?) as Box<dyn Elevation>)
                }
                _ => None,
            };
            let shore = shore.as_deref().map(Shore::read).transpose()?;
            let elevation: Box<dyn Elevation> = match datum {
                Datum::Nad83Navd88 => {
                    if shore.is_none() {
                        return Err("nad83-navd88 sources do not say what is water: this datum needs --shore".into());
                    }
                    Box::new(survey(&sources, required(&geoid18, "geoid18")?, &egm2008, fallback, bounds)?)
                }
                Datum::Wgs84Egm2008 => {
                    let [path] = sources.as_slice() else {
                        return Err("a wgs84-egm2008 block takes exactly one source".into());
                    };
                    Box::new(relief(path, required(&water, "water")?, &egm2008, bounds)?)
                }
            };
            write_levels(raster::sample(block, leaf, elevation.as_ref(), shore.as_ref())?, level, &out)?;
            let paging = Paging {
                page_levels: &page_levels,
                leaf_level: leaf,
                extension: "ter",
            };
            pages::write(&out, block, leaf, &paging, &HashMap::new())
        }
        Command::Shore {
            bounds,
            leaf,
            datum,
            egm2008,
            geoid18,
            osm,
            out,
            sources,
        } => {
            let &[south, west, north, east] = bounds.as_slice() else {
                return Err("bounds are south, west, north, east".into());
            };
            let within = Bounds { south, west, north, east };
            let bounds = within.grown(0.01);
            let shore::Cut { mut shore, broken } = shore::from_osm(&osm, bounds)?;
            let elevation: Box<dyn Elevation> = match datum {
                Datum::Nad83Navd88 => Box::new(survey(&sources, required(&geoid18, "geoid18")?, &egm2008, None, bounds)?),
                Datum::Wgs84Egm2008 => return Err("a relief model is too coarse to take the level of a pond from".into()),
            };
            let waters = shore.shapes.len();
            let levels = hydro::levels(&mut shore, elevation.as_ref(), within, TileId::size_at(leaf) / (terrain::GRID - 1) as f64)?;
            eprintln!(
                "tiler: {} pieces of coastline; {waters} waters, {} still ones given a level, {} with no survey \
                 inside left out, {broken} more with a broken outline left out",
                shore.coast.len(),
                levels.found,
                levels.unsurveyed,
            );
            write(&out, &shore.encode())
        }
        Command::Top {
            level,
            x,
            y,
            block_level,
            leaf,
            page_levels,
            out,
            dirs,
        } => {
            if block_level <= level {
                return Err("--block-level must be below the tile's level".into());
            }
            let top = TileId { level, x, y };
            let tiles = tiles_at(&dirs, block_level)?;
            let raster = raster::stitch(top, block_level, |id| tiles.get(&id).cloned())?;
            write_levels(raster::halve(&raster), level, &out)?;
            let paging = Paging {
                page_levels: &page_levels,
                leaf_level: leaf,
                extension: "ter",
            };
            pages::write(&out, top, block_level - 1, &paging, &pages::blocks(&dirs)?)
        }
        Command::Water {
            lakes,
            lake_surfaces,
            out,
            source,
        } => {
            let mut grid = source::open(&source)?;
            let ocean = ocean::find(&mut grid)?;
            let lakes = lakes::find(&mut grid, &ocean, &lakes, &lake_surfaces)?;
            Water::new(ocean, lakes).write(&out)
        }
        Command::Index { layout, out, dirs } => {
            let text = fs::read_to_string(&layout).map_err(|e| format!("{}: {e}", layout.display()))?;
            write(&out, index::build(&text, &dirs)?.as_bytes())
        }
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
