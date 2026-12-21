//! A loft through radial sections measured at successive elevations.
pub mod district;
pub mod rectangular;

use glam::DVec3;
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex, material},
    plan::Plan,
};

/// Each section has one radius per equally spaced direction, starting
/// at local east. A shaped sweep carries the measured outline at each level.
pub fn loft(
    plan: Plan,
    sections: &[(f64, Vec<f64>)],
    crown_base: f64,
    storey: f64,
    bays: usize,
    tolerance: f64,
) -> Model {
    let mut model = Model {
        origin: plan.origin(),
        tolerance: tolerance as f32,
        lines: vec![],
        templates: vec![],
        sweeps: vec![],
    };
    let count = sections[0].1.len();
    let radius = sections
        .iter()
        .flat_map(|s| &s.1)
        .copied()
        .fold(0., f64::max);
    let step = [8, 4, 2, 1]
        .into_iter()
        .find(|&s| {
            count / s >= 4
                && radius * (1. - (std::f64::consts::PI * s as f64 / count as f64).cos())
                    <= tolerance
        })
        .unwrap_or(1);
    // Keep the section with the greatest radial error from linear
    // interpolation until every omitted section is within tolerance.
    let mut selected = vec![0, sections.len() - 1];
    let crown = sections.partition_point(|(z, _)| *z < crown_base);
    if crown > 0 && crown < sections.len() - 1 {
        selected.insert(1, crown);
    }
    let mut n = 0;
    while n + 1 < selected.len() {
        let (lo, hi) = (selected[n], selected[n + 1]);
        let mut worst = (lo, tolerance);
        for i in lo + 1..hi {
            let t = (sections[i].0 - sections[lo].0) / (sections[hi].0 - sections[lo].0);
            for j in (0..count).step_by(step) {
                let radius = sections[lo].1[j] * (1. - t) + sections[hi].1[j] * t;
                let error = (radius - sections[i].1[j]).abs();
                if error > worst.1 {
                    worst = (i, error);
                }
            }
        }
        if worst.0 > lo {
            selected.insert(n + 1, worst.0);
        } else {
            n += 1;
        }
    }
    let mut vertices = Vec::new();
    let mut edges = Vec::new();
    for j in (0..=count).step_by(step) {
        let angle = std::f64::consts::TAU * j as f64 / count as f64;
        let (s, c) = angle.sin_cos();
        vertices.push(TemplateVertex {
            u: c as f32,
            v: s as f32,
            normal: [c as f32, s as f32, 0.],
            material: material::GLAZING,
            light: 1.,
            across: j as f32 / count as f32,
        });
        if j < count {
            edges.push([(j / step) as u16, (j / step + 1) as u16]);
        }
    }
    let ring = |z: f64, radii: &[f64]| Ring {
        anchor: (plan.position(DVec3::Z * z) - model.origin).as_vec3(),
        right: plan.east().as_vec3(),
        up: plan.north().as_vec3(),
        half: [radius as f32; 2],
        along: ((z - sections[0].0) / storey) as f32,
        light: 1.,
        shape: vertices
            .iter()
            .enumerate()
            .map(|(j, v)| {
                let r = (radii[j * step % count] / radius) as f32;
                [r * v.u, r * v.v]
            })
            .collect(),
        sky: vec![],
    };
    let rings: Vec<_> = selected
        .iter()
        .map(|&i| ring(sections[i].0, &sections[i].1))
        .collect();
    let rim = rings.last().unwrap().clone();
    let mut centre = rim.clone();
    centre.half = [0., 0.];
    // The crown roof is horizontal. Keep its normals separate from
    // the glazing at the outer edge.
    let roof_vertices = vertices
        .iter()
        .copied()
        .map(|mut v| {
            v.normal = [0., 0., -1.];
            v.material = material::ROOFING;
            v
        })
        .collect();
    let roof_edges = edges.clone();
    let split = selected.partition_point(|i| *i < crown);
    let lit = vertices.clone();
    for vertex in &mut vertices {
        vertex.material = material::CURTAIN_WALL;
        vertex.across *= bays as f32;
    }
    model.templates.push(Template { vertices, edges });
    model.sweeps.push(Sweep {
        template: 0,
        reach: radius as f32,
        rings: rings[..=split].to_vec(),
    });
    model.templates.push(Template {
        vertices: roof_vertices,
        edges: roof_edges,
    });
    model.sweeps.push(Sweep {
        template: 1,
        reach: radius as f32,
        rings: vec![rim, centre],
    });
    if split + 1 < rings.len() {
        model.templates.push(Template {
            vertices: lit,
            edges: model.templates[0].edges.clone(),
        });
        model.sweeps.push(Sweep {
            template: 2,
            reach: radius as f32,
            rings: rings[split..].to_vec(),
        });
    }
    model
}
