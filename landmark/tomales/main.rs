//! A surface treatment of the real headland, not another copy of its relief.
use clap::Parser;
use glam::DVec3;
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{Model, Ring, Sweep, Template, TemplateVertex, material},
    plan::Plan,
};
use landmark_ground::Ground;
use std::{fs, path::PathBuf};
use terrain::{GRID, TileId};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    block: PathBuf,
    #[arg(long)]
    sources: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    path: String,
    #[arg(long)]
    entry: PathBuf,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a = Args::parse();
    let ground = Ground::new(&[a.block], 13)?;
    let plan = Plan::at(geodesy::Geodetic::from_degrees(38.233, -122.989, 0.));
    let mut model = Model {
        origin: plan.origin(),
        tolerance: 0.25,
        lines: vec![],
        templates: vec![],
        sweeps: vec![],
    };
    // Existing neutral matte stone and weathered pale finish; no emissive surfaces.
    for material in [material::CONCRETE, material::PALE_MASONRY] {
        model.templates.push(Template {
            vertices: [-1., 1.]
                .map(|u| TemplateVertex {
                    u,
                    v: 0.,
                    normal: [0., 1., 0.],
                    material,
                    light: 1.,
                    across: u,
                })
                .to_vec(),
            edges: vec![[0, 1]],
        });
    }
    let sw = TileId::containing(13, 38.225, -122.998);
    let ne = TileId::containing(13, 38.242, -122.980);
    for y in sw.y..=ne.y {
        for x in sw.x..=ne.x {
            let id = TileId { level: 13, x, y };
            let tile = ground.tile(id).ok_or("missing Tomales terrain")?;
            for j in 0..GRID - 1 {
                for i in 0..GRID - 1 {
                    let (lat, lon) = id.sample_position(i, j);
                    if !(38.225..38.242).contains(&lat) || !(-122.998..-122.980).contains(&lon) {
                        continue;
                    }
                    let samples = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)];
                    // Do not paint the water or bridge the channel to Bird Rock.
                    if samples.iter().any(|&(i, j)| tile.water_at(i, j) > 0.1) {
                        continue;
                    }
                    let points = samples.map(|(i, j)| {
                        let (lat, lon) = id.sample_position(i, j);
                        geodesy::to_ecef(geodesy::Geodetic::from_degrees(
                            lat,
                            lon,
                            tile.at(i, j) + 0.25,
                        )) - model.origin
                    });
                    let [p0, p1, p2, p3] = points;
                    let normal = (p1 - p0).cross(p3 - p0).normalize();
                    let bird = ((lat - 38.230129) / 0.0006).powi(2)
                        + ((lon + 122.994193) / 0.0008).powi(2)
                        < 1.;
                    // The grassy ridge stays the terrain's seasonal land colour.
                    // Only the cliff band and the isolated offshore rock are stone.
                    let coast = samples.iter().any(|&(i, j)| {
                        (i.saturating_sub(4)..=(i + 4).min(GRID - 1)).any(|ii| {
                            (j.saturating_sub(4)..=(j + 4).min(GRID - 1))
                                .any(|jj| tile.water_at(ii, jj) > 0.5)
                        })
                    });
                    if !bird && (!coast || normal.dot(plan.up()) > 0.88) {
                        continue;
                    }
                    let rings = [(p0, p1), (p2, p3)].map(|(p, q)| {
                        let right = (q - p).normalize();
                        let up = (normal - right * normal.dot(right)).normalize();
                        Ring {
                            anchor: ((p + q) * 0.5).as_vec3(),
                            right: right.as_vec3(),
                            up: up.as_vec3(),
                            half: [(q - p).length() as f32 * 0.5, 1.],
                            along: 0.,
                            light: 1.,
                            shape: vec![],
                            sky: vec![],
                        }
                    });
                    model.sweeps.push(Sweep {
                        template: u16::from(bird && normal.dot(plan.up()) > 0.7),
                        reach: (p2 - p0).length() as f32 * 0.5,
                        rings: rings.to_vec(),
                    });
                }
            }
        }
    }
    if model.sweeps.is_empty() {
        return Err("no exposed Tomales Point terrain".into());
    }
    let mesh = model.mesh();
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = DVec3::splat(f64::NEG_INFINITY);
    for v in &mesh.vertices {
        let p = plan.of(mesh.origin + v.position.as_dvec3());
        low = low.min(p);
        high = high.max(p);
    }
    let half = (high - low) * 0.5 + DVec3::splat(0.01);
    let centre = plan.position((low + high) * 0.5);
    let radius = half.length();
    let tile = index::owner(centre, radius);
    let bytes = model.encode();
    let sources: serde_json::Value = serde_json::from_slice(&fs::read(a.sources)?)?;
    let entry = Entry {
        name: "Tomales Point and Bird Rock".into(),
        attribution: serde_json::from_value(sources["attribution"].clone())?,
        centre: centre.to_array(),
        half: [
            plan.east() * half.x,
            plan.north() * half.y,
            plan.up() * half.z,
        ]
        .map(|v| v.to_array()),
        radius,
        thickness: half.z * 2.,
        tile: [tile.level as u32, tile.x, tile.y],
        levels: vec![Level {
            tolerance: 0.25,
            path: a.path,
            bytes: bytes.len() as u64,
            inflated: model.inflated_size() as u64,
            digest: index::digest(&bytes),
            triangles: mesh.indices.len() as u64 / 3,
            pavement: None,
        }],
        lights: None,
    };
    fs::write(a.out, bytes)?;
    fs::write(a.entry, serde_json::to_vec_pretty(&entry)?)?;
    Ok(())
}
