//! Makes landmarks' shapes from their descriptions. See
//! `landmark/defs.bzl` for the rules that run it, and `landmark::girder`,
//! `landmark::mesh` and `landmark::index` for what it writes.

use std::fs;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use landmark::airport::Airport;
use landmark::bridge::Bridge;
use landmark::index::{Entry, Index, Level, Paint};
use landmark::{aerodrome, girder, index};
use serde::Serialize;

#[derive(Parser)]
#[command(about = "Makes landmarks' shapes from their descriptions")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// A girder bridge: its plan, its shape at each tolerance, and its
    /// entry for the list of landmarks.
    GirderBridge {
        /// The bridge as measured, from `surveyor bridge`.
        #[arg(long)]
        bridge: PathBuf,
        /// Where to write the plan: the description with what it leaves
        /// open filled by rules.
        #[arg(long)]
        plan: PathBuf,
        /// Where to write the entry.
        #[arg(long)]
        entry: PathBuf,
        /// How far each level may be from the finest, m, finest first.
        #[arg(long, value_delimiter = ',', required = true)]
        tolerances: Vec<f64>,
        /// Where to write each level's mesh, in the tolerances' order.
        #[arg(long, value_delimiter = ',', required = true)]
        out: Vec<PathBuf>,
        /// Where each mesh will be served, from the site's root.
        #[arg(long, value_delimiter = ',', required = true)]
        path: Vec<String>,
    },
    /// An airport: its plan, its sheet of pavement and paint, the shape
    /// of what stands on it at each tolerance, where flights start,
    /// and its entry for the list of landmarks.
    Airport {
        /// The airport as measured, from `surveyor airport`.
        #[arg(long)]
        airport: PathBuf,
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        entry: PathBuf,
        /// Where to write the sheet, and where it will be served.
        #[arg(long)]
        sheet: PathBuf,
        #[arg(long)]
        sheet_path: String,
        /// Where to write the runways flights start from.
        #[arg(long)]
        runways: PathBuf,
        #[arg(long, value_delimiter = ',', required = true)]
        tolerances: Vec<f64>,
        #[arg(long, value_delimiter = ',', required = true)]
        out: Vec<PathBuf>,
        #[arg(long, value_delimiter = ',', required = true)]
        path: Vec<String>,
    },
    /// The list of landmarks, from their entries.
    Index {
        #[arg(long)]
        out: PathBuf,
        #[arg(required = true)]
        entries: Vec<PathBuf>,
    },
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let mut json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(path, json).map_err(|e| format!("{}: {e}", path.display()))
}

