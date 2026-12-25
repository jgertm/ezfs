//! Write the levels of detail of a landmark and its entry in the list of
//! landmarks: the end that every modeller of a landmark shares.
//!
//! A modeller gives a function from a tolerance to a shape. `Outputs::bake`
//! makes each level, bakes its ambient occlusion and writes it. `Written`
//! holds what the entry needs: the levels and the box of their vertices.
use clap::Parser;
use glam::{DVec3, Vec3};
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{Model, PlacedLevel},
    occlusion,
    plan::Plan,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

mod faces;
mod panels;
pub use panels::{cuboid, panel, turned};

/// Where the levels and the entry go: what `//landmark:defs.bzl` passes.
#[derive(clap::Args)]
pub struct Outputs {
    /// The entry for the list of landmarks, JSON.
    #[arg(long)]
    pub entry: PathBuf,
    /// How far each level may be from the finest, m, finest first.
    #[arg(long, value_delimiter = ',', required = true)]
    pub tolerances: Vec<f64>,
    /// Each level's file.
    #[arg(long, value_delimiter = ',', required = true)]
    pub out: Vec<PathBuf>,
    /// Where the site serves each level.
    #[arg(long, value_delimiter = ',', required = true)]
    pub path: Vec<String>,
}

/// The arguments of a modeller that reads a survey and nothing else.
#[derive(Parser)]
#[command(about = "Makes the levels of a landmark from its survey")]
pub struct Args {
    #[arg(long)]
    pub survey: PathBuf,
    #[command(flatten)]
    pub outputs: Outputs,
}

/// The box of some points in the coordinates of a plan, m.
#[derive(Clone, Copy)]
pub struct Extent {
    pub low: DVec3,
    pub high: DVec3,
}

impl Extent {
    pub const EMPTY: Extent = Extent {
        low: DVec3::INFINITY,
        high: DVec3::NEG_INFINITY,
    };

    pub fn and(self, other: Extent) -> Extent {
        Extent {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }

    pub fn middle(&self) -> DVec3 {
        (self.low + self.high) / 2.
    }

    pub fn half(&self) -> DVec3 {
        (self.high - self.low) / 2.
    }
}

/// The levels of a landmark as written, and the box they fill together.
pub struct Written {
    pub levels: Vec<Level>,
    pub extent: Extent,
}

impl Written {
    /// The entry of a landmark whose bounds are the box of its vertices.
    pub fn entry(self, name: String, attribution: Vec<String>, plan: &Plan) -> Entry {
        entry(
            name,
            attribution,
            plan,
            self.extent.middle(),
            self.extent.half(),
            self.levels,
        )
    }
}

/// The entry of a landmark in a box, from the box's middle and half its
/// size in the plan. Its thickness is its height and it has no lights: a
/// caller that knows better replaces them.
pub fn entry(
    name: String,
    attribution: Vec<String>,
    plan: &Plan,
    middle: DVec3,
    half: DVec3,
    levels: Vec<Level>,
) -> Entry {
    let centre = plan.position(middle);
    let radius = half.length();
    let tile = index::owner(centre, radius);
    Entry {
        name,
        attribution,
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
        levels,
        lights: None,
        copies: None,
    }
}

/// A level that stands once, where its model is.
pub fn alone(model: Model) -> PlacedLevel {
    PlacedLevel {
        model,
        faces: Default::default(),
        placements: vec![],
    }
}

/// An entry with one more setting for the list, as `shadow_level`.
pub fn with(entry: &impl Serialize, key: &str, value: impl Into<Value>) -> Result<Value, String> {
    let mut entry = serde_json::to_value(entry).map_err(|e| e.to_string())?;
    entry[key] = value.into();
    Ok(entry)
}

/// Write one level of a built thing: `write`, with each part as long as it
/// is and each face as thick as its body, so that no wall fades.
pub fn write_solid(
    level: PlacedLevel,
    plan: &Plan,
    tolerance: f64,
    out: &Path,
    path: String,
) -> Result<(Level, Extent), String> {
    let mut level = level.measured();
    faces::thicken(&mut level.model, plan);
    write(&level, plan, tolerance, out, path)
}

/// Write one level to a file. Gives how the site serves it, and the box of
/// its vertices at each of its placements.
pub fn write(
    level: &PlacedLevel,
    plan: &Plan,
    tolerance: f64,
    out: &Path,
    path: String,
) -> Result<(Level, Extent), String> {
    let bytes = level.encode()?;
    fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    let mesh = level.mesh();
    let mut extent = Extent::EMPTY;
    let mut include = |offset: Vec3| {
        let p = plan.of(mesh.origin + offset.as_dvec3());
        extent = extent.and(Extent { low: p, high: p });
    };
    for vertex in &mesh.vertices {
        if level.placements.is_empty() {
            include(vertex.position);
        }
        for placement in &level.placements {
            include(placement.point(vertex.position));
        }
    }
    let copies = level.placements.len().max(1);
    // The header has the size of the body as inflated: landmark/src/mesh.rs.
    let body = u32::from_le_bytes(bytes[4..8].try_into().expect("four bytes"));
    let written = Level {
        tolerance,
        path,
        bytes: bytes.len() as u64,
        inflated: u64::from(body) + 8,
        digest: index::digest(&bytes),
        triangles: (mesh.indices.len() / 3 * copies) as u64,
        pavement: None,
    };
    Ok((written, extent))
}

impl Outputs {
    /// Make each level, bake its ambient occlusion and write it.
    pub fn bake(
        &self,
        plan: &Plan,
        make: impl Fn(f64) -> Result<Model, String> + Sync,
    ) -> Result<Written, String> {
        self.write(plan, |_, tolerance| {
            Ok(alone(occlusion::bake(&make(tolerance)?)))
        })
    }

    /// Make each level from its number, 0 the finest, and its tolerance, and
    /// write it as it is.
    pub fn write(
        &self,
        plan: &Plan,
        make: impl Fn(usize, f64) -> Result<PlacedLevel, String> + Sync,
    ) -> Result<Written, String> {
        if self.out.len() != self.tolerances.len()
            || self.path.len() != self.out.len()
            || self.tolerances.iter().any(|t| !t.is_finite() || *t <= 0.)
            || !self.tolerances.windows(2).all(|w| w[0] < w[1])
        {
            return Err(
                "levels need increasing positive tolerances and as many output files and paths"
                    .into(),
            );
        }
        let results = laps::parallel::map(&self.tolerances, |i, &tolerance| -> Result<_, String> {
            write_solid(
                make(i, tolerance)?,
                plan,
                tolerance,
                &self.out[i],
                self.path[i].clone(),
            )
        })
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
        laps::lap("model and write the levels");
        let extent = results.iter().fold(Extent::EMPTY, |all, r| all.and(r.1));
        let levels = results.into_iter().map(|r| r.0).collect();
        Ok(Written { levels, extent })
    }

    /// Write the entry, or an entry with more settings for the list.
    pub fn finish(&self, entry: &impl Serialize) -> Result<(), String> {
        save(&self.entry, entry)
    }
}

/// Read a JSON file.
pub fn load<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let json = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&json).map_err(|e| format!("{}: {e}", path.display()))
}

/// Write a JSON file for people to read too.
pub fn save(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let mut json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(path, json).map_err(|e| format!("{}: {e}", path.display()))
}
