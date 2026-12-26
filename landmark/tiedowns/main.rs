//! The light aircraft on the aprons of a region's airfields: README.md.

mod kinds;
mod places;

use std::{collections::BTreeMap, error::Error, fs, path::PathBuf};

use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark_records::{osm::Extract, plan::Plan};
use parked::Size;
use parked_stand::{Files, Listed, Shape, Stand, chance, on_legs};
use serde::{Deserialize, Serialize};

use kinds::{KINDS, Kind};
use places::{Field, Parked, Rule};

/// Parks light aircraft at the airfields of a region.
#[derive(Parser)]
struct Args {
    /// What the landmarks are called.
    #[arg(long)]
    name: String,
    /// The map about each airfield: `surveyor osm-airfields`.
    #[arg(long)]
    airfields: PathBuf,
    /// The FAA's records of airports, `APT_BASE.csv`. One that says that its
    /// airport has no tie-downs keeps it empty.
    #[arg(long)]
    records: PathBuf,
    /// The measured airports (`surveyor airport`), for their buildings.
    #[arg(long)]
    survey_of: Vec<PathBuf>,
    /// The terrain's blocks.
    #[arg(long)]
    terrain: Vec<PathBuf>,
    /// The parked shapes of the light aircraft (`landmark/parked`).
    #[arg(long)]
    shape: Vec<Shape>,
    #[arg(long)]
    entries: PathBuf,
    /// Each aircraft, to read and to test.
    #[arg(long)]
    survey: PathBuf,
}

/// The side of the square of ground whose aircraft of one type and livery
/// are landmarks, m, and how many are one: choices, for the budget of a
/// landmark (`landmark/src/budget.rs`) and for near ones to be finer than far
/// ones.
const CELL: f64 = 125.0;
const TOGETHER: usize = 3;

/// The smallest and the largest share of its places that an airfield has
/// aircraft on: choices.
const HELD: [f64; 2] = [0.55, 0.85];

/// They are drawn until this is too small to see, m: about the width of a
/// fuselage.
const THICKNESS: f64 = 1.0;

/// What a random choice is for: `chance`.
#[derive(Clone, Copy)]
enum Toss {
    Field = 10,
    Held,
    Kind,
    Livery,
}

/// What a measured airport has of its buildings, in its own plan.
#[derive(Deserialize)]
struct Measured {
    plan: Axes,
    buildings: Vec<Building>,
}

#[derive(Deserialize)]
struct Axes {
    origin: DVec3,
    east: DVec3,
    north: DVec3,
}

#[derive(Deserialize)]
struct Building {
    outline: Vec<DVec2>,
}

impl Measured {
    /// Its buildings' corners, ECEF, m.
    fn corners(&self) -> Vec<Vec<DVec3>> {
        self.buildings.iter().map(|b| b.outline.iter().map(|c| self.plan.origin + self.plan.east * c.x + self.plan.north * c.y).collect()).collect()
    }
}

#[derive(Serialize)]
struct Light {
    /// Its airfield's number in the map.
    airfield: usize,
    kind: &'static str,
    rule: Rule,
    /// The apron's way, or the tie-down's node.
    of: i64,
    lat: f64,
    lon: f64,
    /// Above the ellipsoid, between the main wheels, m.
    ground: f64,
    /// The corners of what it covers, latitude and longitude, degrees.
    outline: Vec<Vec<[f64; 2]>>,
}

fn pick(shares: impl Iterator<Item = f64>, toss: f64) -> usize {
    let mut left = toss;
    shares.into_iter().position(|share| { left -= share; left < 0.0 }).unwrap_or(0)
}

/// The aircraft of an airfield, in its plan.
fn choose(field: &Field, plan: &Plan, sizes: &[Size]) -> Vec<Parked> {
    let toss = |p: DVec2, purpose: Toss| chance(plan.position(p.extend(0.0)), purpose as u32);
    let share = HELD[0] + (HELD[1] - HELD[0]) * toss(DVec2::ZERO, Toss::Field);
    let mut parked: Vec<Parked> = Vec::new();
    for place in field.places() {
        let kind = pick(KINDS.iter().map(|k| k.share), toss(place.at, Toss::Kind));
        // The type that the noise says, or the next that fits.
        let fits = (0..KINDS.len()).map(|n| (kind + n) % KINDS.len()).find_map(|kind| {
            let livery = (toss(place.at, Toss::Livery) * KINDS[kind].liveries.len() as f64) as usize;
            let one = Parked::on(place, [kind, livery], sizes);
            (field.clear(&one, sizes) && parked.iter().all(|other| Field::apart(&one, other, sizes))).then_some(one)
        });
        parked.extend(fits);
    }
    // An airfield with a place is not empty.
    let first = parked.first().copied();
    let (mapped, mut rows): (Vec<_>, Vec<_>) = parked.into_iter().filter(|p| toss(p.place.at, Toss::Held) < share).partition(|p| p.place.rule == Rule::Mapped);
    if rows.len() > field.most() {
        rows.sort_by(|a, b| field.building(a.foot).total_cmp(&field.building(b.foot)));
        rows.truncate(field.most());
    }
    let held: Vec<Parked> = mapped.into_iter().chain(rows).collect();
    if held.is_empty() { first.into_iter().collect() } else { held }
}

