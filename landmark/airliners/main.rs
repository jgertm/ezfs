//! The airliners on an airport's stands: landmark/airliners/README.md.

mod kinds;
mod shape;
mod stands;

use std::{collections::BTreeMap, error::Error, fs, path::PathBuf};

use clap::Parser;
use geodesy::Geodetic;
use glam::{DMat3, DQuat, DVec2, DVec3, Vec3};
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{PlacedLevel, Placement},
};
use landmark_records::{osm::Extract, plan::Plan};
use serde::Serialize;

use kinds::KINDS;
use shape::{LEVELS, LIVERIES};
use stands::Parked;

/// Parks airliners on the stands of an airport's map.
#[derive(Parser)]
struct Args {
    /// What the landmarks are called: "SAN FRANCISCO INTL airliners".
    #[arg(long)]
    name: String,
    /// The airport's OpenStreetMap extract.
    #[arg(long)]
    map: PathBuf,
    /// The terrain's blocks.
    #[arg(long)]
    terrain: Vec<PathBuf>,
    /// Where the meshes go, and where they are served from.
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    path: String,
    #[arg(long)]
    entries: PathBuf,
    /// Each airliner, to read and to test.
    #[arg(long)]
    survey: PathBuf,
}

/// The side of the square of ground whose airliners are one landmark for
/// each type and livery, m: one level of detail serves all of it. A choice.
const CELL: f64 = 250.0;

/// The widest texel of a shadow cascade an airliner casts into, m: the
/// cascades to 900 m (`render/src/shadow.rs`).
const SHADOW_TEXEL: f64 = 1.0;

#[derive(Serialize)]
struct Airliner {
    way: i64,
    kind: &'static str,
    length: f32,
    span: f32,
    clearance: f64,
    lat: f64,
    lon: f64,
    /// Above the ellipsoid, between the main legs, m.
    ground: f64,
    /// Where the nose points, degrees from true north.
    heading: f64,
    /// The corners of what it covers, latitude and longitude, degrees.
    outline: Vec<Vec<[f64; 2]>>,
}

/// An entry with the widest shadow texel, which `modeller index` reads.
#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    entry: Entry,
    shadow_max_texel: f64,
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(&args.map)?)?;
    let bounds = map.bounds;
    let plan = Plan::at(Geodetic::from_degrees((bounds.south + bounds.north) / 2.0, (bounds.west + bounds.east) / 2.0, 0.0));
    let ground = landmark_ground::Ground::new(&args.terrain, 13)?;
    let parked = stands::choose(&map, &plan);
    laps::lap("choose the stands");
    // A place of the ground under plan coordinates.
    let stood = |xy: DVec2| -> Result<DVec3, String> {
        let g = geodesy::from_ecef(plan.on_ellipsoid(xy, 0.0));
        let height = ground.height(g.lat.to_degrees(), g.lon.to_degrees()).ok_or("a stand is outside the terrain")?;
        Ok(plan.on_ellipsoid(xy, height))
    };
    let mut survey = Vec::new();
    let mut groups: BTreeMap<(i64, i64, usize, usize), Vec<(DVec3, DQuat)>> = BTreeMap::new();
    for p in &parked {
        let kind = p.kind();
        let half = kind.track / 2.0;
        let nose = stood(p.at(kind.nose_gear, 0.0))?;
        let [left, right] = [stood(p.at(kind.main_gear, half))?, stood(p.at(kind.main_gear, -half))?];
        let foot = (left + right) / 2.0;
        // It stands on its three legs.
        let ahead = (nose - foot).normalize();
        let up = ahead.cross(left - right).normalize();
        let turn = DQuat::from_mat3(&DMat3::from_cols(ahead, up.cross(ahead), up));
        let at = p.at(kind.main_gear, 0.0);
        let livery = (stands::chance(foot, 4) * LIVERIES.len() as f64) as usize;
        let cell = (at / CELL).floor();
        groups.entry((cell.x as i64, cell.y as i64, p.kind, livery)).or_default().push((foot, turn));
        survey.push(record(p, &plan, foot));
    }
    let shapes: Vec<Vec<Vec<landmark_format::mesh::Model>>> = KINDS.iter().map(|k| LIVERIES.iter().map(|&l| (0..LEVELS.len()).map(|n| shape::model(k, l, n)).collect()).collect()).collect();
    laps::lap("make the shapes");
    let mut entries = Vec::new();
    for (n, ((_, _, kind, livery), stands)) in groups.iter().enumerate() {
        entries.push(entry(&args, n, &plan, &shapes[*kind][*livery], KINDS[*kind].name, stands)?);
    }
    laps::lap("place and encode the airliners");
    let mut counts = BTreeMap::new();
    for p in &parked {
        *counts.entry(p.kind().name).or_insert(0) += 1;
    }
    eprintln!("{}: {} airliners on {} lead-in lines: {counts:?}; {} landmarks", args.name, parked.len(), map.ways.iter().filter(|w| w.tags.get("aeroway").is_some_and(|a| a == "parking_position")).count(), entries.len());
    fs::write(&args.entries, serde_json::to_vec(&entries)?)?;
    fs::write(&args.survey, serde_json::to_vec_pretty(&survey)?)?;
    Ok(())
}

