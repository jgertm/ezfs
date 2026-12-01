//! Place published exterior dimensions on the terrain drawn by the page.
use clap::Parser;
use geodesy::Geodetic;
use landmark_format::plan::Plan;
use landmark_ground::Ground;
use serde_json::{Map, Value, json};
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    exterior: PathBuf,
    #[arg(long)]
    latitude: f64,
    #[arg(long, allow_hyphen_values = true)]
    longitude: f64,
    #[arg(long)]
    block: PathBuf,
    #[arg(long)]
    leaf_level: u8,
    #[arg(long)]
    out: PathBuf,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a = Args::parse();
    let terrain = Ground::new(&[a.block], a.leaf_level)?;
    let height = terrain
        .height(a.latitude, a.longitude)
        .ok_or("exterior outside terrain")?;
    if terrain
        .water(a.latitude, a.longitude)
        .is_none_or(|water| water >= 0.5)
    {
        return Err("exterior needs dry ground".into());
    }
    let plan = Plan::at(Geodetic::from_degrees(a.latitude, a.longitude, 0.));
    let mut survey: Map<String, Value> = serde_json::from_slice(&fs::read(a.exterior)?)?;
    survey.insert("plan".into(), json!(plan));
    survey.insert("ground".into(), json!([0., 0., height]));
    fs::write(a.out, serde_json::to_vec_pretty(&survey)?)?;
    Ok(())
}