/// The airports whose records say that they have no tie-downs, latitude and
/// longitude, degrees: `TRNS_STRG_TIE_FLAG`, the parking of visiting aircraft
/// at tie-downs, is `N`. Most of the records with none leave it blank.
fn without(records: &PathBuf) -> Result<Vec<(f64, f64)>, Box<dyn Error>> {
    let mut table = csv::Reader::from_path(records)?;
    let heads = table.headers()?.clone();
    let column = |name: &str| heads.iter().position(|h| h == name).ok_or(format!("{}: no {name}", records.display()));
    let [lat, lon, flag, site] = [column("LAT_DECIMAL")?, column("LONG_DECIMAL")?, column("TRNS_STRG_TIE_FLAG")?, column("SITE_TYPE_CODE")?];
    let mut found = Vec::new();
    for row in table.byte_records() {
        let row = row?;
        if &row[flag] == b"N" && &row[site] == b"A" {
            let number = |n: usize| -> Result<f64, Box<dyn Error>> { Ok(std::str::from_utf8(&row[n])?.parse()?) };
            found.push((number(lat)?, number(lon)?));
        }
    }
    Ok(found)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    let maps: Vec<Extract> = serde_json::from_slice(&fs::read(&args.airfields)?)?;
    let ground = landmark_ground::Ground::new(&args.terrain, 13)?;
    let measured: Vec<Vec<Vec<DVec3>>> = args.survey_of.iter().map(|path| Ok(serde_json::from_slice::<Measured>(&fs::read(path)?)?.corners())).collect::<Result<_, Box<dyn Error>>>()?;
    let without = without(&args.records)?;
    let shapes: Vec<(&Kind, (Size, Files))> = KINDS.iter().map(|kind| {
        let shape = args.shape.iter().find(|s| s.id == kind.id).ok_or(format!("no --shape {}", kind.id))?;
        Ok((kind, shape.read()?))
    }).collect::<Result<_, Box<dyn Error>>>()?;
    let sizes: Vec<Size> = shapes.iter().map(|s| s.1.0.clone()).collect();
    laps::lap("read the maps and the shapes");
    let made = laps::parallel::map(&maps, |number, map| -> Result<(Vec<Light>, Vec<Listed>), String> {
        let b = map.bounds;
        if without.iter().any(|&(lat, lon)| b.contains(lat, lon)) {
            return Ok((vec![], vec![]));
        }
        let plan = Plan::at(Geodetic::from_degrees((b.south + b.north) / 2.0, (b.west + b.east) / 2.0, 0.0));
        let flat = |lat, lon| plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0))).truncate();
        let degrees = |xy: DVec2| { let g = geodesy::from_ecef(plan.on_ellipsoid(xy, 0.0)); [g.lat.to_degrees(), g.lon.to_degrees()] };
        let field = Field::of(map, measured.iter().flatten().map(|b| b.iter().map(|&c| plan.of(c).truncate()).collect()).filter(|b: &Vec<DVec2>| b.len() > 2 && b[0].length() < 10_000.0).collect(), &flat, &sizes);
        // Those at the region's edge can be off its terrain.
        let stood = |xy: DVec2| -> Option<DVec3> { let [lat, lon] = degrees(xy); Some(plan.on_ellipsoid(xy, ground.height(lat, lon)?)) };
        let (mut survey, mut groups) = (Vec::new(), BTreeMap::<_, Vec<Stand>>::new());
        for p in choose(&field, &plan, &sizes) {
            let size = &sizes[p.kind];
            let (ahead, half) = (p.place.ahead, p.place.ahead.perp() * f64::from(size.track) / 2.0);
            let [Some(nose), Some(left), Some(right)] = [p.foot + ahead * f64::from(size.nose_gear), p.foot + half, p.foot - half].map(stood) else { continue };
            let stand = on_legs(nose, left, right);
            let g = geodesy::from_ecef(stand.0);
            survey.push(Light { airfield: number, kind: KINDS[p.kind].id, rule: p.place.rule, of: p.place.of, lat: g.lat.to_degrees(), lon: g.lon.to_degrees(), ground: g.height, outline: p.outline(&sizes).iter().map(|part| part.iter().map(|&xy| degrees(xy)).collect()).collect() });
            let cell = (p.foot / CELL).floor();
            groups.entry((cell.x as i64, cell.y as i64, p.kind, p.livery)).or_default().push(stand);
        }
        let entries = groups.iter().flat_map(|(key, stands)| stands.chunks(TOGETHER).map(move |some| (key, some))).enumerate().map(|(n, ((_, _, kind, livery), stands))| {
            let (kind, (_, files)) = &shapes[*kind];
            files.entry(format!("{} {number}.{n}, {}", args.name, kind.name), &plan, stands, kind.liveries[*livery].paint(), THICKNESS)
        }).collect();
        Ok((survey, entries))
    });
    let (mut survey, mut entries) = (Vec::new(), Vec::new());
    for one in made {
        let (lights, listed) = one?;
        survey.extend(lights);
        entries.extend(listed);
    }
    laps::lap("park the light aircraft");
    let mut counts = BTreeMap::new();
    for light in &survey {
        *counts.entry(light.kind).or_insert(0) += 1;
    }
    eprintln!("{}: {} at {} airfields: {counts:?}; {} landmarks", args.name, survey.len(), survey.iter().map(|l| l.airfield).collect::<std::collections::BTreeSet<_>>().len(), entries.len());
    fs::write(&args.entries, serde_json::to_vec(&entries)?)?;
    fs::write(&args.survey, serde_json::to_vec(&survey)?)?;
    Ok(())
}