fn record(p: &Parked, plan: &Plan, foot: DVec3) -> Airliner {
    let kind = p.kind();
    let g = geodesy::from_ecef(foot);
    let degrees = |xy: &DVec2| {
        let g = geodesy::from_ecef(plan.on_ellipsoid(*xy, 0.0));
        [g.lat.to_degrees(), g.lon.to_degrees()]
    };
    let here = Plan::at(g);
    let ahead = here.of(plan.position((p.wheel + p.ahead * 10.0).extend(0.0))) - here.of(plan.position(p.wheel.extend(0.0)));
    Airliner {
        way: p.way,
        kind: kind.name,
        length: kind.length,
        span: kind.span,
        clearance: kind.clearance(),
        lat: g.lat.to_degrees(),
        lon: g.lon.to_degrees(),
        ground: g.height,
        heading: ahead.x.atan2(ahead.y).to_degrees().rem_euclid(360.0),
        outline: p.outline().iter().map(|part| part.iter().map(degrees).collect()).collect(),
    }
}

/// The landmark of the airliners of one type and livery in a square.
fn entry(args: &Args, n: usize, plan: &Plan, shapes: &[landmark_format::mesh::Model], kind: &str, stands: &[(DVec3, DQuat)]) -> Result<Listed, Box<dyn Error>> {
    let origin = stands.iter().map(|s| s.0).sum::<DVec3>() / stands.len() as f64;
    let placements: Vec<Placement> = stands.iter().map(|&(at, turn)| Placement { translation: (at - origin).as_vec3(), rotation: turn.as_quat(), scale: Vec3::ONE }).collect();
    let (mut low, mut high) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    let mut levels = Vec::new();
    for (level, (model, tolerance)) in shapes.iter().zip(LEVELS).enumerate() {
        let model = landmark_format::mesh::Model { origin, ..model.clone() };
        let mesh = model.mesh();
        for v in &mesh.vertices {
            for p in &placements {
                let at = plan.of(origin + p.point(v.position).as_dvec3());
                (low, high) = (low.min(at), high.max(at));
            }
        }
        let placed = PlacedLevel { model, placements: placements.clone() };
        let bytes = placed.encode()?;
        let file = format!("{n}.{level}.lmk");
        fs::write(args.out.join(&file), &bytes)?;
        levels.push(Level {
            tolerance,
            path: format!("{}/{file}", args.path),
            bytes: bytes.len() as u64,
            inflated: u32::from_le_bytes(bytes[4..8].try_into()?).into(),
            digest: index::digest(&bytes),
            triangles: (mesh.indices.len() / 3 * placements.len()) as u64,
            pavement: None,
        });
    }
    let half = (high - low) / 2.0;
    let centre = plan.position((low + high) / 2.0);
    let tile = index::owner(centre, half.length());
    Ok(Listed {
        entry: Entry {
            name: format!("{} {n}, {kind}", args.name),
            attribution: vec![landmark_records::osm::ATTRIBUTION.into()],
            centre: centre.to_array(),
            half: [plan.east() * half.x, plan.north() * half.y, plan.up() * half.z].map(|v| v.to_array()),
            radius: half.length(),
            thickness: 2.0,
            tile: [u32::from(tile.level), tile.x, tile.y],
            levels,
            lights: None,
        },
        shadow_max_texel: SHADOW_TEXEL,
    })
}
