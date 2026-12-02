//! Writes the indexed mesh levels of a bridge of through trusses.
use clap::Parser;
use landmark_format::index::{self, Entry, Level};
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Makes through trusses from surveyed panel stations")]
struct Cli {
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

#[derive(serde::Deserialize)]
struct Survey {
    name: String,
    plan: landmark_format::plan::Plan,
    attribution: Vec<String>,
    bays: Vec<truss::Bay>,
    member_width: f64,
    material: Option<u8>,
    #[serde(default)]
    pieces: Vec<truss::Piece>,
}

fn main() -> Result<(), String> {
    let Cli {
        survey,
        entry,
        tolerances,
        out,
        path,
    } = Cli::parse();
    let source = fs::read(&survey).map_err(|e| format!("{}: {e}", survey.display()))?;
    let array: Survey = serde_json::from_slice(&source).map_err(|e| e.to_string())?;
    if tolerances.is_empty()
        || tolerances.len() != out.len()
        || out.len() != path.len()
        || tolerances[0] <= 0.0
        || tolerances.windows(2).any(|w| w[1] <= w[0])
    {
        return Err(
            "truss levels need increasing positive tolerances and matching output paths".into(),
        );
    }
    let results = laps::parallel::map(&tolerances, |i, &tolerance| -> Result<_, String> {
        let mut geometry = truss::model(
            array.plan,
            &array.bays,
            array.member_width,
            tolerance,
            array.material,
        );
        truss::substructure(&mut geometry, array.plan, &array.pieces, tolerance);
        let model = landmark_format::occlusion::bake(&geometry);
        let bytes = model.encode();
        fs::write(&out[i], &bytes).map_err(|e| e.to_string())?;
        let mesh = model.mesh();
        let level = Level {
            tolerance,
            path: path[i].clone(),
            bytes: bytes.len() as u64,
            inflated: model.inflated_size() as u64,
            digest: index::digest(&bytes),
            triangles: mesh.indices.len() as u64 / 3,
            pavement: None,
        };
        Ok((level, mesh))
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    laps::lap("model and bake through trusses");
    let (mut low, mut high) = (
        glam::DVec3::splat(f64::INFINITY),
        glam::DVec3::splat(f64::NEG_INFINITY),
    );
    for (_, mesh) in &results {
        for v in &mesh.vertices {
            let p = array.plan.of(mesh.origin + v.position.as_dvec3());
            low = low.min(p);
            high = high.max(p);
        }
    }
    let centre = array.plan.position((low + high) / 2.0);
    let extent = (high - low) / 2.0;
    let radius = extent.length();
    let tile = index::owner(centre, radius);
    let thickness = extent.z * 2.;
    let entry_data = Entry {
        name: array.name,
        attribution: array.attribution,
        centre: centre.to_array(),
        half: [
            array.plan.east() * extent.x,
            array.plan.north() * extent.y,
            array.plan.up() * extent.z,
        ]
        .map(|v| v.to_array()),
        radius,
        thickness,
        tile: [tile.level as u32, tile.x, tile.y],
        levels: results.into_iter().map(|(level, _)| level).collect(),
        lights: None,
    };
    let mut json = serde_json::to_string_pretty(&entry_data).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(&entry, json).map_err(|e| format!("{}: {e}", entry.display()))
}
