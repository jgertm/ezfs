//! A small instanced prototype per habitat in each streaming cell.
use clap::Parser;
use geodesy::{Geodetic, to_ecef};
use glam::{DVec3, Mat3, Quat, Vec3};
use habitat::*;
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{Model, PlacedLevel, Placement, Ring, Sweep, Template, TemplateVertex, material},
    plan::Plan,
};
use landmark_ground::Ground;
use std::{collections::BTreeMap, fs, path::PathBuf};
use terrain::Surface;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    roots: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    path: String,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long)]
    report: PathBuf,
    #[arg(long, value_delimiter = ',')]
    terrain: Vec<PathBuf>,
}

const CELLS_PER_DEGREE: f64 = 128.;
const BATCH_LIMIT: usize = 1024;

fn form(class: u8) -> (f32, f32, f32, u8) {
    // Height, east and north radii before yaw, and diffuse finish.
    match class {
        SCRUB => (1.25, 1.45, 1.20, 92),
        GRASS => (0.52, 0.66, 0.62, 93),
        SALT_MARSH => (0.46, 1.12, 0.88, 94),
        FRESH_MARSH => (1.35, 0.70, 0.64, 95),
        RIPARIAN => (1.60, 1.35, 1.20, 92),
        MANAGED => (0.24, 0.37, 0.37, material::FOLIAGE),
        HEDGE => (1.05, 0.83, 0.49, material::FOLIAGE),
        _ => unreachable!("invalid habitat class"),
    }
}

fn ring(anchor: Vec3, radius: f32, light: f32) -> Ring {
    Ring {
        anchor,
        right: Vec3::X,
        up: Vec3::Y,
        half: [radius; 2],
        along: 0.,
        light,
        shape: vec![],
        sky: vec![],
    }
}

fn template(sides: u16, finish: u8) -> Template {
    let vertices = (0..sides)
        .map(|k| {
            let (v, u) = (std::f32::consts::TAU * f32::from(k) / f32::from(sides)).sin_cos();
            TemplateVertex {
                u,
                v,
                normal: [u, v, -0.55],
                material: finish,
                light: 1.,
                across: 0.,
            }
        })
        .collect();
    let edges = (0..sides).map(|k| [k, (k + 1) % sides]).collect();
    Template { vertices, edges }
}

