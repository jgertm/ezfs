//! The simulation's geoid model, thinned from a published one, and the
//! relief map of built tiles, which tells land from water with it
//! (`geoid_model` and the previews in `//terrain:tiles.bzl`). A binary
//! of its own: what cuts tiles (`//tiler`) links nothing of the geoid
//! model, so that a change to how the model is read cuts no tile again.

mod geoid;
mod pages;
mod preview;
mod source;

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use terrain_geoid::Geoid;

#[derive(Parser)]
#[command(about = "Builds the simulation's geoid model and draws relief maps of built tiles")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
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

fn run(command: Command) -> Result<(), String> {
    match command {
        Command::Geoid { cells_per_degree, max_error, out, source } => {
            let bytes = geoid::build(&source, cells_per_degree, max_error)?.encode();
            out.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&out, bytes)).map_err(|e| format!("{}: {e}", out.display()))
        }
        Command::Preview { level, sea_level, out, dirs } => {
            let bytes = fs::read(&sea_level).map_err(|e| format!("{}: {e}", sea_level.display()))?;
            let sea_level = Geoid::decode(&bytes).map_err(|e| format!("{}: {e}", sea_level.display()))?;
            preview::write(&dirs, level, &sea_level, &out)
        }
    }
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
