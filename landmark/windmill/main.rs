//! Bake the two Golden Gate Park windmill exteriors.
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
#[command(about = "Bake a Golden Gate Park windmill")]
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
    murphy: bool,
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let s: Survey = serde_json::from_slice(&fs::read(&args.survey).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if args.out.len() != args.tolerances.len()
        || args.path.len() != args.out.len()
        || !args.tolerances.windows(2).all(|w| w[0] < w[1])
    {
        return Err("windmill levels need matching paths and increasing tolerances".into());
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
    laps::lap("tessellate and bake windmill levels");
    // Covers the tower, tail fan and full diagonal sail sweep, including skirt.
    let h = 24.;
    let r = 23.;
    let centre = s.plan.position(s.ground + DVec3::Z * 23.);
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

// Local x faces the Pacific; local y spans the rotor. The cap is posed
// facing west: caps yaw and sails rotate, so neither is a permanent bearing.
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
            right: (q - p).normalize().as_vec3(),
            up: normal.as_vec3(),
            half: [24.; 2],
            along: 0.,
            light: 1.,
            shape: vec![
                [(-p.distance(q) / 48.) as f32, 0.],
                [(p.distance(q) / 48.) as f32, 0.],
            ],
            sky: vec![],
        };
        m.sweeps.push(Sweep {
            template,
            reach: 0.,
            rings: vec![ring(a, b), ring(d, c)],
        });
    };

    let murphy = s.murphy;
    let n = if murphy { 8 } else { 32 };
    let base = if murphy { 9.14 } else { 1.52 };
    let shoulder = if murphy { 24.0 } else { 19.0 };
    let top = if murphy { 28.96 } else { 22.86 };
    let radius = if murphy { 5.6 } else { 5.03 };
    // Round north tower versus eight flat faces of the south smock tower.
    for (z0, r0, z1, r1, mat) in [
        (-1., radius, base, radius, if murphy { 48 } else { 17 }),
        (base, radius, shoulder, 3.05, if murphy { 76 } else { 74 }),
    ] {
        shell(&mut face, n, z0, r0, z1, r1, mat);
    }
    // Low Dutch rounded cap and the taller copper ogee of Murphy. Several
    // rings preserve the roof profile without a texture or a high-poly mesh.
    let cap = if murphy {
        vec![
            (0., 3.55),
            (0.22, 3.7),
            (0.48, 3.1),
            (0.78, 1.8),
            (1., 0.02),
        ]
    } else {
        vec![
            (0., 3.4),
            (0.25, 3.35),
            (0.65, 2.45),
            (0.9, 1.2),
            (1., 0.02),
        ]
    };
    for w in cap.windows(2) {
        shell(
            &mut face,
            24,
            shoulder + w[0].0 * (top - shoulder),
            w[0].1,
            shoulder + w[1].0 * (top - shoulder),
            w[1].1,
            75,
        );
    }
    // Gallery at the masonry shoulder, on brackets, with an open rail.
    let deck = if murphy { 9.14 } else { 5.0 };
    let gallery = if murphy { 11.5 } else { 9.2 };
    shell(&mut face, n, deck - 0.25, gallery, deck, gallery, 70);
    for z in [deck + 0.12, deck + 1.05] {
        shell(
            &mut face,
            n,
            z,
            gallery,
            z + 0.1,
            gallery,
            if murphy { 70 } else { 74 },
        );
    }
    for i in 0..n {
        let a = std::f64::consts::TAU * (i as f64) / (n as f64);
        let (y, x) = a.sin_cos();
        box_faces(
            &mut face,
            [x * gallery - 0.055, y * gallery - 0.055, deck],
            [x * gallery + 0.055, y * gallery + 0.055, deck + 1.15],
            54,
        );
    }
    for i in 0..n {
        let p = |j: usize, r: f64, z: f64| {
            let a = std::f64::consts::TAU * j as f64 / n as f64;
            [r * a.cos(), r * a.sin(), z]
        };
        face(
            [
                p(i, 3.5, deck),
                p(i, gallery, deck),
                p(i + 1, gallery, deck),
                p(i + 1, 3.5, deck),
            ],
            70,
        );
        let a = p(i, radius, deck - 4.);
        let b = p(i, gallery - 0.3, deck - 0.25);
        // Narrow beam in the vertical radial plane, visible under the gallery.
        let c = [b[0], b[1], b[2] - 0.18];
        let d = [a[0], a[1], a[2] - 0.18];
        face([a, b, c, d], 70);
        face([d, c, b, a], 70);
    }
    // Four open lattice sails, no opaque canvas in the restored displays.
    let hub = if murphy { 26.0 } else { 20.1 };
    let length = if murphy { 17.3736 } else { 15.5448 };
    box_faces(
        &mut face,
        [2.5, -0.4, hub - 0.4],
        [5.25, 0.4, hub + 0.4],
        54,
    );
    for arm in 0..4 {
        let a = std::f64::consts::FRAC_PI_4 + arm as f64 * std::f64::consts::FRAC_PI_2;
        let (sn, cs) = a.sin_cos();
        let rotor = |r: f64, w: f64| [5.4, r * cs - w * sn, hub + r * sn + w * cs];
        let mut strip = |r0: f64, r1: f64, w0: f64, w1: f64, mat| {
            let q = [rotor(r0, w0), rotor(r1, w0), rotor(r1, w1), rotor(r0, w1)];
            face(q, mat);
            let mut back = q;
            back.reverse();
            face(back, mat);
        };
        strip(0., length, -0.17, 0.17, 54);
        for w in [0.45, 1.05, 1.65, 2.25] {
            strip(
                3.0,
                length - 0.25,
                w - 0.045,
                w + 0.045,
                if murphy { 54 } else { 70 },
            );
        }
        let count = if tolerance < 1. { 19 } else { 10 };
        for j in 0..=count {
            let r = 3. + (length - 3.25) * j as f64 / count as f64;
            strip(r - 0.05, r + 0.05, 0., 2.3, if murphy { 54 } else { 70 });
        }
    }
    // Small rear fantail and its strut, distinct from the main rotor.
    box_faces(
        &mut face,
        [-8., -0.12, shoulder + 1.],
        [-3., 0.12, shoulder + 1.25],
        54,
    );
    for i in 0..8 {
        let a = std::f64::consts::TAU * i as f64 / 8.;
        let (sn, cs) = a.sin_cos();
        let q = [
            [-8. + cs * 0.35, 0., shoulder + 1.8 + sn * 0.35],
            [-8. + cs * 1.7, 0., shoulder + 1.8 + sn * 1.7],
            [
                -8. + cs * 1.7 - sn * 0.55,
                0.,
                shoulder + 1.8 + sn * 1.7 + cs * 0.55,
            ],
            [
                -8. + cs * 0.35 - sn * 0.2,
                0.,
                shoulder + 1.8 + sn * 0.35 + cs * 0.2,
            ],
        ];
        face(q, 54);
        let mut back = q;
        back.reverse();
        face(back, 54);
    }
    for z in [shoulder - 9., shoulder - 4.] {
        let r = radius + (3.05 - radius) * (z - base) / (shoulder - base);
        box_faces(&mut face, [r, -0.30, z], [r + 0.10, 0.30, z + 0.95], 54);
        box_faces(
            &mut face,
            [r + 0.105, -0.21, z + 0.09],
            [r + 0.12, 0.21, z + 0.86],
            24,
        );
    }
    // Dark entrance on the ocean side of the masonry, with white surround.
    box_faces(
        &mut face,
        [radius - 0.12, -0.65, 0.],
        [radius + 0.06, 0.65, 2.5],
        54,
    );
    box_faces(
        &mut face,
        [radius + 0.065, -0.48, 0.],
        [radius + 0.08, 0.48, 2.3],
        24,
    );
    m
}
fn shell(
    face: &mut impl FnMut([[f64; 3]; 4], u8),
    n: usize,
    z0: f64,
    r0: f64,
    z1: f64,
    r1: f64,
    mat: u8,
) {
    for i in 0..n {
        let p = |j: usize, r: f64, z: f64| {
            let a = std::f64::consts::TAU * j as f64 / n as f64;
            [r * a.cos(), r * a.sin(), z]
        };
        face(
            [
                p(i, r0, z0),
                p(i + 1, r0, z0),
                p(i + 1, r1, z1),
                p(i, r1, z1),
            ],
            mat,
        );
    }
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
