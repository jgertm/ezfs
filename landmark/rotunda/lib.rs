//! A solid of revolution from its architectural section. List the exposed
//! edges from the outer base up, across the roof, then down into the court.
//! Duplicate corners so that horizontal ledges meet walls at a sharp edge.
use glam::DVec3;
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex},
    plan::Plan,
};

/// Radius and height above the plan origin, in metres, at each end.
pub struct Edge {
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub material: u8,
}

pub fn revolve(model: &mut Model, plan: &Plan, centre: DVec3, section: &[Edge]) {
    let radius = section.iter().flat_map(|e| [e.from[0], e.to[0]]).fold(0., f64::max);
    // Chord sagitta <= the positional tolerance at this level.
    let sectors = (std::f64::consts::PI / (1. - (model.tolerance as f64 / radius).min(1.)).acos()).ceil().max(3.) as usize;
    revolve_faceted(model, plan, centre, section, sectors);
}

/// A regular polygonal tower (e.g. an octagonal lighthouse).
pub fn revolve_faceted(model: &mut Model, plan: &Plan, centre: DVec3, section: &[Edge], sectors: usize) {
    let radius = section.iter().flat_map(|e| [e.from[0], e.to[0]]).fold(0., f64::max);
    let height = section.iter().flat_map(|e| [e.from[1].abs(), e.to[1].abs()]).fold(0., f64::max);
    let mut vertices = Vec::new();
    let mut edges = Vec::new();
    for edge in section {
        let dr = edge.to[0] - edge.from[0];
        let dz = edge.to[1] - edge.from[1];
        let length = dr.hypot(dz);
        let start = vertices.len() as u16;
        for [r, z] in [edge.from, edge.to] {
            vertices.push(TemplateVertex {
                u: (r / radius) as f32,
                v: (z / height.max(1.0)) as f32,
                normal: [(dz / length) as f32, (-dr / length) as f32, 0.0],
                material: edge.material,
                light: 1.0,
                across: 0.0,
            });
        }
        edges.push([start + 1, start]);
    }
    let rings = (0..=sectors).map(|i| {
        let angle = std::f64::consts::TAU * (i % sectors) as f64 / sectors as f64;
        let (s, c) = angle.sin_cos();
        Ring {
            anchor: (plan.position(centre) - model.origin).as_vec3(),
            right: (plan.east() * c + plan.north() * s).as_vec3(),
            up: plan.up().as_vec3(),
            half: [radius as f32, height.max(1.) as f32],
            along: (radius * angle) as f32,
            light: 1.,
            shape: vec![],
            sky: vec![],
        }
    }).collect();
    let template = model.templates.len() as u16;
    model.templates.push(Template { vertices, edges });
    model.sweeps.push(Sweep { template, reach: (radius * (std::f64::consts::PI / sectors as f64).sin()) as f32, rings });
}
