//! Writes the indexed mesh levels of a campus of high-rise buildings.
use clap::Parser;
use landmark_levels::{Args, load, with};

fn main() -> Result<(), String> {
    let args = Args::parse();
    let array: Tower = load(&args.survey)?;
    let written = args.outputs.bake(&array.plan, |tolerance| {
        Ok(match &array.shape {
            Shape::District { towers } => highrise::district::model(array.plan, towers, tolerance)?,
            Shape::Rectangular { solids } => {
                highrise::rectangular::model(array.plan, solids, tolerance)?
            }
            Shape::Radial {
                sections,
                crown_base,
                storey,
                bays,
            } => highrise::loft(array.plan, sections, *crown_base, *storey, *bays, tolerance),
        })
    })?;
    let coarsest = written.levels.len() - 1;
    let attribution = vec![array.attribution, array.map_credit];
    let entry = written.entry(array.name, attribution, &array.plan);
    if matches!(array.shape, Shape::District { .. }) {
        // Shadows need the mass of the shafts, without window bays and braces.
        args.outputs
            .finish(&with(&entry, "shadow_level", coarsest)?)
    } else {
        args.outputs.finish(&entry)
    }
}

#[derive(serde::Deserialize)]
struct Tower {
    name: String,
    plan: landmark_format::plan::Plan,
    attribution: String,
    map_credit: String,
    #[serde(flatten)]
    shape: Shape,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Shape {
    District {
        towers: Vec<highrise::district::Tower>,
    },
    Rectangular {
        solids: Vec<highrise::rectangular::Rectangular>,
    },
    Radial {
        crown_base: f64,
        storey: f64,
        bays: usize,
        sections: Vec<(f64, Vec<f64>)>,
    },
}
