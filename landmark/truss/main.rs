//! Writes the indexed mesh levels of a bridge of through trusses.
use clap::Parser;
use landmark_levels::{Args, load};

#[derive(serde::Deserialize)]
struct Survey {
    name: String,
    plan: landmark_format::plan::Plan,
    attribution: Vec<String>,
    bays: Vec<truss::Bay>,
    member_width: f64,
    material: Option<u8>,
    #[serde(default)]
    pieces: Vec<truss::Piece>,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let s: Survey = load(&args.survey)?;
    let written = args.outputs.bake(&s.plan, |tolerance| {
        let mut model = truss::model(s.plan, &s.bays, s.member_width, tolerance, s.material);
        truss::substructure(&mut model, s.plan, &s.pieces, tolerance);
        Ok(model)
    })?;
    args.outputs
        .finish(&written.entry(s.name, s.attribution, &s.plan))
}
