//! Joins the parts of a heat map that the Steam Deck timed (time_cells.rs)
//! into one file, with the towns and motorways that make its places
//! recognisable, from the tiles of the moving map (`chart`).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chart::tile::ChartTile;
use clap::Parser;
use serde_json::{Value, json};

#[derive(Parser, Debug)]
#[command(about = "Joins the parts of a heat map, and adds the towns and roads of its map")]
struct Cli {
    /// The parts, as time_cells writes them
    #[arg(long, required = true)]
    part: Vec<PathBuf>,

    /// The tiles of the moving map; other files are left out
    #[arg(long)]
    chart: Vec<PathBuf>,

    /// The JSON file to write
    #[arg(long)]
    out: PathBuf,
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Degrees to 0.001, 100 m: finer than a pixel of the map.
fn round(degrees: f64) -> f64 {
    (degrees * 1000.0).round() / 1000.0
}

/// A line without the points that rounding makes the same.
fn line(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut line: Vec<[f64; 2]> = points.iter().map(|p| p.map(round)).collect();
    line.dedup();
    line
}

fn join(parts: Vec<Value>, tiles: &[ChartTile]) -> Result<Value, String> {
    let (mut cells, mut spots, mut aircraft) = (Vec::new(), Vec::new(), Vec::new());
    // A part whose views were not timed is `{}` (defs.bzl).
    let parts: Vec<Value> = parts.into_iter().filter(|part| part.get("gpu").is_some()).collect();
    for part in &parts {
        // Times of two machines, or of two sizes, are not one map.
        if ["gpu", "size"].iter().any(|key| part[key] != parts[0][key]) {
            return Err("the parts are of different GPUs or sizes".into());
        }
        for (key, all) in [("cells", &mut cells), ("spots", &mut spots), ("aircraft", &mut aircraft)] {
            all.extend(part[key].as_array().into_iter().flatten().cloned());
        }
    }
    if parts.is_empty() {
        return Err("no part has times".into());
    }
    let every = parts.iter().filter_map(|part| part["every"].as_u64()).max().unwrap_or(1);
    let mut roads: Vec<Vec<[f64; 2]>> = tiles.iter().flat_map(|t| &t.roads).filter(|r| r.motorway).map(|r| line(&r.points)).filter(|l| l.len() > 1).collect();
    // A road is whole in each tile that it reaches.
    roads.sort_by(|a, b| a.partial_cmp(b).expect("a road has numbers"));
    roads.dedup();
    let mut towns: Vec<_> = tiles.iter().flat_map(|t| &t.towns).collect();
    towns.sort_by(|a, b| b.population.cmp(&a.population).then(a.name.cmp(&b.name)));
    let towns: Vec<Value> = towns.into_iter().map(|t| json!([t.name, round(t.lat), round(t.lon)])).collect();
    Ok(json!({"gpu": parts[0]["gpu"], "size": parts[0]["size"], "every": every, "cells": cells, "spots": spots, "aircraft": aircraft, "roads": roads, "towns": towns}))
}

fn run(cli: &Cli) -> Result<(), String> {
    let parts = cli.part.iter().map(|p| serde_json::from_slice(&read(p)?).map_err(|e| format!("{}: {e}", p.display()))).collect::<Result<Vec<Value>, _>>()?;
    let tiles = cli
        .chart
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "chart"))
        .map(|p| ChartTile::decode(&read(p)?).map_err(|e| format!("{}: {e}", p.display())))
        .collect::<Result<Vec<_>, _>>()?;
    std::fs::write(&cli.out, join(parts, &tiles)?.to_string() + "\n").map_err(|e| format!("{}: {e}", cli.out.display()))
}

fn main() -> ExitCode {
    match run(&Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("join_cells: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chart::tile::{Road, Town};

    #[test]
    fn the_parts_are_one_map() {
        let part = |gpu: &str, n: u32| json!({"gpu": gpu, "size": [1280, 800], "cells": [{"tile": [11, n, 1]}]});
        let road = |motorway, lat| Road { motorway, bridge: false, points: vec![[lat, 1.0], [lat, 1.0001], [lat, 2.0]] };
        let town = |name: &str, population| Town { name: name.into(), lat: 1.23456, lon: 2.0, population };
        // Two tiles that the same road reaches.
        let tiles = [ChartTile { roads: vec![road(true, 1.0), road(false, 3.0)], towns: vec![town("Small", 1)], ..Default::default() }, ChartTile { roads: vec![road(true, 1.0)], towns: vec![town("Large", 9)], ..Default::default() }];
        let map = join(vec![part("a", 1), part("a", 2), json!({"gpu": "a", "size": [1280, 800], "spots": [{"spot": "The Bay"}], "aircraft": [{"aircraft": "pc21"}]})], &tiles).unwrap();
        assert_eq!(map["cells"], json!([{"tile": [11, 1, 1]}, {"tile": [11, 2, 1]}]));
        assert_eq!(map["spots"], json!([{"spot": "The Bay"}]));
        assert_eq!(map["aircraft"], json!([{"aircraft": "pc21"}]));
        assert_eq!(map["roads"], json!([[[1.0, 1.0], [1.0, 2.0]]]));
        assert_eq!(map["towns"], json!([["Large", 1.235, 2.0], ["Small", 1.235, 2.0]]));
        assert_eq!(map["every"], json!(1));
        assert!(join(vec![part("a", 1), part("b", 2)], &tiles).is_err());
        // The region is not timed.
        let map = join(vec![json!({}), json!({"gpu": "a", "size": [1280, 800], "aircraft": [{"aircraft": "pc21"}]})], &tiles).unwrap();
        assert_eq!((&map["cells"], &map["aircraft"]), (&json!([]), &json!([{"aircraft": "pc21"}])));
        assert!(join(vec![json!({})], &tiles).is_err());
    }
}
