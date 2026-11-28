//! Writes the clouds' noise textures: `clouds::tables`, the file its
//! documentation describes.

use clap::Parser;

#[derive(Parser)]
#[command(about = "Writes the clouds' noise textures (clouds::tables)")]
struct Args {
    /// Where to write them.
    #[arg(long)]
    out: std::path::PathBuf,
}

fn main() -> std::io::Result<()> {
    let args = Args::parse();
    std::fs::write(&args.out, clouds::tables::encode())
}
