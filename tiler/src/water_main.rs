//! Where the water is in a global relief model, and how high its
//! surface (`water` in `//terrain:tiles.bzl`). A binary of its own: it
//! reads a relief model and lake outlines and links nothing of the
//! tiles, so that a change to the tiles or their format does not find
//! the water again.

mod lakes;
mod ocean;
mod source;
mod water;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

#[derive(Parser)]
#[command(about = "Finds the ocean and the lakes of a global relief model, and the height of their surfaces")]
struct Cli {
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
}

fn run(cli: Cli) -> Result<(), String> {
    let mut grid = source::open(&cli.source)?;
    let ocean = ocean::find(&mut grid)?;
    let lakes = lakes::find(&mut grid, &ocean, &cli.lakes, &cli.lake_surfaces)?;
    water::Water::new(ocean, lakes).write(&cli.out)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("tiler water: {message}");
            ExitCode::FAILURE
        }
    }
}
