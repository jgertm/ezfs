//! The airliners on an airport's stands and the jet bridges at their doors:
//! landmark/airliners/README.md.

mod bridges;
mod kinds;
mod shape;
mod stands;

use std::{collections::BTreeMap, error::Error, fs, path::PathBuf};

use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3, Quat, Vec3};
use landmark_format::{
    index::{self, Entry},
    mesh::{Faces, PlacedLevel, Placement},
};
use landmark_records::{osm::Extract, plan::Plan};
use parked_stand::{Files, Listed, SHADOW_LEVEL, SHADOW_TEXEL, Shape, Stand, chance, listed, on_legs};
use serde::Serialize;

use kinds::{NARROW, Type, WIDE};
use shape::{LEVELS, LIVERIES};
use stands::Parked;

/// Parks airliners on the stands of an airport's map, and puts its jet
/// bridges to them.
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
    /// The parked shapes of the playable airliners (`landmark/parked`).
    #[arg(long)]
    shape: Vec<Shape>,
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
    /// Each jet bridge, the same.
    #[arg(long)]
    bridges: PathBuf,
}

/// The side of the square of ground whose airliners are one landmark for
/// each type and livery, and whose jet bridges are one, m: one level of detail serves all of it. A choice.
const CELL: f64 = 250.0;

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

#[derive(Serialize)]
struct JetBridge {
    way: i64,
    /// The lead-in line of the airliner that it serves, and the door.
    serves: Option<(i64, usize)>,
    /// From the rotunda's centre to the end of the cab, m.
    length: f64,
    /// The rotunda's centre and the end of the cab, latitude and longitude,
    /// degrees, and the floor above the ellipsoid at each, m.
    rotunda: [f64; 3],
    end: [f64; 3],
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    let map = Extract::from_json(&fs::read_to_string(&args.map)?)?;
    let bounds = map.bounds;
    let plan = Plan::at(Geodetic::from_degrees((bounds.south + bounds.north) / 2.0, (bounds.west + bounds.east) / 2.0, 0.0));
    let ground = landmark_ground::Ground::new(&args.terrain, 13)?;
    let measured = NARROW.iter().map(|(id, name)| {
        let shape = args.shape.iter().find(|s| s.id == *id).ok_or(format!("no --shape {id}"))?;
        let (size, files) = shape.read()?;
        Ok((Type::measured(name, &size), files))
    }).collect::<Result<Vec<(Type, Files)>, Box<dyn Error>>>()?;
    let types: Vec<Type> = measured.iter().map(|m| m.0.clone()).chain(WIDE.iter().map(Type::tabled)).collect();
    let parked = stands::choose(&map, &plan, &types);
    laps::lap("choose the stands");
    // A place of the ground under plan coordinates.
    let stood = |xy: DVec2| -> Result<DVec3, String> {
        let g = geodesy::from_ecef(plan.on_ellipsoid(xy, 0.0));
        let height = ground.height(g.lat.to_degrees(), g.lon.to_degrees()).ok_or("a stand is outside the terrain")?;
        Ok(plan.on_ellipsoid(xy, height))
    };
    let mut survey = Vec::new();
    let mut groups: BTreeMap<(i64, i64, usize, usize), Vec<Stand>> = BTreeMap::new();
    for p in &parked {
        let kind = p.kind;
        let half = kind.track / 2.0;
        let nose = stood(p.at(kind.nose_gear, 0.0))?;
        let [left, right] = [stood(p.at(kind.main_gear, half))?, stood(p.at(kind.main_gear, -half))?];
        let (foot, turn) = on_legs(nose, left, right);
        let at = p.at(kind.main_gear, 0.0);
        let livery = (chance(foot, 4) * LIVERIES.len() as f64) as usize;
        let cell = (at / CELL).floor();
        groups.entry((cell.x as i64, cell.y as i64, p.number, livery)).or_default().push((foot, turn));
        survey.push(record(p, &plan, foot));
    }
    // A playable airliner has one shape, which each livery paints; the
    // others have one for each livery.
    let mut simple: BTreeMap<(usize, usize), Files> = BTreeMap::new();
    let mut entries = Vec::new();
    for (n, ((_, _, kind, livery), stands)) in groups.iter().enumerate() {
        let (files, paint) = match measured.get(*kind) {
            Some((_, files)) => (files, LIVERIES[*livery].paint()),
            None => {
                let files = match simple.entry((*kind, *livery)) {
                    std::collections::btree_map::Entry::Occupied(held) => held.into_mut(),
                    std::collections::btree_map::Entry::Vacant(place) => {
                        let model = |level| shape::model(&WIDE[kind - measured.len()], LIVERIES[*livery], level);
                        let itself = Placement { translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE };
                        let levels: Vec<PlacedLevel> = (0..LEVELS.len()).map(|level| PlacedLevel { model: model(level), faces: Faces::default(), placements: vec![itself] }).collect();
                        place.insert(Files::write(&args.out, &args.path, &format!("{}-{livery}", types[*kind].name), &levels)?)
                    }
                };
                (&*files, vec![])
            }
        };
        entries.push(files.entry(format!("{} {n}, {}", args.name, types[*kind].name), &plan, stands, paint, 2.0));
    }
    laps::lap("place the airliners");
    let under = |xy: DVec2| {
        let g = geodesy::from_ecef(plan.on_ellipsoid(xy, 0.0));
        ground.height(g.lat.to_degrees(), g.lon.to_degrees()).expect("the jet bridges are on the terrain")
    };
    let bridges = bridges::choose(&map, &plan, &parked, &under);
    let place = |xy: DVec2, height: f64| {
        let g = geodesy::from_ecef(plan.on_ellipsoid(xy, height));
        [g.lat.to_degrees(), g.lon.to_degrees(), height]
    };
    let mut spans = Vec::new();
    let mut squares: BTreeMap<(i64, i64), Vec<&bridges::Bridge>> = BTreeMap::new();
    for b in &bridges {
        spans.push(JetBridge { way: b.way, serves: b.serves, length: b.length(), rotunda: place(b.rotunda(), b.floors[0]), end: place(b.end(), b.floors[1]) });
        let cell = (b.cab / CELL).floor();
        squares.entry((cell.x as i64, cell.y as i64)).or_default().push(b);
    }
    for square in squares.values() {
        let levels = bridges::models(square, &plan, &under).into_iter().map(|model| PlacedLevel { model, faces: Faces::default(), placements: vec![] }).collect();
        entries.push(jet_bridges(&args, entries.len(), &plan, levels)?);
    }
    laps::lap("place and encode the jet bridges");
    let mut counts = BTreeMap::new();
    for p in &parked {
        *counts.entry(p.kind.name).or_insert(0) += 1;
    }
    eprintln!("{}: {} airliners on {} lead-in lines: {counts:?}; {} jet bridges of {}, {} at a door; {} landmarks", args.name, parked.len(), map.ways.iter().filter(|w| w.tags.get("aeroway").is_some_and(|a| a == "parking_position")).count(), bridges.len(), map.ways.iter().filter(|w| w.tags.get("aeroway").is_some_and(|a| a == "jet_bridge")).count(), bridges.iter().filter(|b| b.serves.is_some()).count(), entries.len());
    fs::write(&args.entries, serde_json::to_vec(&entries)?)?;
    fs::write(&args.survey, serde_json::to_vec_pretty(&survey)?)?;
    fs::write(&args.bridges, serde_json::to_vec_pretty(&spans)?)?;
    Ok(())
}

