//! Bake Sather Tower from the university location, height and exterior references.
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
    // Include the embedded foundation and full 307-foot summit.
    let h = 48.;
    let r = 9.;
    let middle = s.ground + DVec3::Z * 46.;
    args.outputs.finish(&entry(
        s.name,
        s.attribution,
        &s.plan,
        middle,
        DVec3::new(r, r, h),
        written.levels,
    ))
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
    let point = turned(s.plan, s.rotation_degrees);
    let mut face = |corners: [[f64; 3]; 4], mat: u8| {
        panel(&mut m, corners.map(&point), 50., mat)
    };
    let stone = 31; // white mineral cladding
    cuboid(&mut face, [-5.8, -5.8, -2.], [5.8, 5.8, 2.], stone);
    cuboid(&mut face, [-4.8, -4.8, 2.], [4.8, 4.8, 60.96], stone);
    for (half, bottom, top) in [(5.2, 59.5, 60.96), (5.5, 70.5, 72.0), (5.8, 73.0, 74.0)] {
        cuboid(&mut face, [-half, -half, bottom], [half, half, top], stone);
    }
    // Open chamber: corner piers and two slender intermediate piers on each face.
    for x in [-4.5, 4.5] {
        for y in [-4.5, 4.5] {
            cuboid(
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
            cuboid(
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
        cuboid(&mut front, [-0.10, -4.85, 53.8], [0.10, -4.82, 55.6], 7);
        cuboid(&mut front, [-0.10, -4.85, 53.9], [1.25, -4.82, 54.1], 7);
        if tolerance < 1. {
            for i in 0..12 {
                let a = std::f64::consts::TAU * i as f64 / 12.;
                let (x, z) = (1.7 * a.sin(), 54.0 + 1.7 * a.cos());
                cuboid(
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
                cuboid(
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
            cuboid(
                &mut face,
                [x - 0.35, y - 0.35, 72.0],
                [x + 0.35, y + 0.35, 76.0],
                stone,
            );
        }
    }
    cuboid(
        &mut face,
        [-0.12, -0.12, 91.9],
        [0.12, 0.12, 307. * 0.3048],
        27,
    );
    m
}
