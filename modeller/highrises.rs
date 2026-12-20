//! Writes the indexed mesh levels of a campus of high-rise buildings.
use clap::Parser;
use landmark_format::index::{self, Entry, Level};
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Makes high-rise building meshes from a lidar survey")]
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

fn main() -> Result<(), String> {
    let Cli {
        survey,
        entry,
        tolerances,
        out,
        path,
    } = Cli::parse();
    let array: Tower = serde_json::from_slice(
        &fs::read(&survey).map_err(|e| format!("{}: {e}", survey.display()))?,
    )
    .map_err(|e| e.to_string())?;
    if tolerances.len() != out.len()
        || out.len() != path.len()
        || tolerances[0] <= 0.0
        || tolerances.windows(2).any(|w| w[1] <= w[0])
    {
        return Err(
            "building levels need increasing positive tolerances and matching output paths".into(),
        );
    }
    let results = laps::parallel::map(&tolerances, |i, &tolerance| -> Result<_, String> {
        let shape = match &array.shape {
            Shape::District { towers } => highrise::district::model(array.plan, towers, tolerance)?,
            Shape::Rectangular { solids } => {
                highrise::rectangular::model(array.plan, solids, tolerance)?
            }
            Shape::Radial {
                sections,
                crown_base,
                storey,
                bays,
            } => highrise::loft(array.plan, sections, *crown_base, *storey, *bays, tolerance),
        };
        let model = landmark_format::occlusion::bake(&shape);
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
    laps::lap("model and bake high-rise buildings");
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
    let thickness = high.z - low.z;
    let entry_data = Entry {
        name: array.name,
        attribution: vec![array.attribution, array.map_credit],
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
    let mut json = if matches!(array.shape, Shape::District { .. }) {
        // Shadows need the mass of the shafts, without window bays and braces.
        let mut entry = serde_json::to_value(&entry_data).map_err(|e| e.to_string())?;
        entry["shadow_level"] = serde_json::json!(entry_data.levels.len() - 1);
        serde_json::to_string_pretty(&entry)
    } else {
        serde_json::to_string_pretty(&entry_data)
    }.map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(&entry, json).map_err(|e| format!("{}: {e}", entry.display()))
}

#[derive(serde::Deserialize)]
struct Tower {
    name: String,
    plan: landmark_format::plan::Plan,
    attribution: String,
    map_credit: String,
    #[serde(flatten)]
    shape: Shape,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Shape {
    District {
        towers: Vec<highrise::district::Tower>,
    },
    Rectangular {
        solids: Vec<highrise::rectangular::Rectangular>,
    },
    Radial {
        crown_base: f64,
        storey: f64,
        bays: usize,
        sections: Vec<(f64, Vec<f64>)>,
    },
}