fn prototype(class: u8, origin: DVec3) -> Model {
    let (_, _, _, finish) = form(class);
    let (sides, sweeps) = match class {
        GRASS | FRESH_MARSH | MANAGED => {
            // Small fans of tapered, leaning blades. The fans break up the
            // silhouette from above as well as from a low pass.
            let sweeps = (0..6)
                .map(|i| {
                    let angle = i as f32 * 2.39996;
                    let (y, x) = angle.sin_cos();
                    let dir = Vec3::new(x, y, 0.);
                    Sweep {
                        template: 0,
                        reach: 0.5,
                        rings: vec![
                            ring(dir * 0.16 - Vec3::Z * 0.12, 0.095, 0.62),
                            ring(
                                dir * (0.5 + 0.07 * i as f32) + Vec3::Z * (0.68 + 0.064 * i as f32),
                                0.,
                                1.,
                            ),
                        ],
                    }
                })
                .collect();
            (3, sweeps)
        }
        HEDGE => {
            // A beveled top and almost vertical sides join adjacent
            // instances along the measured hedge line.
            let mut rings = vec![
                ring(-Vec3::Z * 0.2, 0.82, 0.61),
                ring(Vec3::Z * 0.77, 1., 0.84),
                ring(Vec3::Z, 0.76, 1.),
                ring(Vec3::Z, 0., 1.),
            ];
            let bevel = Quat::from_rotation_z(std::f32::consts::FRAC_PI_4);
            for r in &mut rings {
                r.right = bevel * Vec3::X;
                r.up = bevel * Vec3::Y;
                r.half = r.half.map(|h| h * std::f32::consts::SQRT_2);
            }
            (
                4,
                vec![Sweep {
                    template: 0,
                    reach: 0.5,
                    rings,
                }],
            )
        }
        _ => {
            // Two overlapping domes, with a broad, shaded lower skirt
            // and unequal summits. Salt marsh uses the same low relief
            // at smaller scale, with a distinct pickleweed-like finish.
            let sweeps = [(-0.27, 0.76, 1.0), (0.45, 0.55, 0.67)]
                .into_iter()
                .map(|(x, r, h)| Sweep {
                    template: 0,
                    reach: 0.5,
                    rings: vec![
                        ring(Vec3::new(x, 0., -0.23), r * 0.73, 0.6),
                        ring(Vec3::new(x, 0., h * 0.38), r, 0.83),
                        ring(Vec3::new(x - 0.19, 0.15, h), 0., 1.),
                    ],
                })
                .collect();
            (5, sweeps)
        }
    };
    Model {
        origin,
        tolerance: 0.35,
        lines: vec![],
        templates: vec![template(sides, finish)],
        sweeps,
    }
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    type Root = (u8, f64, f64, f32);
    let roots: Vec<Root> =
        serde_json::from_slice(&fs::read(&args.roots).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    fs::create_dir_all(&args.out).map_err(|e| e.to_string())?;
    let mut ground = Ground::new(&args.terrain, 13)?;
    let mut cells = BTreeMap::new();
    let mut counts = BTreeMap::<u8, usize>::new();
    let mut ground_row = None;
    for (class, lat, lon, heading) in roots {
        let y = (lat * CELLS_PER_DEGREE).floor() as i32;
        let x = (lon * CELLS_PER_DEGREE).floor() as i32;
        if ground_row != Some(y) {
            ground = Ground::new(&args.terrain, 13)?;
            ground_row = Some(y);
        }
        let Some(tile) = ground.finest(lat, lon) else {
            continue;
        };
        if tile.water(lat, lon) > 0.25 {
            continue;
        }
        let z = tile.height(lat, lon);
        let (_, origin, basis, placements) = cells.entry((y, x, class)).or_insert_with(|| {
            let plan = Plan::at(Geodetic::from_degrees(
                (f64::from(y) + 0.5) / CELLS_PER_DEGREE,
                (f64::from(x) + 0.5) / CELLS_PER_DEGREE,
                0.,
            ));
            let origin = plan.position(DVec3::ZERO);
            let basis = Quat::from_mat3(&Mat3::from_cols(
                plan.east().as_vec3(),
                plan.north().as_vec3(),
                plan.up().as_vec3(),
            ));
            (plan, origin, basis, Vec::new())
        });
        let (height, width, depth, _) = form(class);
        let seed = noise::xxh32(
            0x3cc40a12,
            &[
                (lat * 1e7).round() as i32 as u32,
                (lon * 1e7).round() as i32 as u32,
            ],
        );
        let unit = |shift| ((seed >> shift) & 255u32) as f32 / 255.;
        let (yaw, width_scale) = if class == HEDGE {
            (heading, 1.)
        } else {
            (unit(0) * std::f32::consts::TAU, 0.65 + 0.65 * unit(8))
        };
        let root = to_ecef(Geodetic::from_degrees(lat, lon, z - 0.05));
        placements.push(Placement {
            translation: (root - *origin).as_vec3(),
            rotation: *basis * Quat::from_rotation_z(yaw),
            scale: Vec3::new(
                width * width_scale,
                depth * width_scale,
                height * (0.76 + 0.42 * unit(16)),
            ),
        });
        *counts.entry(class).or_default() += 1;
    }
    let mut entries = Vec::new();
    let mut packed_bytes = 0;
    let mut triangles = 0;
    for ((y, x, class), (plan, origin, _, placements)) in cells {
        for (part, placements) in placements.chunks(BATCH_LIMIT).enumerate() {
            let name = format!("{y}_{x}_{class}_{part}");
            let file = format!("{name}.lmk");
            let model = prototype(class, origin);
            let mesh = model.mesh();
            let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
            for placement in placements {
                for vertex in &mesh.vertices {
                    let p = plan.of(origin + placement.point(vertex.position).as_dvec3());
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
            }
            let placed = PlacedLevel {
                model,
                faces: Default::default(),
                placements: placements.to_vec(),
            };
            let bytes = placed.encode()?;
            fs::write(args.out.join(&file), &bytes).map_err(|e| e.to_string())?;
            let half = (hi - lo) * 0.5;
            let centre = plan.position((lo + hi) * 0.5);
            let owner = index::owner(centre, half.length());
            let count = (mesh.indices.len() / 3 * placements.len()) as u64;
            packed_bytes += bytes.len();
            triangles += count;
            let level = Level {
                tolerance: placed.model.tolerance as f64,
                path: format!("{}/{file}", args.path),
                bytes: bytes.len() as u64,
                inflated: (placed.model.inflated_size() + 4 + 40 * placements.len()) as u64,
                digest: index::digest(&bytes),
                triangles: count,
                pavement: None,
            };
            let (h, w, d, _) = form(class);
            let entry = Entry {
                name: format!("Ground vegetation {name}"),
                attribution: vec![
                    "San Mateo County Fine Scale Vegetation (2018), Golden Gate National Parks Conservancy and partners".into(),
                    "© OpenStreetMap contributors (ODbL)".into(),
                ],
                centre: centre.to_array(),
                half: [plan.east() * half.x, plan.north() * half.y, plan.up() * half.z].map(|v| v.to_array()),
                radius: half.length(),
                // Transfer to baked land color once a typical clump is
                // narrower than about two pixels.
                thickness: f64::from(h.max(w.max(d) * 2.)) / 32.,
                tile: [owner.level.into(), owner.x, owner.y],
                levels: vec![level],
                lights: None,
                copies: None,
            };
            entries.push(entry);
        }
    }
    let report = serde_json::json!({
        "clumps": counts, "batches": entries.len(), "packed_bytes": packed_bytes, "triangles": triangles,
    });
    fs::write(args.entry, serde_json::to_vec(&entries).unwrap()).map_err(|e| e.to_string())?;
    fs::write(args.report, format!("{report:#}\n")).map_err(|e| e.to_string())
}