fn record(p: &Parked, plan: &Plan, foot: DVec3) -> Airliner {
    let kind = p.kind;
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

/// The landmark of a square's jet bridges.
fn jet_bridges(args: &Args, n: usize, plan: &Plan, shapes: Vec<PlacedLevel>) -> Result<Listed, Box<dyn Error>> {
    let (mut low, mut high) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    let mut levels = Vec::new();
    for (level, placed) in shapes.iter().enumerate() {
        for v in &placed.mesh().vertices {
            let at = plan.of(placed.model.origin + v.position.as_dvec3());
            (low, high) = (low.min(at), high.max(at));
        }
        let bytes = placed.encode()?;
        let file = format!("{n}.{level}.lmk");
        fs::write(args.out.join(&file), &bytes)?;
        levels.push(listed(format!("{}/{file}", args.path), &bytes, placed));
    }
    let half = (high - low) / 2.0;
    let centre = plan.position((low + high) / 2.0);
    let tile = index::owner(centre, half.length());
    Ok(Listed {
        entry: Entry {
            name: format!("{} {n}, jet bridges", args.name),
            attribution: vec![landmark_records::osm::ATTRIBUTION.into()],
            centre: centre.to_array(),
            half: [plan.east() * half.x, plan.north() * half.y, plan.up() * half.z].map(|v| v.to_array()),
            radius: half.length(),
            thickness: 2.0,
            tile: [u32::from(tile.level), tile.x, tile.y],
            levels,
            lights: None,
            copies: None,
        },
        shadow_max_texel: SHADOW_TEXEL,
        shadow_level: SHADOW_LEVEL,
    })
}
