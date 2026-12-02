//! Two side trusses joined over the traffic. Each panel station gives the
//! lower and upper chords at both faces, in the surveyed tangent plane.
use glam::DVec3;
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex},
    plan::Plan,
};
use serde::Deserialize;
use std::collections::BTreeMap;

const SILVER_GREY: u8 = 53;

#[derive(Deserialize)]
pub struct Bay {
    pub lower: Vec<[DVec3; 2]>,
    pub upper: Vec<[DVec3; 2]>,
    pub through: bool,
    #[serde(default)]
    pub pratt: bool,
}

pub fn model(plan: Plan, bays: &[Bay], width: f64, tolerance: f64, material: Option<u8>) -> Model {
    let mut model = Model {
        origin: plan.origin(),
        tolerance: tolerance as f32,
        lines: vec![],
        templates: vec![],
        sweeps: vec![],
    };
    let mut member = gantry::members(
        &mut model,
        plan.east(),
        plan.up(),
        tolerance,
        material.unwrap_or(SILVER_GREY),
    );
    for bay in bays {
        let panels = bay.lower.len() - 1;
        // At distant levels the individual diagonals merge. Keep the
        // change of direction at each cantilever pier and its open silhouette.
        let coarse = tolerance >= 4.;
        if coarse && !bay.through {
            continue;
        }
        let stride = if coarse { (panels / 4).max(1) } else { 1 };
        let mut stations: Vec<_> = (0..panels).step_by(stride).collect();
        stations.push(panels);
        for w in stations.windows(2) {
            let (a, b) = (w[0], w[1]);
            for side in 0..2 {
                let lo = |i: usize| plan.position(bay.lower[i][side]);
                let hi = |i: usize| plan.position(bay.upper[i][side]);
                member(hi(a), hi(b), width, width);
                if !coarse {
                    member(lo(a), lo(b), width, width);
                    let rising = if bay.pratt {
                        a * 2 >= panels
                    } else {
                        a % 2 == 0
                    };
                    let (from, to) = if rising {
                        (lo(a), hi(b))
                    } else {
                        (hi(a), lo(b))
                    };
                    member(from, to, width * 0.6, width * 0.6);
                }
                if a == 0 || (!coarse && bay.through) {
                    member(lo(a), hi(a), width, width);
                }
            }
            if bay.through && (!coarse || a == 0) {
                member(
                    plan.position(bay.upper[a][0]),
                    plan.position(bay.upper[a][1]),
                    width,
                    width,
                );
            }
        }
    }
    drop(member);
    model
}

/// Members surveyed separately from the steel frame (the deck, bents and piers).
#[derive(Deserialize)]
pub struct Piece {
    a: DVec3,
    b: DVec3,
    width: f64,
    depth: f64,
    material: u8,
    #[serde(default)]
    pile: bool,
    #[serde(default)]
    fill: bool,
}

// One pair of cross sections per material and resolution, shared by all bents.
fn sections(material: u8, sides: usize, fill: bool) -> (Template, Template) {
    let rim: Vec<[f32; 2]> = if fill {
        vec![[-2., -1.], [2., -1.], [1., 1.], [-1., 1.]]
    } else if sides == 0 {
        vec![[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
    } else {
        (0..sides)
            .map(|i| {
                let (y, x) = (std::f64::consts::TAU * i as f64 / sides as f64).sin_cos();
                [x as f32, y as f32]
            })
            .collect()
    };
    let mut wall = Template::default();
    for i in 0..rim.len() {
        let a = rim[i];
        let b = rim[(i + 1) % rim.len()];
        let normal = glam::Vec2::new(b[1] - a[1], a[0] - b[0]).normalize();
        for [u, v] in [a, b] {
            wall.vertices.push(TemplateVertex {
                u,
                v,
                normal: [normal.x, normal.y, 0.],
                material,
                light: 1.,
                across: u,
            });
        }
        wall.edges.push([(2 * i + 1) as u16, (2 * i) as u16]);
    }
    let mut cap = wall.clone();
    for p in &mut cap.vertices {
        p.normal = [0., 0., 1.];
    }
    (wall, cap)
}
pub fn substructure(model: &mut Model, plan: Plan, pieces: &[Piece], tolerance: f64) {
    let mut templates = BTreeMap::new();
    for p in pieces {
        if p.pile && tolerance > p.width * 3. {
            continue;
        }
        let axis = (p.b - p.a).normalize();
        let side = axis
            .truncate()
            .try_normalize()
            .map(|u| -u.perp())
            .unwrap_or(glam::DVec2::X);
        let right = side.extend(0.);
        let up = right.cross(axis);
        // Limit the chord's sagitta to the mesh tolerance.
        let sides = if p.pile {
            (std::f64::consts::PI / (1. - (2. * tolerance / p.width).min(1.)).acos())
                .ceil()
                .max(4.) as usize
        } else {
            0
        };
        let template = *templates
            .entry((p.material, sides, p.fill))
            .or_insert_with(|| {
                let i = model.templates.len() as u16;
                let (wall, cap) = sections(p.material, sides, p.fill);
                model.templates.extend([wall, cap]);
                i
            });
        let rotate = |v: DVec3| plan.east() * v.x + plan.north() * v.y + plan.up() * v.z;
        let ring = |pt: DVec3| Ring {
            anchor: rotate(pt).as_vec3(),
            right: rotate(right).as_vec3(),
            up: rotate(up).as_vec3(),
            half: [p.width as f32 / 2., p.depth as f32 / 2.],
            along: 0.,
            light: 1.,
            shape: vec![],
            sky: vec![],
        };
        let ends = [ring(p.a), ring(p.b)];
        // The lower end of each pile lies below the bed. The exposed ends
        // of the decks, fenders and cabins both need a face.
        if !p.pile {
            let mut start = ends[0].clone();
            start.right = -start.right;
            let mut point = start.clone();
            point.half = [0., 0.];
            model.sweeps.push(Sweep {
                template: template + 1,
                reach: 0.,
                rings: vec![start, point],
            });
        }
        let mut tip = ends[1].clone();
        tip.half = [0., 0.];
        model.sweeps.push(Sweep {
            template: template + 1,
            reach: 0.,
            rings: vec![ends[1].clone(), tip],
        });
        model.sweeps.push(Sweep {
            template,
            reach: (p.a.distance(p.b) / 2.) as f32,
            rings: ends.into(),
        });
    }
}
