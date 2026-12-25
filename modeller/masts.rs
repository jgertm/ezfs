//! Writes the indexed mesh levels of a self-supporting lattice mast array.
use clap::Parser;
use landmark_format::index::Entry;
use landmark_levels::{Args, load};

#[derive(serde::Deserialize)]
struct Survey {
    #[serde(flatten)]
    array: mast_description::Array,
    tripod: Option<mast_model::Tripod>,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let Survey { array, tripod } = load(&args.survey)?;
    let written = args.outputs.bake(&array.plan, |tolerance| {
        let mut model = mast_model::model(&array, tolerance);
        if let Some(tower) = &tripod {
            tower.add(&mut model, array.plan);
        }
        Ok(model)
    })?;
    let tripod_width = tripod.as_ref().map_or(0.0, mast_model::Tripod::thickness);
    let widths = array.masts.iter().map(|m| m.foot - m.ground);
    args.outputs.finish(&Entry {
        thickness: widths.fold(tripod_width, f64::max),
        ..written.entry(array.name, vec![array.attribution], &array.plan)
    })
}
