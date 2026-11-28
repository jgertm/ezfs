//! Bake the indexed levels of a radome described by its exterior dimensions.
use clap::Parser;
use glam::DVec3;
use landmark_format::{
    index::{self, Entry, Level},
    occlusion,
    plan::Plan,
};
use radome::Dimensions;
use serde::Deserialize;
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Bake the spherical shell and cylindrical pedestal of a radome")]
struct Args {
    #[arg(long)]
    survey: PathBuf,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long, value_delimiter = ',', required = true)]
    tolerances: Vec<f64>,
    #[arg(long, value_delimiter = ',', required = true)]
    out: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',', required = true)]
    path: Vec<String>,
}

#[derive(Deserialize)]
struct Survey {
    name: String,
    attribution: Vec<String>,
    plan: Plan,
    ground: DVec3,
    dimensions: Dimensions,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let s: Survey = serde_json::from_slice(&fs::read(&args.survey).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if args.out.len() != args.tolerances.len()
        || args.path.len() != args.out.len()
        || !args.tolerances.windows(2).all(|w| w[0] < w[1])
    {
        return Err("radome levels need matching paths and increasing tolerances".into());
    }
    let levels = laps::parallel::map(&args.tolerances, |i, &tolerance| -> Result<_, String> {
        let model = occlusion::bake_on(
            &radome::model(s.plan, s.ground, s.dimensions, tolerance)?,
            1,
        );
        let bytes = model.encode();
        fs::write(&args.out[i], &bytes).map_err(|e| e.to_string())?;
        Ok(Level {
            tolerance,
            path: args.path[i].clone(),
            bytes: bytes.len() as u64,
            inflated: model.inflated_size() as u64,
            digest: index::digest(&bytes),
            triangles: model.mesh().indices.len() as u64 / 3,
        })
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    laps::lap("tessellate and bake radome levels");
    let h = (s.dimensions.pedestal_height + s.dimensions.shell_height) * 0.5;
    let r = s.dimensions.diameter * 0.5;
    let centre = s.plan.position(s.ground + DVec3::Z * h);
    let radius = DVec3::new(r, r, h).length();
    let tile = index::owner(centre, radius);
    let entry = Entry {
        name: s.name,
        attribution: s.attribution,
        centre: centre.to_array(),
        half: [s.plan.east() * r, s.plan.north() * r, s.plan.up() * h].map(|v| v.to_array()),
        radius,
        thickness: h * 2.,
        tile: [tile.level as u32, tile.x, tile.y],
        levels,
        lights: None,
    };
    fs::write(
        &args.entry,
        serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
