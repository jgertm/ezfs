//! Bake the indexed levels of a stadium measured between its field and its outer wall.
use clap::Parser;
use glam::DVec3;
use landmark_format::{
    index::{self, Entry, Level},
    occlusion,
};
use stadium::Survey;
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Bake the field, seating and suite levels of a surveyed stadium")]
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
        return Err("stadium levels need matching paths and increasing tolerances".into());
    }
    let results = laps::parallel::map(&args.tolerances, |i, &tolerance| -> Result<_, String> {
        let model = occlusion::bake(&stadium::model(&s, tolerance)?);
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
    laps::lap("bake stadium levels");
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
        lights: None,
    };
    fs::write(
        &args.entry,
        serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
