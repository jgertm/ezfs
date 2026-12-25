//! Writes the levels, the index entry and the course of a
//! fly-through tunnel along a surveyed straight hall.
use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::index::{self, Entry, Level};
use landmark_ground::Ground;
use std::{fs, path::PathBuf};
use tunnel::{Detail, Line, Section};

#[derive(Parser)]
#[command(about = "Makes a fly-through tunnel along a surveyed hall")]
struct Cli {
    /// The hall's survey (`surveyor_halls`).
    #[arg(long)]
    survey: PathBuf,
    /// The built terrain's block directories, which the floor clears.
    #[arg(long, value_delimiter = ',', required = true)]
    terrain: Vec<PathBuf>,
    /// The published change in floor height per metre toward the east end.
    #[arg(long, allow_hyphen_values = true)]
    eastward_grade: f64,
    /// Half the clear width and the clear height, m.
    #[arg(long, value_delimiter = ',', required = true)]
    clear: Vec<f64>,
    /// The share of the outer wall's height that is the heavy fascia.
    #[arg(long)]
    fascia_share: f64,
    /// The distance between ribs, m.
    #[arg(long)]
    rib_pitch: f64,
    /// The distance between bays, the lengths of the left and right bays, and their depth, m.
    #[arg(long, value_delimiter = ',', required = true)]
    bays: Vec<f64>,
    /// The map's bridges with their axes (`spans`) and their decks'
    /// edges (the bridges' summaries): the tunnel opens under each deck
    /// that crosses it.
    #[arg(long)]
    bridges: PathBuf,
    #[arg(long)]
    bridge_summaries: PathBuf,
    #[arg(long)]
    name: String,
    #[arg(long)]
    entry: PathBuf,
    /// The way through it, `tunnel::Course` as JSON.
    #[arg(long)]
    course: PathBuf,
    #[arg(long, value_delimiter = ',', required = true)]
    tolerances: Vec<f64>,
    #[arg(long, value_delimiter = ',', required = true)]
    out: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',', required = true)]
    path: Vec<String>,
}

#[derive(serde::Deserialize)]
struct Hall {
    plan: landmark_format::plan::Plan,
    attribution: String,
    map_credit: String,
    parts: Vec<Part>,
}

#[derive(serde::Deserialize)]
struct Part {
    stations: Vec<[f64; 5]>,
    ends: [[f64; 2]; 2],
}

#[derive(serde::Deserialize)]
struct Spans {
    spans: Vec<Span>,
}

#[derive(serde::Deserialize)]
struct Span {
    id: i64,
    /// Latitude and longitude, degrees.
    axis: Vec<[f64; 2]>,
}

#[derive(serde::Deserialize)]
struct Summary {
    id: i64,
    /// The deck's edges either side of its axis, m.
    edges: [f64; 2],
}

/// How far beyond a deck's edge the tunnel stays open, m.
const DECK_MARGIN: f64 = 2.0;
/// The shortest stretch of tunnel between two open stretches, m: less,
/// and the two are one.
const SHORTEST_RUN: f64 = 30.0;

/// The stretches of the axis under the decks of the map's bridges,
/// widened by `DECK_MARGIN` and by the skew across the tunnel's outer
/// width, merged and in order.
fn gaps(spans: &PathBuf, summaries: &PathBuf, plan: &landmark_format::plan::Plan, ends: [DVec2; 2], outer: f64) -> Result<Vec<[f64; 2]>, String> {
    let read = |p: &PathBuf| fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let spans: Spans = serde_json::from_slice(&read(spans)?).map_err(|e| format!("{}: {e}", spans.display()))?;
    let summaries: Vec<Summary> = serde_json::from_slice(&read(summaries)?).map_err(|e| format!("{}: {e}", summaries.display()))?;
    let widths: std::collections::HashMap<i64, f64> = summaries.iter().map(|s| (s.id, s.edges[0].abs().max(s.edges[1].abs()))).collect();
    let axis = (ends[1] - ends[0]).normalize();
    let length = ends[0].distance(ends[1]);
    let flat = |p: &[f64; 2]| plan.of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(p[0], p[1], 0.0))).truncate();
    let mut gaps: Vec<[f64; 2]> = vec![];
    for span in &spans.spans {
        let Some(&half) = widths.get(&span.id) else { continue };
        let points: Vec<DVec2> = span.axis.iter().map(flat).collect();
        if points.iter().all(|p| p.distance(ends[0]) > length + 1000.0) {
            continue;
        }
        for w in points.windows(2) {
            let side = |p: DVec2| axis.perp_dot(p - ends[0]);
            let (a, b) = (side(w[0]), side(w[1]));
            if a * b > 0.0 || a == b {
                continue;
            }
            let at = w[0] + (w[1] - w[0]) * (a / (a - b));
            let s = (at - ends[0]).dot(axis);
            let d = (w[1] - w[0]).normalize();
            let (sin, cos) = (axis.perp_dot(d).abs(), axis.dot(d).abs());
            let reach = (half + DECK_MARGIN) / sin + outer * cos / sin;
            let (from, to) = ((s - reach).max(0.0), (s + reach).min(length));
            if from < to {
                gaps.push([from, to]);
            }
        }
    }
    gaps.sort_by(|x, y| x[0].total_cmp(&y[0]));
    let mut merged: Vec<[f64; 2]> = vec![];
    for g in gaps {
        match merged.last_mut() {
            Some(last) if g[0] < last[1] + SHORTEST_RUN => last[1] = last[1].max(g[1]),
            _ => merged.push(g),
        }
    }
    Ok(merged)
}

