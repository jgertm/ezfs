//! Turn a published longitudinal section into the same WGS 84 samples
//! consumed by the regional deck builder and the suspension modeller.
mod frame;
use clap::Parser;
use frame::footprint_centre;
use geodesy::from_ecef;

use landmark::{osm::Extract, plan::Plan};
use serde::Deserialize;
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    data: PathBuf,
    #[arg(long)]
    geoid: PathBuf,
    #[arg(long)]
    out: PathBuf,
}
#[derive(Deserialize)]
struct Section {
    tower: i64,
    axis_mark: i64,
    ways: Vec<i64>,
    way_offsets: std::collections::BTreeMap<i64, f64>,
    /// Stations in metres from the tower and elevations above mean sea level.
    deck_section: [[f64; 2]; 2],
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let section: Section = serde_json::from_slice(&fs::read(args.data)?)?;
    let map = Extract::from_json(&fs::read_to_string(args.map)?)?;
    let geoid = terrain::Geoid::decode(&fs::read(args.geoid)?).map_err(|e| format!("{e:?}"))?;
    let plan = Plan::at(from_ecef(footprint_centre(&map, section.tower)?));
    let direction = plan
        .of(footprint_centre(&map, section.axis_mark)?)
        .truncate()
        .normalize();
    let [[begin, h0], [end, h1]] = section.deck_section;
    if end <= begin {
        return Err("reversed longitudinal section".into());
    }
    let point = |s: f64, msl: f64| {
        let g = from_ecef(plan.on_ellipsoid(direction * s, 0.));
        let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
        [lat, lon, geoid.height(lat, lon) + msl]
    };
    let count = ((end - begin) / 5.).ceil() as usize;
    let profile: Vec<_> = (0..=count)
        .map(|i| {
            let f = i as f64 / count as f64;
            point(begin + (end - begin) * f, h0 + (h1 - h0) * f)
        })
        .collect();
    fs::write(
        args.out,
        serde_json::to_vec(&serde_json::json!({
            "ways":section.ways,"way_offsets":section.way_offsets,"profile":profile,"tower_sea":point(0.,0.),"direction":direction.to_array(),
            "source":"Published longitudinal elevation, TBPOC figure 1.1-2; EGM2008 mean sea level"
        }))?,
    )?;
    Ok(())
}
