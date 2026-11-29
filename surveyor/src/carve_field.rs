//! A stadium's field as a carve of the terrain (`terrain::Carve`): the
//! survey's field outline, level at the turf's surveyed height (`floor`,
//! the median of the playing surface's returns), so that the terrain
//! under the field is the field. The survey's `field_plane` is not
//! that: it is the floor raised to clear the uncarved terrain
//! (surveyor/src/field_grade.rs), which the carve makes needless.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use glam::{DVec2, DVec3};
use landmark::plan::Plan;
use serde::Deserialize;

/// The parts of a stadium's survey (`landmark/stadium`) a carve needs.
#[derive(Deserialize)]
struct Survey {
    name: String,
    attribution: Vec<String>,
    plan: Plan,
    /// The field's outline, plan coordinates, m.
    field: Vec<[f64; 2]>,
    /// The turf's height, plan z, m: the median of its returns.
    floor: f64,
}

#[derive(Parser)]
#[command(about = "Writes a stadium's field as a carve of the terrain")]
struct Cli {
    /// The stadium's survey, `<name>.survey.json`.
    #[arg(long)]
    survey: PathBuf,
    /// How far outside the field the carve is blended into the terrain, m.
    #[arg(long)]
    shoulder: f64,
    /// `<name>.carve.json` to write.
    #[arg(long)]
    out: PathBuf,
}

fn run(cli: Cli) -> Result<(), String> {
    let text = fs::read_to_string(&cli.survey).map_err(|e| format!("{}: {e}", cli.survey.display()))?;
    let survey: Survey = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", cli.survey.display()))?;
    if survey.field.len() < 3 {
        return Err(format!("{}: no field outline", survey.name));
    }
    let degrees = |p: DVec3| {
        let g = geodesy::from_ecef(survey.plan.position(p));
        (g.lat.to_degrees(), g.lon.to_degrees(), g.height)
    };
    let outline: Vec<[f64; 2]> = survey.field.iter().map(|p| {
        let (lat, lon, _) = degrees(DVec2::from_array(*p).extend(survey.floor));
        [lat, lon]
    }).collect();
    // Level in the plan: over a field a hundred metres across, the
    // ellipsoid falls from the plan's tangent plane by under a
    // millimetre, so the plane is level at the centre's height.
    let centre = survey.field.iter().fold(DVec2::ZERO, |s, p| s + DVec2::from_array(*p)) / survey.field.len() as f64;
    let (lat, lon, height) = degrees(centre.extend(survey.floor));
    let carve = terrain::Carve {
        format: terrain::CARVE_FORMAT,
        name: survey.name,
        source: survey.attribution.join("; "),
        // A plane is the same at every level: it needs no finer ground.
        level: 0,
        areas: vec![terrain::CarveArea {
            outlines: vec![outline],
            shoulder: cli.shoulder,
            surface: terrain::CarveSurface::Plane { lat, lon, height, east: 0.0, north: 0.0 },
        }],
    };
    fs::write(&cli.out, carve.to_json()).map_err(|e| format!("{}: {e}", cli.out.display()))
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("surveyor_carve: {message}");
            ExitCode::FAILURE
        }
    }
}
