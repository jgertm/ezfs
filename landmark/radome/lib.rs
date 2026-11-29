//! Exterior of a spherical radome on a cylindrical pedestal, in metres.
//! The shell height is measured from its mounting ring to its apex. Its
//! diameter is that of the parent sphere. These two dimensions determine
//! the mounting ring; the pedestal runs from the ground to that ring.
use glam::DVec3;
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex, material},
    plan::Plan,
};

#[derive(Clone, Copy, serde::Deserialize)]
pub struct Dimensions {
    pub diameter: f64,
    pub shell_height: f64,
    pub pedestal_height: f64,
}

type Face = [DVec3; 3];

/// Split every face equally to keep the seams shared. Midpoints are on
/// the great circle joining the vertices. The distance from the sphere
/// to the plane of a face bounds its maximum inward departure.
fn geodesic_faces(radius: f64, tolerance: f64) -> Result<Vec<Face>, String> {
    let equator = [DVec3::X, DVec3::Y, DVec3::NEG_X, DVec3::NEG_Y, DVec3::X];
    let mut faces: Vec<_> = equator
        .windows(2)
        .flat_map(|w| [[w[0], w[1], DVec3::Z], [w[1], w[0], DVec3::NEG_Z]])
        .collect();
    while faces
        .iter()
        .any(|&[a, b, c]| radius * (1. - (b - a).cross(c - a).normalize().dot(a)) > tolerance)
    {
        // Each subdivision would quadruple the build-time allocation. Bound
        // it before allocating the next set of facets.
        if faces.len() >= 131_072 {
            return Err("requested tolerance needs more than 131072 radome facets".into());
        }
        faces = faces
            .into_iter()
            .flat_map(|[a, b, c]| {
                let ab = (a + b).normalize();
                let bc = (b + c).normalize();
                let ca = (c + a).normalize();
                [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]
            })
            .collect();
    }
    Ok(faces)
}

/// Intersect one spherical triangle with the mounting plane. Where an
/// edge crosses it, put the intersection on the exact mounting circle.
fn above(face: Face, cut: f64) -> Vec<DVec3> {
    let mut points = Vec::with_capacity(4);
    for (a, b) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
        if a.z >= cut {
            points.push(a);
        }
        if a.z.min(b.z) < cut && cut < a.z.max(b.z) {
            let p = a.lerp(b, (cut - a.z) / (b.z - a.z));
            points.push((p.truncate().normalize() * (1. - cut * cut).sqrt()).extend(cut));
        }
    }
    points
}

pub const SHELL: u8 = 67; // Pale composite shell, surface table row 67.

fn section(material: u8) -> Template {
    Template {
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
    }
}

/// A pair of opposed edges is a quad. Bringing the second to a point
/// makes one triangle; LMK1 omits the collapsed triangle.
// A facet belongs to the solid shell. Its projected size is the shell's,
// so subpixel widening must not pull adjacent triangle edges apart.
fn panel(model: &mut Model, radius: f64, template: u16, lower: [DVec3; 2], upper: [DVec3; 2]) {
    let edge = lower[1] - lower[0];
    let right = edge.normalize().as_vec3();
    let normal = edge.cross(upper[1] - lower[0]).normalize().as_vec3();
    let ring = |ends: [DVec3; 2]| {
        let centre = (ends[0] + ends[1]) * 0.5;
        let half_edge = ends[0].distance(ends[1]) * 0.5;
        let fraction = (half_edge / radius) as f32;
        Ring {
            anchor: centre.as_vec3(),
            right,
            up: normal,
            half: if half_edge == 0. {
                [0., 0.]
            } else {
                [radius as f32; 2]
            },
            along: 0.,
            light: 1.,
            shape: vec![[-fraction, 0.], [fraction, 0.]],
            sky: vec![],
        }
    };
    model.sweeps.push(Sweep {
        template,
        reach: 0.,
        rings: vec![ring(lower), ring(upper)],
    });
}

