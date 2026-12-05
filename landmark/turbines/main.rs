//! Place the projects along Vasco Road from USWTDB v9.1. The downloadable
//! prototype is in metres in the east/north/up frame at the hub.
use clap::Parser;
use geodesy::{Geodetic, nad83_to_wgs84, to_ecef};
use glam::{DMat3, DQuat, DVec3, Vec3};
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{Model, PlacedLevel, Placement, Ring, Sweep, Template, TemplateVertex},
    plan::Plan,
};
use landmark_ground::Ground;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, error::Error, fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    inventory: PathBuf,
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
}

const PROJECTS: [&str; 6] = [
    "Vasco (repower)",
    "Buena Vista",
    "Diablo Winds",
    "Golden Hills North",
    "Summit Wind Repowering",
    "Golden Hills",
];

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    let ground = Ground::new(&args.terrain, 13)?;
    let mut grids = args
        .grids
        .iter()
        .map(|p| nadcon::Adjustment::open(p))
        .collect::<Result<Vec<_>, _>>()?;
    let mut survey = Vec::new();
    for row in csv::Reader::from_path(&args.inventory)?.deserialize() {
        let r: Record = row?;
        if !PROJECTS.contains(&r.p_name.as_str()) {
            continue;
        }
        // Project names are not globally unique.
        if !(37.6..37.85).contains(&r.ylat) || !(-121.85..-121.5).contains(&r.xlong) {
            continue;
        }
        let (mut lat, mut lon) = (r.ylat, r.xlong);
        for grid in &mut grids {
            (lat, lon) = grid.horizontal(lat, lon)?;
        }
        let g = nad83_to_wgs84(Geodetic::from_degrees(lat, lon, 0.));
        let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
        let z = ground
            .height(lat, lon)
            .ok_or_else(|| format!("turbine {} outside terrain", r.case_id))?;
        survey.push(Turbine {
            id: r.case_id,
            project: r.p_name,
            model: r.t_model,
            faa: r.faa_ors,
            lat,
            lon,
            ground: z,
            height: r.t_hh.ok_or("missing hub height")?,
            diameter: r.t_rd.ok_or("missing rotor diameter")?,
        });
    }
    survey.sort_by_key(|t| t.id);
    let mut groups = BTreeMap::new();
    for t in &survey {
        groups.entry(&t.project).or_insert_with(Vec::new).push(t);
    }
    let mut entries = Vec::new();
    for group in groups.values() {
        entries.push(build(&args, group)?);
    }
    laps::lap("place and encode Altamont turbine groups");
    // One independent clock per project. Rates within the FAA tolerance
    // reproduce the observed beat. Site-specific settings are unverified.
    // FAA AC 70/7460-1M Change 1, wind turbine lighting diagram (30 ± 3 fpm).
    let clocks: BTreeMap<_, _> = PROJECTS
        .iter()
        .zip([30u8, 28, 31, 29, 33, 32])
        .map(|(&project, rate)| {
            let first = survey
                .iter()
                .find(|t| t.project == project)
                .expect("project in snapshot");
            let foot = to_ecef(Geodetic::from_degrees(first.lat, first.lon, 0.));
            (project, (rate, lights::phase(foot) * 0.08))
        })
        .collect();
    let positions: BTreeMap<_, _> = survey
        .iter()
        .filter(|t| !t.faa.is_empty())
        .map(|t| {
            let hub = to_ecef(Geodetic::from_degrees(
                t.lat,
                t.lon,
                t.ground + f64::from(t.height),
            ));
            let (rate, phase) = clocks[t.project.as_str()];
            (
                &t.faa,
                serde_json::json!({"turbine_hub":hub.to_array(),"rate":rate,"phase":phase}),
            )
        })
        .collect();
    fs::write(&args.positions, serde_json::to_vec(&positions)?)?;
    fs::write(&args.entries, serde_json::to_vec(&entries)?)?;
    fs::write(&args.survey, serde_json::to_vec_pretty(&survey)?)?;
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

fn build(args: &Args, group: &[&Turbine]) -> Result<Entry, Box<dyn Error>> {
    let t = group[0];
    if group.iter().any(|site| {
        site.model != t.model || site.height != t.height || site.diameter != t.diameter
    }) {
        return Err(format!("{} now requires more than one turbine prototype", t.project).into());
    }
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
            PROJECTS.iter().position(|&p| p == t.project).unwrap(),
        ),
        placements,
    };
    let bytes = placed.encode()?;
    let file = format!("{}.lmk", t.model.replace('/', "_"));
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
        name: t.project.clone(),
        attribution: vec![],
        centre: centre.to_array(),
        half: [DVec3::X * half.x, DVec3::Y * half.y, DVec3::Z * half.z].map(|a| a.to_array()),
        radius,
        thickness: f64::from(t.diameter * 0.045) / 16.,
        tile: [u32::from(tile.level), tile.x, tile.y],
        levels: vec![level],
        lights: None,
    })
}
