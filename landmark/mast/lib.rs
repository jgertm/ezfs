//! Builds the marked legs and bracing of a surveyed triangular mast.
mod tripod;
pub use tripod::Tripod;
use glam::DVec3;
use landmark_format::{
    index,
    mesh::{Model, Ring, Sweep, Template, TemplateVertex, material},
};
use mast_description::Array;

const ORANGE_PAINT: u8 = 55;
const WHITE_PAINT: u8 = 56;

fn section(material: u8) -> Template {
    let vertices = (0..4)
        .map(|i| {
            let (v, u) = (i as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
            TemplateVertex { u, v, normal: [u, v, 0.0], material, light: 1.0, across: 0.0 }
        })
        .collect();
    Template { vertices, edges: vec![[1, 0], [2, 1], [3, 2], [0, 3]] }
}

fn member(origin: DVec3, a: DVec3, b: DVec3, radius: f64, paint: u16) -> Sweep {
    let d = b - a;
    let axis = d.normalize();
    let right = axis.any_orthonormal_vector();
    let up = right.cross(axis);
    let rings = [a, b].map(|p| Ring {
        anchor: (p - origin).as_vec3(),
        right: right.as_vec3(),
        up: up.as_vec3(),
        half: [radius as f32; 2],
        along: (p - a).length() as f32,
        light: 1.0,
        shape: vec![],
        sky: vec![],
    });
    Sweep { template: paint, reach: (d.length() / 2.0) as f32, rings: rings.into() }
}

pub fn model(array: &Array, tolerance: f64) -> Model {
    let mut pedestal_top = section(material::CONCRETE);
    for vertex in &mut pedestal_top.vertices {
        vertex.normal = [0.0, 0.0, 1.0];
    }
    let mut model = Model {
        origin: array.plan.origin(),
        tolerance: tolerance as f32,
        lines: vec![],
        templates: vec![section(ORANGE_PAINT), section(WHITE_PAINT), section(material::CONCRETE), pedestal_top],
        sweeps: vec![],
    };
    for mast in &array.masts {
        let height = mast.top - mast.foot;
        for leg in mast.legs(mast.foot) {
            let base = leg.truncate().extend(mast.ground);
            // A pedestal under each leg, as in the site photographs.
            // Its diameter is unresolved; take its measured height.
            let side = member(model.origin, array.plan.position(base), array.plan.position(leg), (mast.foot - mast.ground) / 2.0, 2);
            let rim = side.rings[1].clone();
            let centre = Ring { half: [0.0; 2], ..rim.clone() };
            let top = Sweep { template: 3, reach: side.reach, rings: vec![rim, centre] };
            model.sweeps.extend([side, top]);
        }
        let width = mast.legs(mast.foot)[0].distance(mast.legs(mast.foot)[1]);
        // Seven equal, alternating bands, with orange at both ends:
        // FAA AC 70/7460-1N ch. 3. The lidar resolves the taper but not
        // the sections of the steel; use a regular lattice in each band.
        let panels = ((height / 7.0) / width).ceil() as usize;
        for band in 0..7 {
            let start = mast.foot + height * band as f64 / 7.0;
            let end = mast.foot + height * (band + 1) as f64 / 7.0;
            let paint = (band % 2) as u16;
            let at = |z| mast.legs(z).map(|p| array.plan.position(p));
            let first = at(start);
            let last = at(end);
            let chord_radius = width / 50.0;
            for i in 0..3 {
                if chord_radius * 2.0 > index::left_out(tolerance) {
                    model.sweeps.push(member(model.origin, first[i], last[i], chord_radius, paint));
                }
            }
            let web_radius = chord_radius / 2.0;
            if web_radius * 2.0 <= index::left_out(tolerance) {
                continue;
            }
            for n in 0..panels {
                let lower = at(start + (end - start) * n as f64 / panels as f64);
                let upper = at(start + (end - start) * (n + 1) as f64 / panels as f64);
                for i in 0..3 {
                    let j = (i + 1) % 3;
                    model.sweeps.push(member(model.origin, lower[i], upper[j], web_radius, paint));
                    model.sweeps.push(member(model.origin, lower[j], upper[i], web_radius, paint));
                    model.sweeps.push(member(model.origin, lower[i], lower[j], web_radius, paint));
                }
            }
        }
    }
    model
}
