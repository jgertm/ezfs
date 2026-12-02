//! Bake the Oakland Temple exterior from referenced architectural proportions.
use clap::Parser;
use glam::DVec3;
use landmark_format::mesh::{Model, Ring, Sweep, Template, TemplateVertex};
use landmark_format::{
    index::{self, Entry, Level},
    occlusion,
    plan::Plan,
};
use serde::Deserialize;
use std::{fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Bake the Oakland California Temple")]
struct Args {
    #[arg(long)]
    survey: PathBuf,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long, value_delimiter = ',', required = true)]
    tolerances: Vec<f64>,
    #[arg(long, value_delimiter = ',', required = true)]
    out: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',', required = true)]
    path: Vec<String>,
}

#[derive(Deserialize)]
struct Survey {
    name: String,
    attribution: Vec<String>,
    plan: Plan,
    ground: DVec3,
    rotation_degrees: f64,
    base_outline: Vec<[f64; 2]>,
    upper_outline: Vec<[f64; 2]>,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let s: Survey = serde_json::from_slice(&fs::read(&args.survey).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if args.out.len() != args.tolerances.len()
        || args.path.len() != args.out.len()
        || !args.tolerances.windows(2).all(|w| w[0] < w[1])
    {
        return Err("temple levels need matching paths and increasing tolerances".into());
    }
    let levels = laps::parallel::map(&args.tolerances, |i, &tolerance| -> Result<_, String> {
        let model = occlusion::bake(&model(&s, tolerance));
        let bytes = model.encode();
        fs::write(&args.out[i], &bytes).map_err(|e| e.to_string())?;
        Ok(Level {
            tolerance,
            path: args.path[i].clone(),
            bytes: bytes.len() as u64,
            inflated: model.inflated_size() as u64,
            digest: index::digest(&bytes),
            triangles: model.mesh().indices.len() as u64 / 3,
            pavement: None,
        })
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    laps::lap("tessellate and bake temple levels");
    // Includes north forecourt wings and embedded terrain skirt.
    let h = 31.;
    let r = 82.;
    let centre = s.plan.position(s.ground + DVec3::Z * 21.5);
    let radius = DVec3::new(r, r, h).length();
    let tile = index::owner(centre, radius);
    let entry = Entry {
        name: s.name,
        attribution: s.attribution,
        centre: centre.to_array(),
        half: [s.plan.east() * r, s.plan.north() * r, s.plan.up() * h].map(|v| v.to_array()),
        radius,
        thickness: h * 2.,
        tile: [tile.level as u32, tile.x, tile.y],
        levels,
        lights: None,
    };
    fs::write(
        &args.entry,
        serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

// Local x points east, y north, rotated to the mapped N5W axis.
// Principal dimensions are published; small details are scenic estimates.
fn model(s: &Survey, tolerance: f64) -> Model {
    let mut m = Model {
        origin: s.plan.position(s.ground),
        tolerance: tolerance as f32,
        lines: vec![],
        templates: vec![],
        sweeps: vec![],
    };
    let angle = s.rotation_degrees.to_radians();
    let point = |p: [f64; 3]| {
        let (sn, cs) = angle.sin_cos();
        s.plan.east() * (p[0] * cs - p[1] * sn)
            + s.plan.north() * (p[0] * sn + p[1] * cs)
            + s.plan.up() * p[2]
    };
    let mut face = |corners: [[f64; 3]; 4], mat: u8| {
        let [a, b, c, d] = corners.map(point);
        let right = (b - a).normalize();
        let normal = (b - a).cross(c - a).normalize();
        let template = m.templates.len() as u16;
        m.templates.push(Template {
            vertices: [-1., 1.]
                .map(|u| TemplateVertex {
                    u,
                    v: 0.,
                    normal: [0., 1., 0.],
                    material: mat,
                    light: 1.,
                    across: 0.,
                })
                .to_vec(),
            edges: vec![[0, 1]],
        });
        let ring = |p: DVec3, q: DVec3| Ring {
            anchor: ((p + q) * 0.5).as_vec3(),
            right: right.as_vec3(),
            up: normal.as_vec3(),
            half: [64.; 2],
            along: 0.,
            light: 1.,
            shape: vec![
                [(-p.distance(q) / 128.) as f32, 0.],
                [(p.distance(q) / 128.) as f32, 0.],
            ],
            sky: vec![],
        };
        m.sweeps.push(Sweep {
            template,
            reach: 0.,
            rings: vec![ring(a, b), ring(d, c)],
        });
    };
    use landmark_format::mesh::material as mat;
    // Published 210 ft E-W by 190 ft N-S stylobate, 21 ft to coping.
    // Embedded skirt reaches the sampled hillside without levelling the site.
    for (outline, lo, hi) in [
        (&s.base_outline, -9., 6.4008),
        (&s.upper_outline, 6.4, 16.4592),
    ] {
        let area: f64 = (0..outline.len())
            .map(|i| {
                let a = outline[i];
                let b = outline[(i + 1) % outline.len()];
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        for i in 0..outline.len() {
            let [x, y] = outline[i];
            let [a, b] = outline[(i + 1) % outline.len()];
            let mut q = [[x, y, lo], [a, b, lo], [a, b, hi], [x, y, hi]];
            if area < 0. {
                q.reverse();
            }
            face(q, mat::FLOODLIT_GRANITE);
        }
        let coords: Vec<f64> = outline.iter().flatten().copied().collect();
        for t in earcutr::earcut(&coords, &[], 2)
            .expect("valid mapped footprint")
            .chunks_exact(3)
        {
            let p = |i: usize| [outline[i][0], outline[i][1], hi];
            let mut q = [p(t[0]), p(t[1]), p(t[2]), p(t[2])];
            if (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[1][1] - q[0][1]) * (q[2][0] - q[0][0])
                < 0.
            {
                q.swap(0, 2);
                q[3] = q[2];
            }
            face(q, mat::FLOODLIT_GRANITE);
        }
    }
    // Roof garden terrace, four corner towers and the dominant central tower.
    for x in [-24., 24.] {
        for y in [-11., 11.] {
            box_faces(
                &mut face,
                [x - 3., y - 3., 6.4],
                [x + 3., y + 3., 21.],
                mat::FLOODLIT_GRANITE,
            );
        }
    }
    box_faces(
        &mut face,
        [-6.2, -6.2, 16.],
        [6.2, 6.2, 27.],
        mat::FLOODLIT_GRANITE,
    );
    box_faces(
        &mut face,
        [-5.2, -5.2, 27.],
        [5.2, 5.2, 32.],
        mat::FLOODLIT_GRANITE,
    );
    box_faces(
        &mut face,
        [-4.2, -4.2, 32.],
        [4.2, 4.2, 36.],
        mat::FLOODLIT_GRANITE,
    );
    for (x, y, base, top, r) in [
        (0., 0., 36., 51.816, 4.),
        (-24., -11., 21., 29.2608, 2.8),
        (-24., 11., 21., 29.2608, 2.8),
        (24., -11., 21., 29.2608, 2.8),
        (24., 11., 21., 29.2608, 2.8),
    ] {
        // Four tapered perforated faces: near LOD uses open vertical ribs and
        // horizontal bands; distant levels retain exactly the same five tips.
        let count = if tolerance < 1. { 7 } else { 3 };
        let cap = top - 1.4;
        for side in 0..4 {
            let transform = |u: f64, v: f64, z: f64| {
                let (a, b) = match side {
                    0 => (u, v),
                    1 => (-v, u),
                    2 => (-u, -v),
                    _ => (v, -u),
                };
                [x + a, y + b, z]
            };
            let width = |z: f64| r * (1. - 0.88 * (z - base) / (cap - base));
            let w0 = width(base) * 0.94;
            let w1 = width(cap) * 0.94;
            face(
                [
                    transform(-w0, -w0, base),
                    transform(w0, -w0, base),
                    transform(w1, -w1, cap),
                    transform(-w1, -w1, cap),
                ],
                mat::SPIRE_INTERIOR,
            );

            for k in 0..count {
                let u = -1. + 2. * k as f64 / (count - 1) as f64;
                let d = if tolerance < 1. { 0.055 } else { 0.13 };
                let w0 = width(base);
                let w1 = width(cap);
                face(
                    [
                        transform((u - d).max(-1.) * w0, -w0, base),
                        transform((u + d).min(1.) * w0, -w0, base),
                        transform((u + d).min(1.) * w1, -w1, cap),
                        transform((u - d).max(-1.) * w1, -w1, cap),
                    ],
                    if side % 2 == 0 {
                        mat::TEMPLE_GILT
                    } else {
                        mat::TEMPLE_MOSAIC
                    },
                );
            }
            let bands = if tolerance < 1. { 12 } else { 4 };
            for k in 0..bands {
                let z = base + (cap - base) * k as f64 / bands as f64;
                let w = width(z);
                let v = width(z + 0.16);
                face(
                    [
                        transform(-w, -w, z),
                        transform(w, -w, z),
                        transform(v, -v, z + 0.16),
                        transform(-v, -v, z + 0.16),
                    ],
                    if side % 2 == 0 {
                        mat::TEMPLE_GILT
                    } else {
                        mat::TEMPLE_MOSAIC
                    },
                );
            }
        }
        // Gilded pointed finial, not an angel statue.
        for side in 0..4 {
            let a = side as f64 * std::f64::consts::FRAC_PI_2;
            let b = a + std::f64::consts::FRAC_PI_2;
            let q = |a: f64| [x + a.cos() * 0.7, y + a.sin() * 0.7, cap];
            face([q(a), q(b), [x, y, top], [x, y, top]], mat::TEMPLE_GILT);
        }
    }
    // North and south relief panels: recessed pale panels, no copied artwork.
    if tolerance < 3. {
        for y in [-17.015, 17.015] {
            let mut q = [
                [-5.334, y, 10.],
                [5.334, y, 10.],
                [5.334, y, 13.9624],
                [-5.334, y, 13.9624],
            ];
            if y > 0. {
                q.reverse();
            }
            face(q, mat::PALE_MASONRY);
        }
        // Low terrace coping and roof planting strips stay within the footprint.
        for y in [-28.6, 28.2] {
            box_faces(
                &mut face,
                [-31.5, y, 6.4],
                [31.5, y + 0.4, 7.3],
                mat::FLOODLIT_GRANITE,
            );
            box_faces(
                &mut face,
                [-23., y.signum() * 25. - 0.5, 6.42],
                [23., y.signum() * 25. + 0.5, 6.65],
                mat::FOLIAGE,
            );
        }
    }

    m
}
fn box_faces(face: &mut impl FnMut([[f64; 3]; 4], u8), lo: [f64; 3], hi: [f64; 3], mat: u8) {
    let [x, y, z] = lo;
    let [a, b, c] = hi;
    for q in [
        [[x, y, z], [a, y, z], [a, y, c], [x, y, c]],
        [[a, b, z], [x, b, z], [x, b, c], [a, b, c]],
        [[x, b, z], [x, y, z], [x, y, c], [x, b, c]],
        [[a, y, z], [a, b, z], [a, b, c], [a, y, c]],
        [[x, y, c], [a, y, c], [a, b, c], [x, b, c]],
        [[x, b, z], [a, b, z], [a, y, z], [x, y, z]],
    ] {
        face(q, mat);
    }
}
