//! Place every wind turbine of the inventory (USWTDB, third_party/uswtdb)
//! in a box, and write where the lit ones carry their lights. The
//! downloadable prototype is in metres in the east/north/up frame at the
//! hub. One prototype is built for each project, model and size.
//!
//! **Size.** The inventory gives hub height and rotor diameter. For a
//! turbine it gives neither for, the FAA's height above the ground of
//! its obstacle number (the Digital Obstacle File, surveyor/src/dof.rs)
//! is the blade tip's, and a rule splits it: the rotor diameter is
//! `ROTOR_SHARE` of it, the hub the rest less half the rotor. A turbine
//! with no size and no obstacle number is left out.
//!
//! **Lights.** Which turbines are lit is the FAA's: the surveyor lights
//! each obstacle number by its lighting code. The lights of a project
//! flash together on one controller (FAA AC 70/7460-1L 13.5.3), at the
//! phase of its first turbine's place. The farms of `SCATTERED` follow
//! their own observed cycle (`lights::Farm`): each light on its own clock
//! by the noise of its place, then a pause, then all together, then a pause.
use clap::Parser;
use geodesy::{Geodetic, nad83_to_wgs84, to_ecef};
use glam::{DMat3, DQuat, DVec3, Vec3};
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{Model, PlacedLevel, Placement, Ring, Sweep, Template, TemplateVertex},
    plan::Plan,
};
use landmark_ground::Ground;
use lights::Farm;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, error::Error, fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    inventory: PathBuf,
    /// A state's file of the FAA's Digital Obstacle File.
    #[arg(long)]
    dof: PathBuf,
    /// South, west, north and east edges, degrees.
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
    bounds: Vec<f64>,
    #[arg(long, value_delimiter = ',')]
    grids: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',')]
    terrain: Vec<PathBuf>,
    #[arg(long)]
    entries: PathBuf,
    #[arg(long)]
    positions: PathBuf,
    #[arg(long)]
    survey: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    path: String,
}

#[derive(Deserialize)]
struct Record {
    case_id: u32,
    p_name: String,
    t_manu: String,
    t_model: String,
    t_hh: Option<f32>,
    t_rd: Option<f32>,
    ylat: f64,
    xlong: f64,
    faa_ors: String,
}

#[derive(Serialize)]
struct Turbine {
    id: u32,
    project: String,
    model: String,
    faa: String,
    lat: f64,
    lon: f64,
    ground: f64,
    height: f32,
    diameter: f32,
    /// Whether the size is the rule's, from the FAA's height.
    ruled: bool,
    /// The landmark it is placed in: `Entry::name`.
    group: String,
}

/// The rotor diameter of a turbine sized from the FAA's tip height, as a
/// share of that height: the largest rotor (136 m) and the greatest tip
/// height (499 ft) of the Mulqueeney Ranch repowering, Draft Subsequent
/// EIR, Alameda County, 2020, table 2-2. The resulting hub height, 84 m,
/// is within the table's 80 to 86 m.
const ROTOR_SHARE: f32 = 136.0 / (499.0 * 0.3048);

/// L-864 flashes a minute: AC 150/5345-43J table 3-5 (20 to 40), the
/// middle.
const RATE: u8 = 30;

/// A farm whose lights do not flash together, its box (south, west,
/// north, east) and its cycle.
struct Scattered {
    name: &'static str,
    bounds: [f64; 4],
    scattered: f32,
    dark: f32,
    together: f32,
    rest: f32,
}

/// The dark break of a scattered farm before and after its together
/// part, s: the pilot's 3 s pause.
const BREAK: f32 = 3.0;

/// The long flash of a scattered farm's together part, s: a choice,
/// four times an L-864's 0.5 s flash.
const LONG_FLASH: f32 = 2.0;

/// The middle period of a light's own clock in a scattered part, s: one
/// L-864 flash of 0.5 s each period, so that a few lights at a time
/// flash. A choice: the pilot gives no period.
const OWN_PERIOD: f32 = 5.0;

/// How far a light's own period is from `OWN_PERIOD` at the most, s, by
/// the noise of its place: a choice.
const OWN_SPREAD: f32 = 1.0;

