//! Writes a scene's record from the counts of drawing it and the
//! benchmarks in `perf/`: run by the rules in `defs.bzl`. Drawing is
//! slow and this is not, so a new benchmark changes every record without
//! anything being drawn again.

use std::path::PathBuf;
use std::{fs, io};

use clap::Parser;

/// Write a scene's record: its counts and what they are predicted to
/// take on each benchmarked device.
#[derive(Parser)]
struct Cli {
    /// What drawing the scene took and what drew it, as `draw --counts`
    /// wrote it.
    #[arg(long)]
    counts: PathBuf,

    /// A benchmark: a file of perf/. May be given any number of times.
    #[arg(long)]
    perf: Vec<PathBuf>,

    /// Where to write the record, as JSON.
    #[arg(long)]
    out: PathBuf,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let drawn: gallery::Drawn = serde_json::from_slice(&fs::read(&cli.counts)?).map_err(io::Error::other)?;
    let mut benchmarks = Vec::new();
    for file in &cli.perf {
        let report = perf::parse(&fs::read(file)?)
            .map_err(|e| io::Error::other(format!("{}: {e}", file.display())))?;
        let device = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if perf::model::fit(&report).is_none() {
            eprintln!("{}: no GPU times to fit a model to; it predicts nothing", file.display());
        }
        benchmarks.push((device, report));
    }
    // In the order of their names, whatever order they were given in.
    benchmarks.sort_by(|a, b| a.0.cmp(&b.0));
    let record = gallery::record(&drawn.counts, &drawn.drawn_on, &benchmarks);
    fs::write(&cli.out, format!("{}\n", serde_json::to_string_pretty(&record)?))
}
