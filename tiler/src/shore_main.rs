//! What OpenStreetMap says is water in a set of tiles, each still water
//! with its level taken from the survey (`_shore` in
//! `//terrain:tiles.bzl`). A binary of its own: it links where tiles are
//! (`//terrain:address`) and nothing of what they hold, so that a change
//! to the tiles or their format does not find the shore again.

mod elevation;
mod hydro;
mod shore;
mod source;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, ValueEnum};
use terrain_address::{GRID, TileId};

use source::Bounds;

#[derive(Parser)]
#[command(about = "Finds the coastline and the waters of a set of tiles, and the level of each still water")]
struct Cli {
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
}

#[derive(Clone, Copy, ValueEnum)]
enum Datum {
    /// Heights above NAVD 88 at NAD 83(2011) positions, as in USGS 3DEP
    Nad83Navd88,
    /// Heights above the EGM2008 geoid at WGS 84 positions, as in ETOPO 2022
    Wgs84Egm2008,
}

fn run(cli: Cli) -> Result<(), String> {
    let &[south, west, north, east] = cli.bounds.as_slice() else {
        return Err("bounds are south, west, north, east".into());
    };
    let within = Bounds { south, west, north, east };
    let bounds = within.grown(0.01);
    let shore::Cut { mut shore, broken } = shore::from_osm(&cli.osm, bounds)?;
    let elevation = match cli.datum {
        Datum::Nad83Navd88 => {
            let geoid18 = cli.geoid18.as_deref().ok_or("this datum needs --geoid18")?;
            elevation::survey(&cli.sources, geoid18, &cli.egm2008, None, bounds)?
        }
        Datum::Wgs84Egm2008 => return Err("a relief model is too coarse to take the level of a pond from".into()),
    };
    let waters = shore.shapes.len();
    let levels = hydro::levels(&mut shore, &elevation, within, TileId::size_at(cli.leaf) / (GRID - 1) as f64)?;
    eprintln!(
        "tiler: {} pieces of coastline; {waters} waters, {} still ones given a level, {} with no survey \
         inside left out, {broken} more with a broken outline left out",
        shore.coast.len(),
        levels.found,
        levels.unsurveyed,
    );
    std::fs::write(&cli.out, shore.encode()).map_err(|e| format!("{}: {e}", cli.out.display()))
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("tiler shore: {message}");
            ExitCode::FAILURE
        }
    }
}
