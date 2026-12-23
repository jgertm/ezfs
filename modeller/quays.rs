//! Build one shared frame and one shared jib section for a rail-mounted fleet.
use clap::Parser;
use gantry::container::Frame;
use glam::{DMat3, DQuat, DVec3};
mod containers;
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{Model, PlacedLevel, Placement, material},
    plan::Plan,
};
use serde::Deserialize;
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long, value_enum)]
    kind: Kind,
    #[arg(long)]
    survey: PathBuf,
    #[arg(long, default_value_t = 0)]
    storage_yard: i64,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long, value_delimiter = ',', required = true)]
    tolerances: Vec<f64>,
    #[arg(long, value_delimiter = ',', required = true)]
    out: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',', required = true)]
    path: Vec<String>,
}
#[derive(Deserialize)]
struct Crane {
    at: [f64; 3],
    inland: [f64; 2],
    width: f64,
    measured_gauge: Option<f64>,
    runway: f64,
    mast: f64,
    back: f64,
    tip: Option<[f64; 2]>,
    jib_width: Option<f64>,
    leg: Option<f64>,
    deck_depth: Option<f64>,
    boom_depth: Option<f64>,
}
#[derive(Deserialize)]
struct Berth {
    at: [f64; 3],
    along: [f64; 2],
    inland: [f64; 2],
    length: f64,
    width: f64,
    above_sea: f64,
}
#[derive(clap::ValueEnum, Clone, Copy)]
enum Kind {
    Frames,
    Booms,
    Wharves,
    Containers,
}
#[derive(Deserialize)]
struct Survey {
    name: String,
    plan: Plan,
    rail_gauge: f64,
    portal_clearance: f64,
    source: String,
    map_credit: String,
    cranes: Vec<Crane>,
    berths: Vec<Berth>,
    storage: Vec<containers::Yard>,
    exclusions: Vec<containers::Exclusion>,
}

fn median(values: impl Iterator<Item = f64>) -> Result<f64, String> {
    let mut v: Vec<_> = values.filter(|x| x.is_finite() && *x > 0.).collect();
    v.sort_unstable_by(f64::total_cmp);
    v.get(v.len() / 2)
        .copied()
        .ok_or("no usable crane dimensions".into())
}
fn typical(s: &Survey) -> Result<Frame, String> {
    let c = &s.cranes;
    Ok(Frame {
        width: median(c.iter().map(|c| c.width))?,
        gauge: s.rail_gauge,
        portal: s.portal_clearance,
        boom_depth: median(c.iter().filter_map(|c| c.boom_depth))?,
        runway: median(c.iter().map(|c| c.runway))?,
        mast: median(c.iter().map(|c| c.mast))?,
        back: median(c.iter().map(|c| c.back))?,
        leg: median(c.iter().filter_map(|c| c.leg))?,
        jib_width: median(c.iter().filter_map(|c| c.jib_width))?,
        depth: median(c.iter().filter_map(|c| c.deck_depth))?,
    })
}
fn placement(at: DVec3, x: DVec3, y: DVec3, scale: DVec3) -> Placement {
    Placement {
        translation: at.as_vec3(),
        rotation: DQuat::from_mat3(&DMat3::from_cols(x, y, x.cross(y)))
            .as_quat()
            .normalize(),
        scale: scale.as_vec3(),
    }
}
fn horizontal(plan: Plan, v: [f64; 2]) -> DVec3 {
    plan.east() * v[0] + plan.north() * v[1]
}

