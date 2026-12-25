//! Bake the indexed levels of a surveyed roof surface.
use clap::Parser;
use landmark_format::index::{Entry, Lights};
use landmark_levels::{Outputs, load, with};
use roofs::Survey;
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Bake the exterior levels of surveyed roofs")]
struct Args {
    #[arg(long)]
    survey: PathBuf,
    #[arg(long, requires = "lights_path")]
    lights: Option<PathBuf>,
    #[arg(long, requires = "lights")]
    lights_path: Option<String>,
    #[command(flatten)]
    outputs: Outputs,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let s: Survey = load(&args.survey)?;
    let written = args
        .outputs
        .bake(&s.plan, |tolerance| roofs::model(&s, tolerance))?;
    let lights = match args.lights.zip(args.lights_path) {
        Some((file, path)) => {
            let data = fs::read_to_string(file).map_err(|e| e.to_string())?;
            let set = serde_json::from_str(&data).map_err(|e| format!("invalid lights: {e}"))?;
            Some(Lights::of(&set, &data, path))
        }
        None => None,
    };
    let entry = Entry {
        lights,
        ..written.entry(s.name, s.attribution, &s.plan)
    };
    // A campus spans several cascades. Keep roof shapes, columns and
    // crowns in the caster, but omit stall paint and small steel members.
    match s.shadow_level {
        Some(level) => args.outputs.finish(&with(&entry, "shadow_level", level)?),
        None => args.outputs.finish(&entry),
    }
}
