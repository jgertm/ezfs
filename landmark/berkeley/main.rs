//! Bake Sather Tower from the university location, height and exterior references.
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
#[command(about = "Bake UC Berkeley Sather Tower")]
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
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let s: Survey = serde_json::from_slice(&fs::read(&args.survey).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if args
        .tolerances
        .first()
        .is_none_or(|t| !t.is_finite() || *t <= 0.)
        || args.out.len() != args.tolerances.len()
        || args.path.len() != args.out.len()
        || !args.tolerances.windows(2).all(|w| w[0] < w[1])
    {
        return Err("Berkeley levels need matching paths and increasing tolerances".into());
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
    laps::lap("tessellate and bake Berkeley levels");
    // Include the embedded foundation and full 307-foot summit.
    let h = 48.;
    let r = 9.;
    let centre = s.plan.position(s.ground + DVec3::Z * 46.);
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

// Square shaft, three open belfry bays on each face and a steep pyramid.
// Detail elevations and widths are estimates from the credited university photographs.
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
            half: [50.; 2],
            along: 0.,
            light: 1.,
            shape: vec![
                [(-p.distance(q) / 100.) as f32, 0.],
                [(p.distance(q) / 100.) as f32, 0.],
            ],
            sky: vec![],
        };
        m.sweeps.push(Sweep {
            template,
            reach: 0.,
            rings: vec![ring(a, b), ring(d, c)],
        });
    };
    let stone = 31; // white mineral cladding
    box_faces(&mut face, [-5.8, -5.8, -2.], [5.8, 5.8, 2.], stone);
    box_faces(&mut face, [-4.8, -4.8, 2.], [4.8, 4.8, 60.96], stone);
    for (half, bottom, top) in [(5.2, 59.5, 60.96), (5.5, 70.5, 72.0), (5.8, 73.0, 74.0)] {
        box_faces(&mut face, [-half, -half, bottom], [half, half, top], stone);
    }
    // Open chamber: corner piers and two slender intermediate piers on each face.
    for x in [-4.5, 4.5] {
        for y in [-4.5, 4.5] {
            box_faces(
                &mut face,
                [x - 0.55, y - 0.55, 60.96],
                [x + 0.55, y + 0.55, 70.5],
                stone,
            );
        }
    }
    for side in 0..4 {
        let turn = |p: [f64; 3]| {
            let [x, y, z] = p;
            match side {
                0 => [x, y, z],
                1 => [-y, x, z],
                2 => [-x, -y, z],
                _ => [y, -x, z],
            }
        };
        let mut front = |q: [[f64; 3]; 4], mat| face(q.map(turn), mat);
        for x in [-1.5, 1.5] {
            box_faces(
                &mut front,
                [x - 0.25, -4.9, 60.96],
                [x + 0.25, -4.1, 68.8],
                stone,
            );
        }
        // Curved heads of the three openings; leave their centres transparent.
        for x in [-3., 0., 3.] {
            let segments = if tolerance < 3. { 8 } else { 3 };
            for i in 0..segments {
                let a = std::f64::consts::PI * i as f64 / segments as f64;
                let b = std::f64::consts::PI * (i + 1) as f64 / segments as f64;
                let p = [x + 1.25 * a.cos(), -4.91, 67.6 + 1.25 * a.sin()];
                let q = [x + 1.25 * b.cos(), -4.91, 67.6 + 1.25 * b.sin()];
                front([p, q, [q[0], q[1], 70.5], [p[0], p[1], 70.5]], stone);
            }
        }
        // Clock face and fixed hands. No bitmap or university imagery is copied.
        let n = if tolerance < 1. { 32 } else { 16 };
        for i in 0..n {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            let b = std::f64::consts::TAU * (i + 1) as f64 / n as f64;
            front(
                [
                    [2. * a.cos(), -4.815, 54.0 + 2. * a.sin()],
                    [2. * b.cos(), -4.815, 54.0 + 2. * b.sin()],
                    [0., -4.815, 54.0],
                    [0., -4.815, 54.0],
                ],
                17,
            );
        }
        box_faces(&mut front, [-0.10, -4.85, 53.8], [0.10, -4.82, 55.6], 7);
        box_faces(&mut front, [-0.10, -4.85, 53.9], [1.25, -4.82, 54.1], 7);
        if tolerance < 1. {
            for i in 0..12 {
                let a = std::f64::consts::TAU * i as f64 / 12.;
                let (x, z) = (1.7 * a.sin(), 54.0 + 1.7 * a.cos());
                box_faces(
                    &mut front,
                    [x - 0.07, -4.85, z - 0.10],
                    [x + 0.07, -4.82, z + 0.10],
                    7,
                );
            }
        }
        // Slender stone balusters between the upper cornice and roof platform.
        if tolerance < 3. {
            for i in -5..=5 {
                let x = i as f64 * 0.8;
                box_faces(
                    &mut front,
                    [x - 0.09, -5.0, 72.],
                    [x + 0.09, -4.8, 73.],
                    stone,
                );
            }
        }
        // Four triangular roof planes retain the square silhouette at every LOD.
        front(
            [
                [-4.8, -4.8, 74.0],
                [4.8, -4.8, 74.0],
                [0., 0., 92.0],
                [0., 0., 92.0],
            ],
            41,
        );
    }
    for x in [-5., 5.] {
        for y in [-5., 5.] {
            box_faces(
                &mut face,
                [x - 0.35, y - 0.35, 72.0],
                [x + 0.35, y + 0.35, 76.0],
                stone,
            );
        }
    }
    box_faces(
        &mut face,
        [-0.12, -0.12, 91.9],
        [0.12, 0.12, 307. * 0.3048],
        27,
    );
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
