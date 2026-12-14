//! Bake the indexed levels of a surveyed roof surface.
use clap::Parser;
use glam::DVec3;
use landmark_format::{
    index::{self, Entry, Level},
    occlusion,
};
use roofs::Survey;
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Bake the exterior levels of surveyed roofs")]
struct Args {
    #[arg(long)]
    survey: PathBuf,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long, requires = "lights_path")]
    lights: Option<PathBuf>,
    #[arg(long, requires = "lights")]
    lights_path: Option<String>,
    #[arg(long, value_delimiter = ',', required = true)]
    tolerances: Vec<f64>,
    #[arg(long, value_delimiter = ',', required = true)]
    out: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',', required = true)]
    path: Vec<String>,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let s: Survey = serde_json::from_slice(&fs::read(&args.survey).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if args.tolerances.is_empty()
        || args.tolerances.iter().any(|t| !t.is_finite() || *t <= 0.)
        || args.out.len() != args.tolerances.len()
        || args.path.len() != args.out.len()
        || !args.tolerances.windows(2).all(|w| w[0] < w[1])
    {
        return Err("roof levels need matching paths and increasing tolerances".into());
    }
    let results = laps::parallel::map(&args.tolerances, |i, &tolerance| -> Result<_, String> {
        let model = occlusion::bake(&roofs::model(&s, tolerance)?);
        let bytes = model.encode();
        fs::write(&args.out[i], &bytes).map_err(|e| e.to_string())?;
        let mesh = model.mesh();
        let (mut low, mut high) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
        for v in &mesh.vertices {
            let p = s.plan.of(mesh.origin + v.position.as_dvec3());
            low = low.min(p);
            high = high.max(p);
        }
        Ok((
            Level {
                tolerance,
                path: args.path[i].clone(),
                bytes: bytes.len() as u64,
                inflated: model.inflated_size() as u64,
                digest: index::digest(&bytes),
                triangles: mesh.indices.len() as u64 / 3,
                pavement: None,
            },
            low,
            high,
        ))
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    laps::lap("bake roof levels");
    let low = results
        .iter()
        .map(|v| v.1)
        .fold(DVec3::splat(f64::INFINITY), DVec3::min);
    let high = results
        .iter()
        .map(|v| v.2)
        .fold(DVec3::splat(f64::NEG_INFINITY), DVec3::max);
    let extent = (high - low) * 0.5;
    let centre = s.plan.position((low + high) * 0.5);
    let radius = extent.length();
    let levels = results.into_iter().map(|v| v.0).collect();
    let tile = index::owner(centre, radius);
    let lights = match args.lights.zip(args.lights_path) {
        Some((file, path)) => {
            let data = fs::read_to_string(file).map_err(|e| e.to_string())?;
            let set = serde_json::from_str(&data).map_err(|e| format!("invalid lights: {e}"))?;
            Some(index::Lights::of(&set, &data, path))
        }
        None => None,
    };
    let entry = Entry {
        name: s.name,
        attribution: s.attribution,
        centre: centre.to_array(),
        half: [
            s.plan.east() * extent.x,
            s.plan.north() * extent.y,
            s.plan.up() * extent.z,
        ]
        .map(|v| v.to_array()),
        radius,
        thickness: extent.z * 2.,
        tile: [tile.level as u32, tile.x, tile.y],
        levels,
        lights,
    };
    // A campus spans several cascades. Keep roof shapes, columns and
    // crowns in the caster, but omit stall paint and small steel members.
    let bytes = if let Some(level) = s.shadow_level {
        let mut record = serde_json::to_value(&entry).map_err(|e| e.to_string())?;
        record["shadow_level"] = level.into();
        serde_json::to_vec_pretty(&record)
    } else {
        serde_json::to_vec_pretty(&entry)
    };
    fs::write(&args.entry, bytes.map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