/// The Altamont Pass Wind Resource Area, its box drawn about its
/// projects from Vasco Road to Mulqueeney Ranch. A pilot who flies over
/// it at night describes its lights: first each blinks on its own, then a
/// short pause, then all light up together, and again. The pilot gives
/// 10 s on their own and a `BREAK` pause at each change; on their own
/// each flashes once in about `OWN_PERIOD`; the long flash is
/// `LONG_FLASH`. A cycle is 18 s.
const SCATTERED: [Scattered; 1] = [Scattered {
    name: "Altamont Pass Wind Resource Area",
    bounds: [37.62, -121.76, 37.85, -121.53],
    scattered: 10.0,
    dark: BREAK,
    together: LONG_FLASH,
    rest: BREAK,
}];

fn inside(bounds: [f64; 4], lat: f64, lon: f64) -> bool {
    let [south, west, north, east] = bounds;
    (south..=north).contains(&lat) && (west..=east).contains(&lon)
}

/// The heights above the ground of the windmills of a DOF file by
/// obstacle number, m: columns 1-9, 63-80 and 84-88 (surveyor/src/dof.rs).
fn tips(text: &str) -> BTreeMap<String, f32> {
    text.lines()
        .filter(|line| line.len() > 88 && line.as_bytes()[2] == b'-' && line[62..80].trim() == "WINDMILL")
        .filter_map(|line| Some((line[..9].to_string(), line[83..88].trim().parse::<f32>().ok()? * 0.3048)))
        .collect()
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    let bounds: [f64; 4] = args.bounds.clone().try_into().map_err(|_| "--bounds is south, west, north, east")?;
    let ground = Ground::new(&args.terrain, 13)?;
    let mut grids = args
        .grids
        .iter()
        .map(|p| nadcon::Adjustment::open(p))
        .collect::<Result<Vec<_>, _>>()?;
    // Latin-1: a byte is a character.
    let tips = tips(&fs::read(&args.dof)?.iter().map(|&b| b as char).collect::<String>());
    let mut survey = Vec::new();
    let mut left_out = Vec::new();
    for row in csv::Reader::from_path(&args.inventory)?.deserialize() {
        let r: Record = row?;
        if !inside(bounds, r.ylat, r.xlong) {
            continue;
        }
        let (height, diameter, ruled) = match (r.t_hh, r.t_rd, tips.get(&r.faa_ors)) {
            (Some(h), Some(d), _) => (h, d, false),
            (None, None, Some(&tip)) => (tip * (1.0 - ROTOR_SHARE / 2.0), tip * ROTOR_SHARE, true),
            _ => {
                left_out.push(r.case_id);
                continue;
            }
        };
        let (mut lat, mut lon) = (r.ylat, r.xlong);
        for grid in &mut grids {
            (lat, lon) = grid.horizontal(lat, lon)?;
        }
        let g = nad83_to_wgs84(Geodetic::from_degrees(lat, lon, 0.));
        let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
        let z = ground
            .height(lat, lon)
            .ok_or_else(|| format!("turbine {} outside terrain", r.case_id))?;
        let model = if !r.t_model.is_empty() { r.t_model } else if !ruled { r.t_manu } else { String::new() };
        turbine_rotors::clock(&model).ok_or_else(|| format!("no rotor clock for {model:?} (landmark/turbines/rotors)"))?;
        survey.push(Turbine {
            id: r.case_id,
            project: r.p_name,
            model,
            faa: r.faa_ors,
            lat,
            lon,
            ground: z,
            height,
            diameter,
            ruled,
            group: String::new(),
        });
    }
    eprintln!("{} turbines; left out, without a size: {left_out:?}", survey.len());
    survey.sort_by_key(|t| t.id);
    // One prototype for each project, model and size: named for the
    // project, and for the model and hub height too where a project has
    // more than one.
    let kind = |t: &Turbine| (t.project.clone(), t.model.clone(), t.height.to_bits(), t.diameter.to_bits());
    let mut kinds = BTreeMap::new();
    for t in &survey {
        kinds.entry(t.project.clone()).or_insert_with(std::collections::BTreeSet::new).insert(kind(t));
    }
    for t in &mut survey {
        t.group = if kinds[&t.project].len() > 1 {
            format!("{}, {} at {} m", t.project, if t.model.is_empty() { "unknown model" } else { &t.model }, t.height)
        } else {
            t.project.clone()
        };
    }
    let mut groups = BTreeMap::new();
    for t in &survey {
        groups.entry(&t.group).or_insert_with(Vec::new).push(t);
    }
    let mut entries = Vec::new();
    for (name, group) in &groups {
        entries.push(build(&args, name, group)?);
    }
    laps::lap("place and encode the turbine groups");
    let foot = |t: &Turbine| to_ecef(Geodetic::from_degrees(t.lat, t.lon, 0.));
    // A project's controller: the phase of its first turbine's place.
    let mut controllers = BTreeMap::new();
    for t in &survey {
        controllers.entry(&t.project).or_insert_with(|| lights::phase(foot(t)));
    }
    let positions: BTreeMap<_, _> = survey
        .iter()
        .filter(|t| !t.faa.is_empty())
        .map(|t| {
            let hub = to_ecef(Geodetic::from_degrees(t.lat, t.lon, t.ground + f64::from(t.height)));
            let (farm, phase) = match SCATTERED.iter().find(|s| inside(s.bounds, t.lat, t.lon)) {
                Some(s) => {
                    let [south, west, north, east] = s.bounds;
                    let centre = to_ecef(Geodetic::from_degrees((south + north) / 2., (west + east) / 2., 0.));
                    let mut farm = Farm {
                        rate: RATE,
                        scattered: s.scattered,
                        dark: s.dark,
                        together: s.together,
                        rest: s.rest,
                        start: 0.0,
                        period: OWN_PERIOD,
                        spread: OWN_SPREAD,
                    };
                    farm.start = lights::phase(centre) * farm.cycle() as f32;
                    (farm, lights::phase(foot(t)))
                }
                None => (Farm::synchronised(RATE), controllers[&t.project]),
            };
            (&t.faa, serde_json::json!({"turbine_hub": hub.to_array(), "farm": farm, "phase": phase}))
        })
        .collect();
    fs::write(&args.positions, serde_json::to_vec(&positions)?)?;
    fs::write(&args.entries, serde_json::to_vec(&entries)?)?;
    fs::write(&args.survey, serde_json::to_vec_pretty(&survey)?)?;
    for s in &SCATTERED {
        let count = survey.iter().filter(|t| !t.faa.is_empty() && inside(s.bounds, t.lat, t.lon)).count();
        eprintln!("{}: {count} obstacle numbers on its cycle", s.name);
    }
    Ok(())
}

