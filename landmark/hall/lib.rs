//! Extrude a measured barrel-vault section along the ridge of a hall.
use glam::DVec2;
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex, material},
    plan::Plan,
};

/// The end centres are plan coordinates in metres. The section runs from
/// left to right across the roof and records (offset from ridge, height
/// above base) in metres. Vertical end walls follow the same section.
pub fn vault(
    model: &mut Model,
    plan: Plan,
    ends: [DVec2; 2],
    base: f64,
    roof: &[DVec2],
    roof_material: u8,
) {
    let axis = (ends[1] - ends[0]).normalize();
    let across = DVec2::new(axis.y, -axis.x);
    let right = (plan.east() * across.x + plan.north() * across.y).as_vec3();
    let half_width = roof.iter().map(|p| p.x.abs()).fold(0., f64::max);
    let height = roof.iter().map(|p| p.y).fold(0., f64::max);
    let ring = |end: DVec2| Ring {
        anchor: (plan.position(end.extend(base)) - model.origin).as_vec3(),
        right,
        up: plan.up().as_vec3(),
        half: [half_width as f32, height as f32],
        along: (end - ends[0]).dot(axis) as f32,
        light: 1.,
        shape: vec![],
        sky: vec![],
    };
    // Split the worst chord until the whole measured roof is within
    // this model level's vertical tolerance.
    let crest = roof
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.y.total_cmp(&b.y))
        .unwrap()
        .0;
    let mut keep = vec![0, crest, roof.len() - 1];
    keep.dedup();
    let mut j = 0;
    while j + 1 < keep.len() {
        let (lo, hi) = (keep[j], keep[j + 1]);
        let a = roof[lo];
        let d = roof[hi] - a;
        let worst = (lo + 1..hi)
            .map(|k| {
                let p = roof[k] - a;
                (k, (p.y - p.x * d.y / d.x).abs())
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((k, _)) = worst.filter(|w| w.1 > model.tolerance as f64) {
            keep.insert(j + 1, k);
        } else {
            j += 1;
        }
    }
    let roof: Vec<_> = keep.into_iter().map(|k| roof[k]).collect();
    let left = DVec2::new(roof[0].x, 0.);
    let right_base = DVec2::new(roof.last().unwrap().x, 0.);
    let vertex = |p: DVec2, normal: [f32; 3], material| TemplateVertex {
        u: (p.x / half_width) as f32,
        v: (p.y / height) as f32,
        normal,
        material,
        light: 1.,
        across: p.x as f32,
    };
    let mut shell = Template {
        vertices: vec![],
        edges: vec![],
    };
    let mut face = |a: DVec2, b: DVec2, material| {
        let d = (b - a).normalize();
        let normal = [-d.y as f32, d.x as f32, 0.];
        let first = shell.vertices.len() as u16;
        shell
            .vertices
            .extend([vertex(a, normal, material), vertex(b, normal, material)]);
        shell.edges.push([first, first + 1]);
    };
    face(left, roof[0], material::CONCRETE);
    for w in roof.windows(2) {
        face(w[0], w[1], roof_material);
    }
    face(*roof.last().unwrap(), right_base, material::CONCRETE);
    let mut sweep = |template, rings, reach: f64| {
        let index = model.templates.len() as u16;
        model.templates.push(template);
        model.sweeps.push(Sweep {
            template: index,
            reach: reach as f32,
            rings,
        });
    };
    sweep(
        shell,
        ends.map(ring).to_vec(),
        ends[0].distance(ends[1]) / 2.,
    );
    // Each cap is a vertical strip from ground to the sampled roof.
    for (i, end) in ends.into_iter().enumerate() {
        let normal = [0., 0., if i == 0 { -1. } else { 1. }];
        let vertices = roof
            .iter()
            .map(|&p| vertex(p, normal, material::CONCRETE))
            .collect();
        let edges = (0..roof.len() as u16 - 1)
            .map(|k| if i == 0 { [k, k + 1] } else { [k + 1, k] })
            .collect();
        let top = ring(end);
        let mut bottom = top.clone();
        bottom.half[1] = 0.;
        sweep(Template { vertices, edges }, vec![bottom, top], 0.);
    }
}

/// Weathered dark roofing felt or membrane, surface table row 59.
pub const DARK_MEMBRANE: u8 = 59;

/// HAER CA-335 pp. 16–18: the upper membrane covers the crown
/// above the change from the nearly straight metal sides to the roof.
/// Locate that shoulder on each side from the measured section.
pub fn clad(template: &mut Template, roof: &[DVec2]) {
    let width = roof.iter().map(|p| p.x.abs()).fold(0., f64::max);
    let shoulder = |sign: f64| {
        roof.windows(3)
            .filter(|w| w[1].x * sign > 0.)
            .max_by(|a, b| {
                let bend = |w: &[DVec2]| (w[1] - w[0]).angle_to(w[2] - w[1]).abs();
                bend(a).total_cmp(&bend(b))
            })
            .map(|w| w[1].x / width)
            .unwrap_or(sign)
    };
    let crown = shoulder(-1.)..shoulder(1.);
    for pair in template.vertices.chunks_exact_mut(2) {
        let middle = f64::from((pair[0].u + pair[1].u) / 2.);
        if crown.contains(&middle) {
            for v in pair {
                v.material = DARK_MEMBRANE;
            }
        }
    }
}

/// Scale the reference roof section to each measured station. Keep only
/// stations whose width, crown or centre deviates from the chord by the level tolerance.
pub fn loft(model: &mut Model, first: usize, plan: Plan, stations: &[[f64; 5]]) {
    let reference = model.sweeps[first].rings[0].clone();
    let mut rings = Vec::new();
    for &[x, y, base, width, rise] in stations {
        let mut r = reference.clone();
        r.anchor = (plan.position(glam::DVec3::new(x, y, base)) - model.origin).as_vec3();
        r.half = [width as f32, reference.half[1] * rise as f32];
        r.along = (r.anchor - reference.anchor).length();
        rings.push(r);
    }
    let mut keep = vec![0, rings.len() - 1];
    let mut j = 0;
    while j + 1 < keep.len() {
        let (a, b) = (keep[j], keep[j + 1]);
        let worst = (a + 1..b)
            .map(|k| {
                let t = (rings[k].along - rings[a].along) / (rings[b].along - rings[a].along);
                let mut e = rings[k]
                    .anchor
                    .distance(rings[a].anchor.lerp(rings[b].anchor, t));
                for h in 0..2 {
                    e = e.max(
                        (rings[k].half[h]
                            - (rings[a].half[h] + t * (rings[b].half[h] - rings[a].half[h])))
                            .abs(),
                    );
                }
                (k, e)
            })
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((k, _)) = worst.filter(|w| w.1 > model.tolerance) {
            keep.insert(j + 1, k);
        } else {
            j += 1;
        }
    }
    for (cap, r) in [first + 1, first + 2]
        .into_iter()
        .zip([&rings[0], rings.last().unwrap()])
    {
        let mut bottom = r.clone();
        bottom.half[1] = 0.;
        model.sweeps[cap].rings = vec![bottom, r.clone()];
    }
    model.sweeps[first].rings = keep.into_iter().map(|k| rings[k].clone()).collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normals_face_out_on_the_vault_and_both_end_walls() {
        // An orthonormal plan makes the round-trip independent of a site.
        let plan = Plan {
            origin: [0.; 3],
            east: [1., 0., 0.],
            north: [0., 1., 0.],
            up: [0., 0., 1.],
        };
        let mut model = Model {
            origin: plan.origin(),
            tolerance: 0.5,
            lines: vec![],
            templates: vec![],
            sweeps: vec![],
        };
        let roof = [[-5., 2.], [-2., 4.], [0., 5.], [2., 4.], [5., 2.]].map(DVec2::from_array);
        vault(
            &mut model,
            plan,
            [DVec2::ZERO, 10. * DVec2::Y],
            0.,
            &roof,
            material::ROOFING,
        );
        let mesh = Model::decode(&model.encode()).unwrap().mesh();
        for tri in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| &mesh.vertices[i as usize]);
            let facing = (b.position - a.position)
                .cross(c.position - a.position)
                .normalize();
            assert!(facing.dot(a.normal) > 0.99);
        }
    }
}
