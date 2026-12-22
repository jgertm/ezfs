//! Counts what the landmarks cost at each level of detail, for people to
//! compare with main (README.md): the triangles and the bytes of each
//! level, its pavement included, for each landmark and for all.
//!
//! The tiles of a set, such as the trees of the region, count together,
//! with their number.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use landmark_format::index::{Entry, Index};
use serde_json::{Value, json};

#[derive(Parser, Debug)]
#[command(about = "Counts the triangles and bytes of the landmarks at each level of detail")]
struct Cli {
    /// The whole list of the landmarks, landmarks.json
    #[arg(long)]
    index: PathBuf,

    /// The JSON file to write
    #[arg(long)]
    out: PathBuf,
}

/// The triangles and bytes of each level, finest first.
fn levels<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Value {
    let mut levels: BTreeMap<String, [u64; 2]> = BTreeMap::new();
    let mut count = 0;
    for entry in entries {
        count += 1;
        for (n, level) in entry.levels.iter().enumerate() {
            let paved = level.pavement.as_ref().map_or([0, 0], |p| [p.triangles, p.bytes]);
            let sum = levels.entry(format!("level {n}")).or_default();
            *sum = [sum[0] + level.triangles + paved[0], sum[1] + level.bytes + paved[1]];
        }
    }
    let mut out = json!({"landmarks": count});
    for (level, [triangles, bytes]) in levels {
        out[level] = json!({"triangles": triangles, "bytes": bytes});
    }
    out
}

/// The name of a landmark, or of the set whose tile it is: a tile has
/// its place as the last word, such as `12_-34_5`.
fn set(name: &str) -> &str {
    let place = |word: &str| word.contains('_') && word.chars().all(|c| c.is_ascii_digit() || "_-".contains(c));
    name.rsplit_once(' ').filter(|(_, last)| place(last)).map_or(name, |(set, _)| set)
}

fn counts(landmarks: &[Entry]) -> Value {
    let mut named: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
    for entry in landmarks {
        named.entry(set(&entry.name)).or_default().push(entry);
    }
    let each: BTreeMap<&str, Value> = named.into_iter().map(|(name, entries)| (name, levels(entries))).collect();
    json!({"all": levels(landmarks), "each": each})
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let run = || -> Result<(), String> {
        let text = std::fs::read_to_string(&cli.index).map_err(|e| format!("{}: {e}", cli.index.display()))?;
        let counts = counts(&Index::from_json(&text)?.landmarks);
        std::fs::write(&cli.out, format!("{counts:#}\n")).map_err(|e| format!("{}: {e}", cli.out.display()))
    };
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("count_levels: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn landmark(name: &str, triangles: &[u64]) -> Entry {
        let levels: Vec<Value> = triangles
            .iter()
            .map(|n| json!({"tolerance": 0.1, "path": format!("{name}.{n}.lmk"), "bytes": 10 * n, "inflated": 0, "digest": "", "triangles": n}))
            .collect();
        serde_json::from_value(json!({
            "name": name, "attribution": [], "centre": [0.0, 0.0, 0.0], "half": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            "radius": 2.0, "thickness": 1.0, "tile": [0, 0, 0], "levels": levels,
        }))
        .unwrap()
    }

    #[test]
    fn the_tiles_of_a_set_count_together() {
        let counts = counts(&[landmark("trees 12_-34_5", &[100, 10]), landmark("tower", &[50, 20, 5]), landmark("trees 12_-34_6", &[200])]);
        assert_eq!(counts["each"]["trees"], json!({"landmarks": 2, "level 0": {"triangles": 300, "bytes": 3000}, "level 1": {"triangles": 10, "bytes": 100}}));
        assert_eq!(counts["all"]["level 0"]["triangles"], 350);
        assert_eq!(counts["all"]["level 2"], json!({"triangles": 5, "bytes": 50}));
    }
}
