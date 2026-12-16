//! Times the reader of road tiles on the machine it runs on: for each
//! `.road` file under a directory, `RoadTile::cells` in full, and the
//! part of it that adds the far field's vehicles (`grid::add_vehicles`).
//! It prints the mean, the 99th percentile and the most, ms, of each.

use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::Parser;
use road::grid;
use road::tile::RoadTile;

#[derive(Parser)]
#[command(about = "Time the reader of road tiles on this machine")]
struct Cli {
    /// The directory that holds the tiles, searched to every depth.
    directory: PathBuf,
}

fn tiles(directory: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            tiles(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "road") {
            out.push(path);
        }
    }
    Ok(())
}

fn summary(name: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    let n = ms.len().max(1);
    let mean = ms.iter().sum::<f64>() / n as f64;
    let p99 = ms.get((n * 99 / 100).min(n - 1)).copied().unwrap_or(0.0);
    let most = ms.last().copied().unwrap_or(0.0);
    println!("{name}: {} tiles, mean {mean:.3} ms, p99 {p99:.3} ms, most {most:.3} ms", ms.len());
}

fn main() -> Result<(), String> {
    let cli = Cli::parse();
    let mut paths = Vec::new();
    tiles(&cli.directory, &mut paths).map_err(|e| format!("{}: {e}", cli.directory.display()))?;
    let (mut whole, mut vehicles) = (Vec::new(), Vec::new());
    for path in &paths {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let start = Instant::now();
        let (id, words) = RoadTile::cells(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        whole.push(start.elapsed().as_secs_f64() * 1e3);
        let at = words[grid::VEHICLES_WORD] as usize;
        if at > 0 {
            let mut table = words[..at].to_vec();
            table[grid::VEHICLES_WORD] = 0;
            let start = Instant::now();
            grid::add_vehicles(&mut table, id);
            vehicles.push(start.elapsed().as_secs_f64() * 1e3);
        }
    }
    summary("cells", whole);
    summary("add_vehicles", vehicles);
    Ok(())
}
