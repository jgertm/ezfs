//! What each grade of a tile's step costs and gives (`terrain::GRADE`):
//! the tiles of the sets as cut, held again at each grade, packed, and
//! their sizes and the largest slope a step makes between neighbouring
//! samples, with the tile that makes it. A grade finer than `GRADE`
//! cannot give back what the cut rounded away: to measure one, cut at
//! it first. The README's table was made with `GRADE` at 0.1 %. A count
//! to read: `manual`.

use std::fs;
use std::path::{Path, PathBuf};

use terrain::Tile;

fn tiles(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            tiles(&path, out);
        } else if path.extension().is_some_and(|e| e == "ter") {
            out.push(path);
        }
    }
}

#[test]
fn grades() {
    for set in ["bay_area_ground", "world"] {
        let mut files = Vec::new();
        for entry in fs::read_dir("assets/terrain").unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let ours = name.starts_with(&format!("{set}_")) && (set != "world" || !name.starts_with("world_top")) || (set == "world" && name.starts_with("world_top"));
            if ours && path.is_dir() {
                tiles(&path, &mut files);
            }
        }
        let decoded: Vec<Tile> = laps::parallel::map(&files, |_, f| terrain::decode(&fs::read(f).unwrap()).unwrap());
        let samples = decoded.len() as f64 * (terrain::GRID * terrain::GRID) as f64;
        for grade in [0.001, 0.002, 0.004, 0.008] {
            let measured: Vec<(usize, f64)> = laps::parallel::map(&decoded, |_, t| {
                let mut t = t.clone();
                t.quantise_to(grade);
                (terrain::encode(&t).len(), t.step_metres() / t.id.spacing())
            });
            let bytes: usize = measured.iter().map(|m| m.0).sum();
            let slope = measured.iter().map(|m| m.1).fold(0.0, f64::max);
            let finest = measured.iter().zip(&decoded).filter(|(_, t)| t.id.level == 13).map(|(m, _)| m.1).fold(0.0, f64::max);
            if let Some((m, t)) = measured.iter().zip(&decoded).max_by(|a, b| a.0.1.total_cmp(&b.0.1)) {
                let (low, high) = t.range();
                println!("{set}: grade {:.1}%: steepest {:?}, {:.1} m to {:.1} m, spacing {:.2} m, slope {:.2}%", 100.0 * grade, t.id, low, high, t.id.spacing(), 100.0 * m.1);
            }
            println!(
                "{set}: grade {:.1}%: {:.1} MB, {:.2} bits a sample; the largest slope a step makes {:.2}% (finest level {:.2}%)",
                100.0 * grade,
                bytes as f64 / 1e6,
                8.0 * bytes as f64 / samples,
                100.0 * slope,
                100.0 * finest
            );
        }
    }
}
