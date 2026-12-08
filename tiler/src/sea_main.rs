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
    /// Cut the simulation's geoid model into its tiles, a file each
    GeoidTiles {
        /// Directory to write the tiles in
        #[arg(long)]
        out: PathBuf,
        /// The simulation's geoid model
        model: PathBuf,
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
        Command::GeoidTiles { out, model } => {
            let bytes = fs::read(&model).map_err(|e| format!("{}: {e}", model.display()))?;
            let whole = Geoid::decode(&bytes).map_err(|e| format!("{}: {e}", model.display()))?;
            fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            // What the page asks for each tile by: the tile's own digest.
            use sha2::Digest;
            let mut labels = String::new();
            for id in terrain_geoid::TileId::all() {
                let (path, file) = (out.join(id.name()), whole.tile(id));
                labels.extend(sha2::Sha256::digest(&file)[..terrain_geoid::LABEL / 2].iter().map(|b| format!("{b:02x}")));
                fs::write(&path, file).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            let index = out.join(terrain_geoid::TILES_INDEX);
            fs::write(&index, format!("{{\"tiles\":\"{labels}\"}}\n")).map_err(|e| format!("{}: {e}", index.display()))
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
