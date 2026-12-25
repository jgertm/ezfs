//! Bake the indexed levels of a surveyed seating bowl or covered arena.
use clap::Parser;
use landmark_levels::{Args, load};
use stadium::Survey;

fn main() -> Result<(), String> {
    let args = Args::parse();
    let s: Survey = load(&args.survey)?;
    let written = args
        .outputs
        .bake(&s.plan, |tolerance| stadium::model(&s, tolerance))?;
    args.outputs
        .finish(&written.entry(s.name, s.attribution, &s.plan))
}
