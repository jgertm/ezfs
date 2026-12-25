//! Writes the indexed mesh levels of a campus of barrel-vaulted halls.
use clap::Parser;
use landmark_levels::{Args, load};

fn main() -> Result<(), String> {
    let args = Args::parse();
    let array: Hall = load(&args.survey)?;
    if array.parts.is_empty() {
        return Err("hall survey contains no measured sections".into());
    }
    let written = args.outputs.bake(&array.plan, |tolerance| {
        let mut shell = landmark_format::mesh::Model {
            origin: array.plan.origin(),
            tolerance: tolerance as f32,
            lines: vec![],
            templates: vec![],
            sweeps: vec![],
        };
        for part in &array.parts {
            let roof: Vec<_> = part
                .section
                .iter()
                .copied()
                .map(glam::DVec2::from_array)
                .collect();
            if roof.len() < 2
                || !roof.windows(2).all(|w| w[0].x < w[1].x)
                || roof.iter().any(|p| p.y <= 0.)
                || part.ends[0] == part.ends[1]
            {
                return Err("invalid measured hall section or endpoints".into());
            }
            let first_sweep = shell.sweeps.len();
            hall::vault(
                &mut shell,
                array.plan,
                part.ends.map(glam::DVec2::from_array),
                part.base,
                &roof,
                part.roof_surface.material(),
            );
            if !part.stations.is_empty() {
                hall::loft(&mut shell, first_sweep, array.plan, &part.stations);
            }
        }
        #[cfg(port_terminal)]
        for crane in &array.cranes {
            gantry::build(&mut shell, array.plan, crane);
        }
        Ok(shell)
    })?;
    let attribution = vec![array.attribution, array.map_credit];
    args.outputs
        .finish(&written.entry(array.name, attribution, &array.plan))
}

#[derive(serde::Deserialize)]
struct Hall {
    name: String,
    plan: landmark_format::plan::Plan,
    attribution: String,
    map_credit: String,
    parts: Vec<Vault>,
    #[cfg(port_terminal)]
    cranes: Vec<gantry::Gantry>,
}

#[derive(serde::Deserialize)]
struct Vault {
    #[serde(default)]
    stations: Vec<[f64; 5]>,
    roof_surface: RoofSurface,
    ends: [[f64; 2]; 2],
    base: f64,
    section: Vec<[f64; 2]>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum RoofSurface {
    PaintedMetal,
    Roofing,
}

impl RoofSurface {
    fn material(&self) -> u8 {
        use landmark_format::mesh::material;
        match self {
            Self::PaintedMetal => material::ARENA_CLADDING,
            Self::Roofing => hall::DARK_MEMBRANE,
        }
    }
}
