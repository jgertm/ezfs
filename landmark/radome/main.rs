//! Bake the indexed levels of a radome described by its exterior dimensions.
use clap::Parser;
use glam::DVec3;
use landmark_format::plan::Plan;
use landmark_levels::{Args, entry, load};
use radome::Dimensions;
use serde::Deserialize;

#[derive(Deserialize)]
struct Survey {
    name: String,
    attribution: Vec<String>,
    plan: Plan,
    ground: DVec3,
    dimensions: Dimensions,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let s: Survey = load(&args.survey)?;
    let written = args.outputs.bake(&s.plan, |tolerance| {
        radome::model(s.plan, s.ground, s.dimensions, tolerance)
    })?;
    let h = (s.dimensions.pedestal_height + s.dimensions.shell_height) * 0.5;
    let r = s.dimensions.diameter * 0.5;
    args.outputs.finish(&entry(
        s.name,
        s.attribution,
        &s.plan,
        s.ground + DVec3::Z * h,
        DVec3::new(r, r, h),
        written.levels,
    ))
}
