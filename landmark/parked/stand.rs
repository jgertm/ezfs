//! Landmarks of parked aircraft: a shape's files are written once, and each
//! landmark of it says where its copies stand and in which paint.

use std::{error::Error, fs, path::{Path, PathBuf}};

use glam::{DMat3, DQuat, DVec3};
use landmark_format::{
    index::{self, Copies, Entry, Level},
    mesh::PlacedLevel,
    plan::Plan,
};
use parked::Size;
use serde::Serialize;

/// The widest texel of a shadow cascade that a parked aircraft casts into, m:
/// the cascades to 900 m (`render/src/shadow.rs`).
pub const SHADOW_TEXEL: f64 = 1.0;

/// The finest level that casts a shadow. With it each cascade takes the level
/// that its texel shows (`app/src/landmarks.rs`), and not the one in sight.
pub const SHADOW_LEVEL: usize = 0;

/// An entry with its shadow's settings, which `modeller index` reads.
#[derive(Serialize)]
pub struct Listed {
    #[serde(flatten)]
    pub entry: Entry,
    pub shadow_max_texel: f64,
    pub shadow_level: usize,
}

/// An aircraft at rest: ECEF, m, of the ground between its main wheels, and
/// what turns its axes (forward, left, up) to those of the Earth.
pub type Stand = (DVec3, DQuat);

/// The files of a shape, a level each.
pub struct Files {
    levels: Vec<Level>,
    corners: Vec<DVec3>,
}

/// A tolerance as it is listed.
fn millimetres(tolerance: f32) -> f64 {
    (f64::from(tolerance) * 1000.0).round() / 1000.0
}

/// A level's line in the list. `path` is where it is served.
pub fn listed(path: String, bytes: &[u8], level: &PlacedLevel) -> Level {
    Level {
        tolerance: millimetres(level.model.tolerance),
        path,
        bytes: bytes.len() as u64,
        inflated: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]).into(),
        digest: index::digest(bytes),
        triangles: (level.mesh().indices.len() / 3 * level.placements.len().max(1)) as u64,
        pavement: None,
    }
}

impl Files {
    fn add(&mut self, path: String, bytes: &[u8], level: &PlacedLevel) {
        self.levels.push(listed(path, bytes, level));
        self.corners.extend(level.mesh().vertices.iter().map(|v| v.position.as_dvec3()));
    }

    /// The files of `parked_shape` in `dir`, served from `path`.
    pub fn read(dir: &Path, path: &str) -> Result<Files, Box<dyn Error>> {
        let mut files = Files { levels: vec![], corners: vec![] };
        while let Ok(bytes) = fs::read(dir.join(format!("{}.lmk", files.levels.len()))) {
            files.add(format!("{path}/{}.lmk", files.levels.len()), &bytes, &PlacedLevel::decode(&bytes)?);
        }
        if files.levels.is_empty() {
            return Err(format!("{}: no levels", dir.display()).into());
        }
        Ok(files)
    }

    /// Writes a shape's levels to `out`, which is served from `path`.
    pub fn write(out: &Path, path: &str, name: &str, levels: &[PlacedLevel]) -> Result<Files, Box<dyn Error>> {
        let mut files = Files { levels: vec![], corners: vec![] };
        for (n, level) in levels.iter().enumerate() {
            let (file, bytes) = (format!("{name}.{n}.lmk"), level.encode()?);
            fs::write(out.join(&file), &bytes)?;
            files.add(format!("{path}/{file}"), &bytes, level);
        }
        Ok(files)
    }

    /// The landmark of the copies on `stands`. It is drawn until `thickness`,
    /// m, is too small to see.
    pub fn entry(&self, name: String, plan: &Plan, stands: &[Stand], paint: Vec<[u8; 2]>, thickness: f64) -> Listed {
        let origin = stands.iter().map(|s| s.0).sum::<DVec3>() / stands.len() as f64;
        let round = |v: f64, parts: f64| ((v * parts).round() / parts) as f32;
        let at: Vec<[f32; 7]> = stands.iter().map(|&(foot, turn)| {
            let [x, y, z] = (foot - origin).to_array().map(|v| round(v, 1e3));
            let [i, j, k, w] = turn.to_array().map(|v| round(v, 1e6));
            [x, y, z, i, j, k, w]
        }).collect();
        let (mut low, mut high) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
        for &(foot, turn) in stands {
            for corner in &self.corners {
                let at = plan.of(foot + turn * *corner);
                (low, high) = (low.min(at), high.max(at));
            }
        }
        let half = (high - low) / 2.0;
        let centre = plan.position((low + high) / 2.0);
        let tile = index::owner(centre, half.length());
        let entry = Entry {
            name,
            attribution: vec![landmark_records::osm::ATTRIBUTION.into()],
            centre: centre.to_array(),
            half: [plan.east() * half.x, plan.north() * half.y, plan.up() * half.z].map(|v| v.to_array()),
            radius: half.length(),
            thickness,
            tile: [u32::from(tile.level), tile.x, tile.y],
            levels: self.levels.iter().map(|level| Level { triangles: level.triangles * stands.len() as u64, ..level.clone() }).collect(),
            lights: None,
            copies: Some(Copies { origin: origin.to_array(), at, paint }),
        };
        Listed { entry, shadow_max_texel: SHADOW_TEXEL, shadow_level: SHADOW_LEVEL }
    }
}

/// A value from 0 to 1 for a place: the world's `PARKED_AIRCRAFT` stream
/// at the metre cell of the ellipsoid under it, and what it is for.
pub fn chance(foot: DVec3, purpose: u32) -> f64 {
    let [x, y, z] = noise::surface(foot, 1.0).map(|c| c.floor() as i64 as u32);
    f64::from(noise::xxh32(noise::PARKED_AIRCRAFT.key().0, &[x, y, z, purpose])) / 4_294_967_296.0
}

/// How an aircraft stands on the ground under its nose wheel and its left and
/// right main wheels, ECEF, m.
pub fn on_legs(nose: DVec3, left: DVec3, right: DVec3) -> Stand {
    let foot = (left + right) / 2.0;
    let ahead = (nose - foot).normalize();
    let up = ahead.cross(left - right).normalize();
    (foot, DQuat::from_mat3(&DMat3::from_cols(ahead, up.cross(ahead), up)))
}

/// A parked shape that the tools take: `<where it is served>=<its directory>`,
/// with its sizes beside the directory.
#[derive(Clone, Debug)]
pub struct Shape {
    pub id: String,
    dir: PathBuf,
    path: String,
}

impl std::str::FromStr for Shape {
    type Err = String;

    fn from_str(s: &str) -> Result<Shape, String> {
        let (path, dir) = s.split_once('=').ok_or("not <served>=<directory>")?;
        let id = path.rsplit('/').next().unwrap_or(path).to_string();
        Ok(Shape { id, dir: dir.into(), path: path.to_string() })
    }
}

impl Shape {
    pub fn read(&self) -> Result<(Size, Files), Box<dyn Error>> {
        let size = serde_json::from_slice(&fs::read(self.dir.with_extension("size.json"))?)?;
        Ok((size, Files::read(&self.dir, &self.path)?))
    }
}