fn ring(anchor: Vec3, right: Vec3, up: Vec3, half: [f32; 2]) -> Ring {
    Ring {
        anchor,
        right,
        up,
        half,
        along: 0.,
        light: 1.,
        shape: vec![],
        sky: vec![],
    }
}

fn polygon(sides: u16, material: u8) -> Template {
    let vertices = (0..sides)
        .map(|k| {
            let (v, u) = (std::f32::consts::TAU * f32::from(k) / f32::from(sides)).sin_cos();
            TemplateVertex {
                u,
                v,
                normal: [u, v, 0.],
                material,
                light: 1.,
                across: 0.,
            }
        })
        .collect();
    Template {
        vertices,
        edges: (0..sides).map(|k| [k, (k + 1) % sides]).collect(),
    }
}

fn model(origin: DVec3, height: f32, radius: f32, family: usize) -> Model {
    // Hub height and rotor envelope are measured. Chords, taper and the
    // enclosure proportions approximate the photographed tubular families.
    let mut sweeps = vec![Sweep {
        template: 0,
        reach: height / 2.,
        rings: vec![
            ring(-height * Vec3::Z, Vec3::X, Vec3::Y, [radius * 0.045; 2]),
            ring(Vec3::ZERO, Vec3::X, Vec3::Y, [radius * 0.025; 2]),
        ],
    }];
    let hub = radius * 0.085 * Vec3::X;
    sweeps.push(Sweep {
        template: 1,
        reach: radius * 0.1,
        rings: vec![
            ring(-1.4 * hub, Vec3::Y, Vec3::Z, [0., 0.]),
            ring(
                -1.3 * hub,
                Vec3::Y,
                Vec3::Z,
                [radius * 0.041, radius * 0.036],
            ),
            ring(hub, Vec3::Y, Vec3::Z, [radius * 0.029; 2]),
            ring(1.22 * hub, Vec3::Y, Vec3::Z, [0., 0.]),
        ],
    });
    for blade in 0..3 {
        let (s, c) = (std::f32::consts::TAU * blade as f32 / 3.).sin_cos();
        let radial = Vec3::new(0., s, c);
        let chord = Vec3::new(0., c, -s);
        let rings = [(0., 0.012), (0.18, 0.037), (0.68, 0.022), (1., 0.001)]
            .map(|(span, width)| {
                ring(
                    hub + radius * span * radial,
                    Vec3::X,
                    chord,
                    [width * radius * 0.22, width * radius],
                )
            })
            .to_vec();
        sweeps.push(Sweep {
            template: 2,
            reach: radius / 2.,
            rings,
        });
    }
    // The moving parts use the along coordinate as the frame's rotor clock index.
    for sweep in &mut sweeps[1..] {
        for ring in &mut sweep.rings {
            ring.along = family as f32;
        }
    }
    Model {
        origin,
        tolerance: 0.25,
        lines: vec![],
        templates: vec![polygon(12, 11), polygon(8, 78), polygon(6, 79)],
        sweeps,
    }
}

