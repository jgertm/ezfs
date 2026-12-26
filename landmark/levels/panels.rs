//! Shapes of flat panels, for a building described by the corners of its
//! faces.
use glam::DVec3;
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex},
    plan::Plan,
};

/// The map from a building's own axes to offsets in the world: `x` and `y`
/// are the plan's east and north turned anticlockwise, `z` is up.
pub fn turned(plan: Plan, degrees: f64) -> impl Fn([f64; 3]) -> DVec3 {
    let (sn, cs) = degrees.to_radians().sin_cos();
    move |p| {
        plan.east() * (p[0] * cs - p[1] * sn)
            + plan.north() * (p[0] * sn + p[1] * cs)
            + plan.up() * p[2]
    }
}

/// Add a flat panel, its corners anticlockwise from outside. The last two
/// may be one point, for a triangle. `reach` is more than half the length
/// of any edge: the panel is stored in parts of it.
pub fn panel(model: &mut Model, [a, b, c, d]: [DVec3; 4], reach: f64, material: u8) {
    let right = (b - a).normalize();
    let normal = (b - a).cross(c - a).normalize();
    let template = model.templates.len() as u16;
    model.templates.push(Template {
        vertices: [-1., 1.]
            .map(|u| TemplateVertex {
                u,
                v: 0.,
                normal: [0., 1., 0.],
                material,
                light: 1.,
                across: 0.,
            })
            .to_vec(),
        edges: vec![[0, 1]],
    });
    let ring = |p: DVec3, q: DVec3| {
        let half = p.distance(q) / (2. * reach);
        Ring {
            anchor: ((p + q) * 0.5).as_vec3(),
            right: (q - p).try_normalize().unwrap_or(right).as_vec3(),
            up: normal.as_vec3(),
            half: [reach as f32; 2],
            along: 0.,
            light: 1.,
            shape: vec![[-half as f32, 0.], [half as f32, 0.]],
            sky: vec![],
        }
    };
    model.sweeps.push(Sweep {
        template,
        reach: reach as f32,
        rings: vec![ring(a, b), ring(d, c)],
    });
}

/// The six faces of an upright box, each given to `face` with a finish.
pub fn cuboid(face: &mut impl FnMut([[f64; 3]; 4], u8), lo: [f64; 3], hi: [f64; 3], material: u8) {
    let [x, y, z] = lo;
    let [a, b, c] = hi;
    for corners in [
        [[x, y, z], [a, y, z], [a, y, c], [x, y, c]],
        [[a, b, z], [x, b, z], [x, b, c], [a, b, c]],
        [[x, b, z], [x, y, z], [x, y, c], [x, b, c]],
        [[a, y, z], [a, b, z], [a, b, c], [a, y, c]],
        [[x, y, c], [a, y, c], [a, b, c], [x, b, c]],
        [[x, b, z], [a, b, z], [a, y, z], [x, y, z]],
    ] {
        face(corners, material);
    }
}
