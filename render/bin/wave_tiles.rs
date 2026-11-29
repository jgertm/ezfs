//! Writes the waves' tiles: `render::waves::tiles`, the file its
//! documentation describes.

use clap::Parser;

#[derive(Parser)]
#[command(about = "Writes the waves' tiles (render::waves::tiles)")]
struct Args {
    /// Where to write them.
    #[arg(long)]
    out: std::path::PathBuf,
}

fn main() -> std::io::Result<()> {
    let args = Args::parse();
    std::fs::write(&args.out, render::waves::tiles::encode())
}
