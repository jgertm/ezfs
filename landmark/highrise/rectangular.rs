//! Loft straight-sided facades through rectangular sections in a local plane.
use glam::{DVec2, DVec3};
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex},
    plan::Plan,
};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Rectangular {
    pub centre: DVec2,
    pub axis: DVec2,
    pub material: u8,
    /// Local elevation and the two half widths. The last section may be a ridge or point.
    pub sections: Vec<(f64, DVec2)>,
    pub cap: bool,
    /// Storey height and horizontal window pitch in metres.
    pub window_grid: Option<[f64; 2]>,
    /// Rise per metre along the first axis on the uppermost section.
    #[serde(default)]
    pub roof_slope: f64,
}

fn select(sections: &[(f64, DVec2)], tolerance: f64) -> Vec<usize> {
    let mut kept = vec![0, sections.len() - 1];
    let mut i = 0;
    while i + 1 < kept.len() {
        let (a, b) = (kept[i], kept[i + 1]);
        let (za, ra) = sections[a];
        let (zb, rb) = sections[b];
        let furthest = (a + 1..b)
            .map(|j| {
                let (z, r) = sections[j];
                (j, r.distance(ra.lerp(rb, (z - za) / (zb - za))))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match furthest {
            Some((j, error)) if error > tolerance => kept.insert(i + 1, j),
            _ => i += 1,
        }
    }
    kept
}

pub(super) fn panel(
    model: &mut Model,
    template: u16,
    bottom: [DVec3; 2],
    top: [DVec3; 2],
    vertical: [f32; 2],
    reach: f32,
) {
    let horizontal = (bottom[1] - bottom[0]) + (top[1] - top[0]);
    let Some(right) = horizontal.try_normalize() else {
        return;
    };
    let Some(normal) = right
        .cross(top[0] + top[1] - bottom[0] - bottom[1])
        .try_normalize()
    else {
        return;
    };
    // These are panels of a solid, so subpixel widening applies to the
    // width of the face. A sloping roof has different end-edge directions.
    let radius = 0.5 * bottom[0].distance(bottom[1]).max(top[0].distance(top[1]));
    let ring = |[a, b]: [DVec3; 2], along| {
        let edge = b - a;
        let half = edge.length() * 0.5;
        let f = (half / radius) as f32;
        Ring {
            anchor: ((a + b) * 0.5).as_vec3(),
            right: edge.try_normalize().unwrap_or(right).as_vec3(),
            up: normal.as_vec3(),
            half: if half == 0. {
                [0., 0.]
            } else {
                [radius as f32; 2]
            },
            along,
            light: 1.,
            shape: vec![[-f, 0.], [f, 0.]],
            sky: vec![],
        }
    };
    model.sweeps.push(Sweep {
        template,
        reach,
        rings: vec![ring(bottom, vertical[0]), ring(top, vertical[1])],
    });
}

pub fn model(plan: Plan, solids: &[Rectangular], tolerance: f64) -> Result<Model, String> {
    let mut model = Model {
        origin: plan.origin(),
        tolerance: tolerance as f32,
        lines: vec![],
        templates: vec![],
        sweeps: vec![],
    };
    for s in solids {
        if s.sections.len() < 2
            || !s.axis.is_normalized()
            || !s.centre.is_finite()
            || !s.roof_slope.is_finite()
            || !s
                .sections
                .iter()
                .all(|(z, r)| z.is_finite() && r.is_finite() && r.min_element() >= 0.)
            || s.sections.windows(2).any(|w| w[0].0 >= w[1].0)
        {
            return Err("invalid rectangular high-rise sections".into());
        }
        let template = model.templates.len() as u16;
        model.templates.push(Template {
            vertices: [-1., 1.]
                .map(|u| TemplateVertex {
                    u,
                    v: 0.,
                    normal: [0., 1., 0.],
                    material: s.material,
                    light: 1.,
                    across: s.window_grid.map_or(0., |g| (1. / g[1]) as f32),
                })
                .to_vec(),
            edges: vec![[0, 1]],
        });
        let corners = |i: usize| {
            let (z, r) = s.sections[i];
            [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(x, y)| {
                let q = s.centre + s.axis * (r.x * x) + s.axis.perp() * (r.y * y);
                let z = if i + 1 == s.sections.len() {
                    z + x * r.x * s.roof_slope
                } else {
                    z
                };
                plan.east() * q.x + plan.north() * q.y + plan.up() * z
            })
        };
        let kept = select(&s.sections, tolerance);
        for pair in kept.windows(2) {
            let (lo, hi) = (corners(pair[0]), corners(pair[1]));
            for j in 0..4 {
                let k = (j + 1) % 4;
                let floors = [pair[0], pair[1]].map(|i| {
                    s.window_grid
                        .map_or(0., |g| ((s.sections[i].0 - s.sections[0].0) / g[0]) as f32)
                });
                panel(&mut model, template, [lo[j], lo[k]], [hi[j], hi[k]], floors, 0.);
            }
        }
        if s.cap {
            let [a, b, c, d] = corners(*kept.last().unwrap());
            panel(&mut model, template, [a, b], [d, c], [0.; 2], 0.);
        }
    }
    Ok(model)
}
