//! Writes a playable aircraft's parked shape: README.md.

use std::{error::Error, fs, path::PathBuf};

use clap::Parser;
use glam::{Quat, Vec3};
use landmark_format::mesh::{Model, PlacedLevel, Placement};

/// Shapes a playable aircraft for a stand.
#[derive(Parser)]
struct Args {
    /// The playable model.
    #[arg(long)]
    model: PathBuf,
    /// Where the meshes go, one for each level; `<out>.size.json` is beside.
    #[arg(long)]
    out: PathBuf,
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    let shape = parked::shape(&fs::read(&args.model)?)?;
    fs::create_dir_all(&args.out)?;
    fs::write(args.out.with_extension("size.json"), serde_json::to_vec_pretty(&shape.size)?)?;
    let counts: Vec<usize> = shape.levels.iter().map(|(_, faces)| faces.indices.len() / 3).collect();
    for (n, (tolerance, faces)) in shape.levels.into_iter().enumerate() {
        let model = Model { origin: glam::DVec3::ZERO, tolerance: tolerance as f32, lines: vec![], templates: vec![], sweeps: vec![] };
        let itself = Placement { translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE };
        fs::write(args.out.join(format!("{n}.lmk")), PlacedLevel { model, faces, placements: vec![itself] }.encode()?)?;
    }
    eprintln!("{}: {counts:?} triangles", args.model.display());
    Ok(())
}