fn run(command: Command) -> Result<(), String> {
    match command {
        Command::GirderBridge { bridge, plan, entry, tolerances, out, path } => {
            if tolerances.len() != out.len() || out.len() != path.len() {
                return Err("as many --out and --path as --tolerances".into());
            }
            if tolerances.windows(2).any(|w| w[0] >= w[1]) || tolerances[0] <= 0.0 {
                return Err("tolerances grow from the finest, and are more than nothing".into());
            }
            let bridge = Bridge::from_json(&read(&bridge)?)?;
            let made = girder::plan(&bridge)?;
            write(&plan, &made)?;
            let mut levels = Vec::new();
            let mut finest = None;
            for ((&tolerance, out), path) in tolerances.iter().zip(&out).zip(path) {
                let model = landmark::occlusion::bake(&girder::model(&bridge, &made, tolerance));
                let bytes = model.encode();
                fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
                let mesh = model.mesh();
                levels.push(Level {
                    tolerance,
                    path,
                    bytes: bytes.len() as u64,
                    inflated: model.inflated_size() as u64,
                    digest: index::digest(&bytes),
                    triangles: mesh.indices.len() as u64 / 3,
                });
                finest.get_or_insert(mesh);
            }
            let (centre, half) = girder::bounds(&bridge, &finest.expect("a level"));
            let thickness = bridge.deck().filter_map(|s| s.width()).fold(0.0, f64::max);
            write(
                &entry,
                &Entry {
                    name: bridge.name.clone(),
                    attribution: bridge.attribution.clone(),
                    centre: centre.to_array(),
                    half: half.map(|axis| axis.to_array()),
                    radius: half.iter().map(|axis| axis.length_squared()).sum::<f64>().sqrt(),
                    thickness,
                    tile: {
                        let radius = half.iter().map(|axis| axis.length_squared()).sum::<f64>().sqrt();
                        let id = index::owner(centre, radius);
                        [id.level as u32, id.x, id.y]
                    },
                    levels,
                    paint: None,
                },
            )
        }
        Command::Airport { airport, plan, entry, sheet, sheet_path, runways, tolerances, out, path } => {
            if tolerances.len() != out.len() || out.len() != path.len() {
                return Err("as many --out and --path as --tolerances".into());
            }
            if tolerances.windows(2).any(|w| w[0] >= w[1]) || tolerances[0] <= 0.0 {
                return Err("tolerances grow from the finest, and are more than nothing".into());
            }
            let airport = Airport::from_json(&read(&airport)?)?;
            let made = aerodrome::plan(&airport)?;
            write(&plan, &made)?;
            let painted = aerodrome::sheet(&airport, &made)?;
            let sheet_bytes = painted.encode();
            fs::write(&sheet, &sheet_bytes).map_err(|e| format!("{}: {e}", sheet.display()))?;
            // Where flights start: the record's runways, in WGS 84.
            let end = |end: &landmark::airport::RunwayEnd| {
                let at = geodesy::from_ecef(glam::DVec3::from_array(end.position));
                session::airport::End { id: end.id.clone(), lat: at.lat.to_degrees(), lon: at.lon.to_degrees(), displaced: end.displaced }
            };
            write(
                &runways,
                &session::airport::Airport {
                    name: airport.name.clone(),
                    ident: airport.ident.clone(),
                    runways: airport.runways.iter().map(|r| session::airport::Runway { width: r.width, ends: [end(&r.ends[0]), end(&r.ends[1])] }).collect(),
                },
            )?;
            let mut levels = Vec::new();
            let mut finest = None;
            for ((&tolerance, out), path) in tolerances.iter().zip(&out).zip(path) {
                let model = landmark::occlusion::bake(&aerodrome::model(&airport, &made, tolerance)?);
                let bytes = model.encode();
                fs::write(out, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
                let mesh = model.mesh();
                levels.push(Level {
                    tolerance,
                    path,
                    bytes: bytes.len() as u64,
                    inflated: model.inflated_size() as u64,
                    digest: index::digest(&bytes),
                    triangles: mesh.indices.len() as u64 / 3,
                });
                finest.get_or_insert(mesh);
            }
            let (centre, half) = aerodrome::bounds(&airport, &painted, &finest.expect("a level"));
            let radius = half.iter().map(|axis| axis.length_squared()).sum::<f64>().sqrt();
            let id = index::owner(centre, radius);
            write(
                &entry,
                &Entry {
                    name: format!("{} airport", airport.name),
                    attribution: airport.attribution.clone(),
                    centre: centre.to_array(),
                    half: half.map(|axis| axis.to_array()),
                    radius,
                    // Its widest runway: when that is a sixteenth of a
                    // pixel there is nothing left to see of an airport.
                    thickness: airport.runways.iter().map(|r| r.width).fold(1.0, f64::max),
                    tile: [id.level as u32, id.x, id.y],
                    levels,
                    paint: Some(Paint { path: sheet_path, bytes: sheet_bytes.len() as u64, digest: index::digest(&sheet_bytes), shapes: painted.shapes.len() as u64 }),
                },
            )
        }
        Command::Index { out, entries } => {
            let landmarks = entries
                .iter()
                .map(|path| serde_json::from_str::<Entry>(&read(path)?).map_err(|e| format!("{}: {e}", path.display())))
                .collect::<Result<Vec<_>, String>>()?;
            write(&out, &Index { format: index::FORMAT, landmarks })
        }
    }
}

fn main() {
    if let Err(message) = run(Cli::parse().command) {
        eprintln!("modeller: {message}");
        std::process::exit(1);
    }
}
