//! Puts pictures on one sheet, in rows, in the order given: the frames
//! of a clip asked for as pictures (`--//gallery:clip_frames`), to look
//! at together.

use std::fs;
use std::path::PathBuf;

use clap::Parser;

/// Put PNG pictures on one sheet, left to right and then down.
#[derive(Parser)]
struct Cli {
    /// Where to write the sheet: a PNG file.
    #[arg(long)]
    out: PathBuf,

    /// How many pictures to a row.
    #[arg(long, default_value_t = 3)]
    columns: usize,

    /// The pictures, PNG files.
    #[arg(required = true)]
    pictures: Vec<PathBuf>,
}

fn main() -> Result<(), String> {
    let cli = Cli::parse();
    let pictures = cli.pictures.iter().map(|p| fs::read(p).map_err(|e| format!("{}: {e}", p.display()))).collect::<Result<Vec<_>, _>>()?;
    fs::write(&cli.out, gallery::sheet(&pictures, cli.columns)?).map_err(|e| format!("{}: {e}", cli.out.display()))
}
