//! Bake the Pacifica Cantina exterior from referenced architectural proportions.
use clap::Parser;
use glam::DVec3;
use landmark_format::{mesh::Model, plan::Plan};
use landmark_levels::{Args, cuboid, entry, load, panel, turned};
use serde::Deserialize;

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
    let s: Survey = load(&args.survey)?;
    let written = args
        .outputs
        .bake(&s.plan, |tolerance| Ok(model(&s, tolerance)))?;
    // Include the embedded deck skirt (-2 m) and projecting posts (8.3 m).
    let h = 5.2;
    let r = 22.;
    let middle = s.ground + DVec3::Z * 3.2;
    args.outputs.finish(&entry(
        s.name,
        s.attribution,
        &s.plan,
        middle,
        DVec3::new(r, r, h),
        written.levels,
    ))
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
    let point = turned(s.plan, s.rotation_degrees);
    let mut face = |corners: [[f64; 3]; 4], mat: u8| {
        panel(&mut m, corners.map(&point), 22., mat)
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
    for [a, b] in [[[-12., -13.], [9., -13.]], [[9., -13.], [9., 13.]], [[9., 13.], [-12., 13.]]] {
        let at = |p: [f64; 2], z| [p[0], p[1], z];
        face([at(a, -2.), at(b, -2.), at(b, 1.), at(a, 1.)], 70);
    }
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
            cuboid(
                &mut face,
                [x - 0.13, y - 0.13, -0.5],
                [x + 0.13, y + 0.13, top],
                54,
            );
        }
    }
    // Ocean rail and the return rails. Leave the landward entrance open.
    for z in [1.18, 2.05] {
        cuboid(&mut face, [-12.1, -13., z], [-11.9, 13., z + 0.12], 70);
        for y in [-13., 12.9] {
            cuboid(&mut face, [-12., y, z], [9., y + 0.1, z + 0.12], 70);
        }
    }
    if tolerance < 1. {
        for y in -13..=13 {
            cuboid(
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