fn build(args: &Args, name: &str, group: &[&Turbine]) -> Result<Entry, Box<dyn Error>> {
    let t = group[0];
    let hub = |t: &Turbine| {
        to_ecef(Geodetic::from_degrees(
            t.lat,
            t.lon,
            t.ground + f64::from(t.height),
        ))
    };
    let origin = group.iter().map(|t| hub(t)).sum::<DVec3>() / group.len() as f64;
    let mut placements = Vec::new();
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = -low;
    for &t in group {
        let plan = Plan::at(Geodetic::from_degrees(t.lat, t.lon, 0.));
        let rotation =
            DQuat::from_mat3(&DMat3::from_cols(plan.east(), plan.north(), plan.up())).as_quat();
        let centre = hub(t);
        let r = f64::from(t.diameter * 0.51);
        let foot = centre - f64::from(t.height) * plan.up();
        low = low
            .min(centre - DVec3::splat(r))
            .min(foot - DVec3::splat(3.));
        high = high
            .max(centre + DVec3::splat(r))
            .max(foot + DVec3::splat(3.));
        placements.push(Placement {
            translation: (centre - origin).as_vec3(),
            rotation,
            scale: Vec3::ONE,
        });
    }
    let placed = PlacedLevel {
        model: model(
            origin,
            t.height,
            t.diameter / 2.,
            turbine_rotors::clock(&t.model).expect("a clock for each model"),
        ),
        faces: Default::default(),
        placements,
    };
    let bytes = placed.encode()?;
    let file = format!(
        "{}.lmk",
        name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect::<String>()
    );
    fs::write(args.out.join(&file), &bytes)?;
    let centre = (low + high) / 2.;
    let half = (high - low) / 2.;
    let radius = half.length();
    let tile = index::owner(centre, radius);
    let level = Level {
        tolerance: 0.25,
        path: format!("{}/{file}", args.path),
        bytes: bytes.len() as u64,
        inflated: u32::from_le_bytes(bytes[4..8].try_into()?).into(),
        digest: index::digest(&bytes),
        triangles: (placed.model.mesh().indices.len() / 3 * group.len()) as u64,
        pavement: None,
    };
    Ok(Entry {
        name: name.to_string(),
        attribution: vec![],
        centre: centre.to_array(),
        half: [DVec3::X * half.x, DVec3::Y * half.y, DVec3::Z * half.z].map(|a| a.to_array()),
        radius,
        thickness: f64::from(t.diameter * 0.045) / 16.,
        tile: [u32::from(tile.level), tile.x, tile.y],
        levels: vec![level],
        lights: None,
        copies: None,
    })
}
