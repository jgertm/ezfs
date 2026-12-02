//! Bake the Pacifica Cantina exterior from referenced architectural proportions.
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
#[command(about = "Bake the Linda Mar beachfront Cantina")]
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
    if args.out.len() != args.tolerances.len()
        || args.path.len() != args.out.len()
        || !args.tolerances.windows(2).all(|w| w[0] < w[1])
    {
        return Err("cantina levels need matching paths and increasing tolerances".into());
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
    laps::lap("tessellate and bake cantina levels");
    // Include the embedded deck skirt (-2 m) and projecting posts (8.3 m).
    let h = 5.2;
    let r = 22.;
    let centre = s.plan.position(s.ground + DVec3::Z * 3.2);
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

// Local x points landward, y along the beach. Dimensions are scenic estimates
// from the two 2019 exterior photographs cited in pacifica.json, not a survey.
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
            half: [22.; 2],
            along: 0.,
            light: 1.,
            shape: vec![
                [(-p.distance(q) / 44.) as f32, 0.],
                [(p.distance(q) / 44.) as f32, 0.],
            ],
            sky: vec![],
        };
        m.sweeps.push(Sweep {
            template,
            reach: 0.,
            rings: vec![ring(a, b), ring(d, c)],
        });
    };
    // Two opposed shed roofs, tall clerestories and a lower service core.
    for (y0, y1, z0, z1) in [
        (-12., -4., 3.7, 7.4),
        (-4., 4., 4.3, 4.3),
        (4., 12., 7.4, 3.7),
    ] {
        face(
            [[-8.8, y0, z0], [8.8, y0, z0], [8.8, y1, z1], [-8.8, y1, z1]],
            59,
        );
        face([[8., y0, 0.], [8., y1, 0.], [8., y1, z1], [8., y0, z0]], 70);
        face(
            [[-8., y1, 0.], [-8., y0, 0.], [-8., y0, z0], [-8., y1, z1]],
            70,
        );
        face(
            [[-8., y0, 0.], [8., y0, 0.], [8., y0, z0], [-8., y0, z0]],
            70,
        );
        face(
            [[8., y1, 0.], [-8., y1, 0.], [-8., y1, z1], [8., y1, z1]],
            70,
        );
    }
    // Deck wraps the beach facade; its supporting skirt embeds in the dunes.
    face(
        [
            [-12., -13., 1.],
            [9., -13., 1.],
            [9., 13., 1.],
            [-12., 13., 1.],
        ],
        70,
    );
    face(
        [
            [-12., 13., -2.],
            [-12., -13., -2.],
            [-12., -13., 1.],
            [-12., 13., 1.],
        ],
        70,
    );
    // Windows replace wall panels in the visual facade with a small offset.
    for x in [-8.015, 8.015] {
        for (a, b) in [(-10.8, -6.), (-2.8, 2.8), (6., 10.8)] {
            let mut q = [[x, a, 1.2], [x, b, 1.2], [x, b, 3.25], [x, a, 3.25]];
            if x < 0. {
                q.reverse();
            }
            face(q, 24);
        }
    }
    // Pale structural uprights extend above the roofs, the distinctive rhythm
    // visible even when the timber siding has become a single distant colour.
    for x in [-8.9, 8.9] {
        for (y, top) in [
            (-12., 4.6),
            (-8., 6.5),
            (-4., 8.3),
            (4., 8.3),
            (8., 6.5),
            (12., 4.6),
        ] {
            box_faces(
                &mut face,
                [x - 0.13, y - 0.13, -0.5],
                [x + 0.13, y + 0.13, top],
                54,
            );
        }
    }
    // Ocean rail and the return rails. Leave the landward entrance open.
    for z in [1.18, 2.05] {
        box_faces(&mut face, [-12.1, -13., z], [-11.9, 13., z + 0.12], 70);
        for y in [-13., 12.9] {
            box_faces(&mut face, [-12., y, z], [9., y + 0.1, z + 0.12], 70);
        }
    }
    if tolerance < 1. {
        for y in -13..=13 {
            box_faces(
                &mut face,
                [-12.08, y as f64 - 0.05, 1.],
                [-11.92, y as f64 + 0.05, 2.17],
                54,
            );
        }
    }
    // Entrance ramp on the highway side.
    face(
        [[9., -2., 1.], [18., -2., 0.], [18., 2., 0.], [9., 2., 1.]],
        1,
    );
    // Purple bell sign on both tall monitor walls, readable from either coast
    // approach. A white flared bell silhouette is geometric, never a texture.
    for y in [-4.025, 4.025] {
        let mut q = [[-1.1, y, 5.1], [1.1, y, 5.1], [1.1, y, 7.2], [-1.1, y, 7.2]];
        if y > 0. {
            q.reverse();
        }
        face(q, 71);
        let mut q = [
            [-0.85, y + y.signum() * 0.01, 5.5],
            [0.85, y + y.signum() * 0.01, 5.5],
            [0.45, y + y.signum() * 0.01, 6.65],
            [-0.45, y + y.signum() * 0.01, 6.65],
        ];
        if y > 0. {
            q.reverse();
        }
        face(q, 54);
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
