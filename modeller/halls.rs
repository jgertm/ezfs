//! Writes the indexed mesh levels of a campus of barrel-vaulted halls.
use clap::Parser;
use landmark_format::index::{self, Entry, Level};
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Makes vaulted hall meshes from a lidar survey")]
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
    let array: Hall = serde_json::from_slice(
        &fs::read(&survey).map_err(|e| format!("{}: {e}", survey.display()))?,
    )
    .map_err(|e| e.to_string())?;
    if array.parts.is_empty() {
        return Err("hall survey contains no measured sections".into());
    }
    if tolerances.is_empty()
        || tolerances.len() != out.len()
        || out.len() != path.len()
        || tolerances.iter().any(|t| !t.is_finite() || *t <= 0.0)
        || tolerances.windows(2).any(|w| w[1] <= w[0])
    {
        return Err(
            "building levels need increasing positive tolerances and matching output paths".into(),
        );
    }
    let results = laps::parallel::map(&tolerances, |i, &tolerance| -> Result<_, String> {
        let mut shell = landmark_format::mesh::Model {
            origin: array.plan.origin(),
            tolerance: tolerance as f32,
            lines: vec![],
            templates: vec![],
            sweeps: vec![],
        };
        for part in &array.parts {
            let roof: Vec<_> = part
                .section
                .iter()
                .copied()
                .map(glam::DVec2::from_array)
                .collect();
            if roof.len() < 2
                || !roof.windows(2).all(|w| w[0].x < w[1].x)
                || roof.iter().any(|p| p.y <= 0.)
                || part.ends[0] == part.ends[1]
            {
                return Err("invalid measured hall section or endpoints".into());
            }
            let first_sweep = shell.sweeps.len();
            hall::vault(
                &mut shell,
                array.plan,
                part.ends.map(glam::DVec2::from_array),
                part.base,
                &roof,
                part.roof_surface.material(),
            );
            if matches!(part.roof_surface, RoofSurface::MetalSides) {
                hall::clad(&mut shell.templates[first_sweep], &roof);
            }
            if !part.stations.is_empty() {
                hall::loft(&mut shell, first_sweep, array.plan, &part.stations);
            }
        }
        #[cfg(port_terminal)]
        for crane in &array.cranes {
            gantry::build(&mut shell, array.plan, crane);
        }
        let model = landmark_format::occlusion::bake(&shell);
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
    laps::lap("model and bake barrel-vaulted halls");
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
    let mut json = serde_json::to_string_pretty(&entry_data).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(&entry, json).map_err(|e| format!("{}: {e}", entry.display()))
}

#[derive(serde::Deserialize)]
struct Hall {
    name: String,
    plan: landmark_format::plan::Plan,
    attribution: String,
    map_credit: String,
    parts: Vec<Vault>,
    #[cfg(port_terminal)]
    cranes: Vec<gantry::Gantry>,
}

#[derive(serde::Deserialize)]
struct Vault {
    #[serde(default)]
    stations: Vec<[f64; 5]>,
    roof_surface: RoofSurface,
    ends: [[f64; 2]; 2],
    base: f64,
    section: Vec<[f64; 2]>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum RoofSurface {
    MetalSides,
    PaintedMetal,
    Roofing,
}

impl RoofSurface {
    fn material(&self) -> u8 {
        use landmark_format::mesh::material;
        match self {
            Self::MetalSides | Self::PaintedMetal => material::ARENA_CLADDING,
            Self::Roofing => hall::DARK_MEMBRANE,
        }
    }
}