fn make(s: &Survey, f: &Frame, kind: Kind, tolerance: f64) -> Result<PlacedLevel, String> {
    let p = s.plan;
    // The prototype's Z is up. Bake it at the pole, where ECEF Z is
    // also up, then store offsets relative to the real group's WGS 84 origin.
    let mut model = Model {
        origin: geodesy::to_ecef(geodesy::Geodetic::from_degrees(90., 0., 0.)),
        tolerance: tolerance as f32,
        lines: vec![],
        templates: vec![],
        sweeps: vec![],
    };
    let mut placements = Vec::new();
    match kind {
        Kind::Frames | Kind::Booms => {
            match kind {
                Kind::Frames => gantry::container::frame(&mut model, f),
                _ => gantry::container::member(&mut model, f.gauge),
            }
            for c in &s.cranes {
                let y = horizontal(p, c.inland);
                let x = y.cross(p.up());
                let at = p.position(DVec3::from_array(c.at)) - p.origin();
                if matches!(kind, Kind::Frames) {
                    placements.push(placement(
                        at,
                        x,
                        y,
                        DVec3::new(
                            c.width / f.width,
                            c.measured_gauge.unwrap_or(s.rail_gauge) / f.gauge,
                            c.runway / f.runway,
                        ),
                    ));
                } else if let Some([reach, rise]) = c.tip {
                    let half = f.jib_width * c.width / f.width / 2.;
                    let sides = if tolerance >= f.jib_width {
                        vec![0.]
                    } else {
                        vec![-half, half]
                    };
                    for side in sides {
                        let hinge = at + x * side + p.up() * c.runway;
                        let tip = hinge - y * reach + p.up() * rise;
                        let member = |a: DVec3, b: DVec3, w: f64, h: f64| {
                            let line = b - a;
                            placement(
                                a,
                                x,
                                line.normalize(),
                                DVec3::new(w, line.length() / f.gauge, h),
                            )
                        };
                        placements.push(member(hinge, tip, f.leg, f.boom_depth));
                    }
                }
            }
        }
        Kind::Containers => containers::make(&mut model, s, tolerance),
        Kind::Wharves => {
            model.origin = p.origin();
            // A closed concrete apron from its surveyed top to the EGM2008
            // waterline. Its first rail gauge of working area follows the quay.
            for b in &s.berths {
                let inward = horizontal(p, b.inland);
                let start = p.position(DVec3::from_array(b.at)) + inward * b.width / 2.
                    - p.up() * b.above_sea / 2.;
                let end = start + horizontal(p, b.along) * b.length;
                let mut beam = gantry::members(&mut model, inward, p.up(), 0., material::CONCRETE);
                beam(start, end, b.width, b.above_sea);
            }
        }
    }
    let mut model = landmark_format::occlusion::bake(&model);
    model.origin = p.origin();
    Ok(PlacedLevel { model, placements })
}
fn main() -> Result<(), String> {
    let a = Args::parse();
    let mut s: Survey = serde_json::from_slice(&fs::read(a.survey).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if a.storage_yard != 0 {
        s.storage.retain(|y| y.id == a.storage_yard);
        s.name = format!("{} yard {}", s.name, a.storage_yard);
    }
    if a.tolerances.len() != a.out.len()
        || a.out.len() != a.path.len()
        || a.tolerances.iter().any(|v| !v.is_finite() || *v <= 0.)
        || !a.tolerances.windows(2).all(|w| w[0] < w[1])
    {
        return Err("invalid output level list".into());
    }
    let f = typical(&s)?;
    let results = laps::parallel::map(&a.tolerances, |i, &tolerance| -> Result<_, String> {
        let group = make(&s, &f, a.kind, tolerance)?;
        let bytes = group.encode()?;
        let mesh = group.model.mesh();
        let mut lo = DVec3::splat(f64::INFINITY);
        let mut hi = -lo;
        for v in &mesh.vertices {
            let mut include = |xyz| {
                let p = s.plan.of(mesh.origin + xyz);
                lo = lo.min(p);
                hi = hi.max(p);
            };
            if group.placements.is_empty() {
                include(v.position.as_dvec3());
            } else {
                for q in &group.placements {
                    include(q.point(v.position).as_dvec3());
                }
            }
        }
        let copies = group.placements.len().max(1) as u64;
        let level = Level {
            path: a.path[i].clone(),
            bytes: bytes.len() as u64,
            inflated: u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as u64 + 8,
            digest: index::digest(&bytes),
            tolerance,
            triangles: copies * mesh.indices.len() as u64 / 3,
            pavement: None,
        };
        fs::write(&a.out[i], bytes).map_err(|e| e.to_string())?;
        Ok((level, lo, hi))
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    laps::lap("place and bake quay geometry");
    let lo = results
        .iter()
        .map(|r| r.1)
        .reduce(DVec3::min)
        .ok_or("empty levels")?;
    let hi = results.iter().map(|r| r.2).reduce(DVec3::max).unwrap();
    let half = (hi - lo) / 2.;
    let centre = s.plan.position((hi + lo) / 2.);
    let radius = half.length();
    let t = index::owner(centre, radius);
    let part = match a.kind {
        Kind::Frames => "crane portals",
        Kind::Booms => "crane booms",
        Kind::Wharves => "working wharves",
        Kind::Containers => "container storage yards",
    };
    let entry = Entry {
        name: format!("{} {part}", s.name),
        attribution: vec![s.source, s.map_credit],
        centre: centre.to_array(),
        half: [
            s.plan.east() * half.x,
            s.plan.north() * half.y,
            s.plan.up() * half.z,
        ]
        .map(|v| v.to_array()),
        radius,
        thickness: hi.z - lo.z,
        tile: [t.level as u32, t.x, t.y],
        levels: results.into_iter().map(|r| r.0).collect(),
        lights: None,
    };
    let mut entry = serde_json::to_value(&entry).map_err(|e| e.to_string())?;
    if matches!(a.kind, Kind::Containers) {
        entry["shadow_level"] = serde_json::json!(1);
        // The stacks stand 2.9 m apart in blocks 17 m wide, so a map whose
        // texel is up to three containers' 2.438 m width still holds a
        // block: to 5.4 km. A coarser map leaves them out.
        entry["shadow_max_texel"] = serde_json::json!(3. * 2.438);
    }
    fs::write(
        a.entry,
        serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