/// How the floor clears the drawn ground: stations every 15 m, 0.3 m
/// above the ground, which a coarser level of the drawn terrain can
/// stand above the samples by. Toward higher ground, a ramp of 3%, a gentle
/// climb at any speed, and a look 150 m beyond each end, about the
/// distance an aircraft needs to set up its approach to the portal.
/// Choices.
const CLEARING: tunnel::Clearing = tunnel::Clearing { spacing: 15.0, clearance: 0.3, ramp: 0.03, beyond: 150.0 };
/// The spacing of the ground samples under the floor, m.
const SAMPLE: f64 = 1.5;

fn main() -> Result<(), String> {
    let cli = Cli::parse();
    if cli.clear.len() != 2 || cli.bays.len() != 4 {
        return Err("--clear takes two numbers and --bays four".into());
    }
    if cli.tolerances.len() != 3 || cli.out.len() != 3 || cli.path.len() != 3 {
        return Err("a tunnel has three levels: full, plain and shell".into());
    }
    let hall: Hall = serde_json::from_slice(&fs::read(&cli.survey).map_err(|e| format!("{}: {e}", cli.survey.display()))?)
        .map_err(|e| format!("{}: {e}", cli.survey.display()))?;
    let part = hall.parts.first().ok_or("the hall survey has no part")?;
    let ends = part.ends.map(DVec2::from_array);
    let fascia = cli.fascia_share;
    let mut section = Section {
        clear: [cli.clear[0], cli.clear[1]],
        recess: [0.25, 0.2],
        shell: [0.35, 0.2],
        fascia: 0.0,
        rib: [cli.rib_pitch, 0.6],
        bay: [cli.bays[0], cli.bays[1], cli.bays[2]],
        bay_depth: cli.bays[3],
        slab: 0.5,
    };
    section.fascia = fascia * section.top();
    let plan = hall.plan;
    let ground = Ground::new(&landmark_ground::blocks(&cli.terrain), 13)?;
    let axis = (ends[1] - ends[0]).normalize();
    let across = DVec2::new(axis.y, -axis.x);
    let outer = section.outer_half();
    let ground_max = |s0: f64, s1: f64| {
        let mut high = f64::NEG_INFINITY;
        let (n, m) = (((s1 - s0) / SAMPLE).ceil() as usize, (2.0 * outer / SAMPLE).ceil() as usize);
        for i in 0..=n {
            for j in 0..=m {
                let s = s0 + (s1 - s0) * i as f64 / n.max(1) as f64;
                let x = -outer + 2.0 * outer * j as f64 / m as f64;
                let at = ends[0] + axis * s + across * x;
                let g = geodesy::from_ecef(plan.position(at.extend(0.0)));
                if let Some(h) = ground.height(g.lat.to_degrees(), g.lon.to_degrees()) {
                    let point = geodesy::to_ecef(geodesy::Geodetic { height: h, ..g });
                    high = high.max(plan.of(point).z);
                }
            }
        }
        high
    };
    let (floor, lifted) = tunnel::floor_profile(&part.stations, ends, cli.eastward_grade, CLEARING, ground_max);
    eprintln!("floor raised by up to {lifted:.2} m above the hall's graded base");
    let gaps = gaps(&cli.bridges, &cli.bridge_summaries, &plan, ends, outer)?;
    for g in &gaps {
        eprintln!("open under a bridge from {:.1} m to {:.1} m", g[0], g[1]);
    }
    let line = Line { plan, ends, floor, gaps };
    laps::lap("measure the ground under the tunnel");

    let details = [Detail::Full, Detail::Plain, Detail::Shell];
    let results = laps::parallel::map(&cli.tolerances, |i, &tolerance| -> Result<_, String> {
        let model = landmark_format::occlusion::bake(&tunnel::model(&line, &section, tolerance, details[i]));
        let bytes = model.encode();
        fs::write(&cli.out[i], &bytes).map_err(|e| e.to_string())?;
        let mesh = model.mesh();
        let level = Level {
            tolerance,
            path: cli.path[i].clone(),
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
    laps::lap("model and bake the tunnel");

    let (mut low, mut high) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    for (_, mesh) in &results {
        for v in &mesh.vertices {
            let p = plan.of(mesh.origin + v.position.as_dvec3());
            low = low.min(p);
            high = high.max(p);
        }
    }
    let centre = plan.position((low + high) / 2.0);
    let extent = (high - low) / 2.0;
    let radius = extent.length();
    let tile = index::owner(centre, radius);
    let entry = Entry {
        name: cli.name.clone(),
        attribution: vec![hall.attribution, hall.map_credit],
        centre: centre.to_array(),
        half: [plan.east() * extent.x, plan.north() * extent.y, plan.up() * extent.z].map(|v| v.to_array()),
        radius,
        thickness: high.z - low.z,
        tile: [tile.level as u32, tile.x, tile.y],
        levels: results.into_iter().map(|(level, _)| level).collect(),
        lights: None,
        copies: None,
    };
    let mut json = serde_json::to_string_pretty(&entry).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(&cli.entry, json).map_err(|e| format!("{}: {e}", cli.entry.display()))?;
    let mut course = serde_json::to_string_pretty(&tunnel::course(&line, &section)).map_err(|e| e.to_string())?;
    course.push('\n');
    fs::write(&cli.course, course).map_err(|e| format!("{}: {e}", cli.course.display()))
}