/// Build at a ground point in the plan's local east, north and up frame.
/// The origin and placement come from the caller's survey.
pub fn model(plan: Plan, ground: DVec3, d: Dimensions, tolerance: f64) -> Result<Model, String> {
    if ![d.diameter, d.shell_height, d.pedestal_height, tolerance]
        .iter()
        .all(|v| v.is_finite())
        || !ground.is_finite()
        || tolerance <= 0.
        || d.shell_height <= 0.
        || d.shell_height >= d.diameter
        || d.pedestal_height < 0.
    {
        return Err("a radome needs a positive diameter, shell height below the diameter, nonnegative pedestal height and positive tolerance".into());
    }
    let radius = d.diameter * 0.5;
    let cut = 1. - d.shell_height / radius;
    let base = plan.position(ground);
    let up = plan.up();
    let world = |p: DVec3| {
        plan.east() * (p.x * radius)
            + plan.north() * (p.y * radius)
            + up * ((p.z - cut) * radius + d.pedestal_height)
    };
    let mut model = Model {
        origin: base,
        tolerance: tolerance as f32,
        lines: vec![],
        templates: vec![
            section(SHELL),
            section(material::CONCRETE),
        ],
        sweeps: vec![],
    };
    for face in geodesic_faces(radius, tolerance)? {
        let outline = above(face, cut);
        if outline.len() < 3 {
            continue;
        }
        let a = world(outline[0]);
        for pair in outline[1..].windows(2) {
            let c = world(pair[1]);
            panel(&mut model, radius, 0, [a, world(pair[0])], [c, c]);
        }
        if d.pedestal_height > 0. {
            for (&a, &b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
                if a.z == cut && b.z == cut {
                    let rim = [world(a), world(b)];
                    panel(
                        &mut model,
                        radius,
                        1,
                        rim.map(|p| p - up * d.pedestal_height),
                        rim,
                    );
                }
            }
        }
    }
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexed_levels_match_the_published_exterior() {
        // Government of Canada W8485-226456/A, Annex B, exterior dimensions
        // of the S57-73 HighWind or equivalent. The pedestal in this
        // fixture is synthetic. Its height is independent of the shell.
        // https://buyandsell.gc.ca/cds/public/2022/01/18/0afb1f5e22b745f4a0dd9184055b72d8/radome_buy_sell_fr.pdf#page=30
        let d = Dimensions {
            diameter: 56.5 * 0.3048,
            shell_height: 41.246 * 0.3048,
            pedestal_height: 8.,
        };
        let radius = d.diameter / 2.;
        let centre_z = d.pedestal_height + d.shell_height - radius;
        let mut previous = usize::MAX;
        let index: landmark_format::index::Entry = serde_json::from_slice(
            &std::fs::read("landmark/radome/example_levels.landmark.json").unwrap(),
        )
        .unwrap();
        assert_eq!(index.levels.len(), 4);
        for level in &index.levels {
            let file = std::fs::read(&level.path).unwrap();
            assert_eq!(level.bytes, file.len() as u64);
            assert_eq!(level.digest, landmark_format::index::digest(&file));
            let decoded = Model::decode(&file).unwrap().mesh();
            assert_eq!(level.triangles, (decoded.indices.len() / 3) as u64);
            assert_eq!(decoded.origin.to_array(), [0., 0., 6356752.314245179]);
            eprintln!(
                "tolerance {} m, {} triangles, {} bytes",
                level.tolerance, level.triangles, level.bytes
            );
            assert!(decoded.indices.len() < previous);
            previous = decoded.indices.len();
            let mut bounds = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
            for tri in decoded.indices.chunks_exact(3) {
                let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| &decoded.vertices[i as usize]);
                let face = (b.position - a.position)
                    .cross(c.position - a.position)
                    .normalize();
                assert!(face.dot(a.normal) > 0.99);
                for v in [a, b, c] {
                    let p = v.position.as_dvec3();
                    bounds = (bounds.0.min(p), bounds.1.max(p));
                    if v.material == SHELL {
                        assert!(((p - DVec3::Z * centre_z).length() - radius).abs() < 0.003);
                        assert!(v.normal.as_dvec3().dot(p - DVec3::Z * centre_z) > 0.);
                    } else {
                        // Annex B independently specifies a 50.167 ft mounting ring.
                        assert!((2. * p.truncate().length() - 50.167 * 0.3048).abs() < 0.015);
                        assert!(v.normal.as_dvec3().truncate().dot(p.truncate()) > 0.);
                    }
                }
            }
            assert!(bounds.0.z.abs() < 0.001);
            assert!((bounds.1.z - d.pedestal_height - d.shell_height).abs() < 0.001);
            assert!((bounds.1.x - bounds.0.x - d.diameter).abs() < 0.001);
        }
    }
}
