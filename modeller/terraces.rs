//! Horizontal courses bounded by a surveyed outline. The same simplification
//! tolerance controls walls and roof, so their vertices continue to meet.
use building::shape;
use glam::{DVec2, DVec3};
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex},
    plan::Plan,
};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Course {
    pub outline: Vec<[f64; 2]>,
    pub bottom: f64,
    pub top: f64,
    pub material: u8,
    /// Grounded building: draw its exposed roof separately and omit its buried underside.
    pub roof_material: Option<u8>,
    /// Inclusive vertex ranges and fitted circle centres from the survey.
    #[serde(default)]
    pub arcs: Vec<(usize, usize, DVec2)>,
    /// An arcade pier retains its section until the opening closes.
    pub opening: Option<f64>,
    /// Storeys, nominal bay width in metres, optional exact bays across a face.
    pub window_grid: Option<[f64; 3]>,
}

pub fn add(m: &mut Model, plan: Plan, course: &Course) -> Result<(), String> {
    prism(m, course, |p, z| plan.position(p.extend(z)) - plan.origin())
}

fn prism(
    m: &mut Model,
    course: &Course,
    point: impl Fn(DVec2, f64) -> DVec3,
) -> Result<(), String> {
    if course.opening.is_some_and(|w| w <= m.tolerance as f64) {
        return Ok(());
    }
    let tolerance = if course.opening.is_some() {
        0.
    } else {
        m.tolerance as f64
    };
    let mut curved = Vec::new();
    let mut radial_normals = std::collections::BTreeMap::new();
    let key = |xy: DVec2| xy.to_array().map(f64::to_bits);
    let mut next = 0;
    for &(start, end, centre) in &course.arcs {
        if start < next || start >= end || end >= course.outline.len() {
            return Err("invalid circular footprint section".into());
        }
        curved.extend_from_slice(&course.outline[next..start]);
        let radial = |i: usize| DVec2::from_array(course.outline[i]) - centre;
        let sweep: f64 = (start..end)
            .map(|i| radial(i).angle_to(radial(i + 1)))
            .sum();
        let radius =
            (start..=end).map(|i| radial(i).length()).sum::<f64>() / (end - start + 1) as f64;
        // Divide the deviation budget between chord sag and outline simplification.
        let step = 2. * (1. - (0.5 * tolerance / radius).min(1.)).acos();
        let segments = (sweep.abs() / step).ceil().max(1.) as usize;
        for i in 0..segments {
            let angle = radial(start).to_angle() + sweep * i as f64 / segments as f64;
            let radial = DVec2::from_angle(angle);
            let xy = centre + radial * radius;
            radial_normals.insert(key(xy), (start, radial));
            curved.push(xy.to_array());
        }
        radial_normals.insert(
            key(DVec2::from_array(course.outline[end])),
            (start, radial(end).normalize()),
        );
        next = end;
    }
    let (plan, limit) = if course.arcs.is_empty() {
        (&course.outline, tolerance)
    } else {
        curved.extend_from_slice(&course.outline[next..]);
        (&curved, 0.5 * tolerance)
    };
    let Some(mut outline) = shape::simplify(plan, limit) else {
        return Ok(());
    };
    if shape::signed_area2(&outline) < 0. {
        outline.reverse();
    }
    let xy: Vec<_> = outline.iter().copied().map(DVec2::from_array).collect();
    let tris = shape::triangulate(&[outline])?;
    let template = m.templates.len() as u16;
    m.templates.push(Template {
        vertices: [-1., 1.]
            .map(|u| TemplateVertex {
                u,
                v: 0.,
                normal: [0., 1., 0.],
                material: course.material,
                light: 1.,
                across: 0.,
            })
            .to_vec(),
        edges: vec![[0, 1]],
    });

    let roof_template = if let Some(material) = course.roof_material {
        let mut roof = m.templates[template as usize].clone();
        for v in &mut roof.vertices {
            v.material = material;
        }
        m.templates.push(roof);
        (m.templates.len() - 1) as u16
    } else {
        template
    };

    let mut perimeter_bays = 0.;
    let mut face =
        |a: DVec3, b: DVec3, c: DVec3, d: DVec3, wall: bool, ends: Option<[DVec3; 2]>| {
            let edge = b - a;
            let Some(right) = edge.try_normalize() else {
                return;
            };
            let Some(n) = edge.cross(c + d - a - b).try_normalize() else {
                return;
            };
            let radius = edge.length() / 2.;
            let template = if wall { template } else { roof_template };
            let grid = course.window_grid.filter(|_| wall);
            let template = if let Some([_, pitch, fixed]) = grid {
                let bays = if fixed > 0. {
                    fixed
                } else {
                    (edge.length() / pitch).round().max(1.)
                };
                let mut side = m.templates[template as usize].clone();
                if !course.arcs.is_empty() {
                    side.vertices[0].across = perimeter_bays as f32;
                    perimeter_bays += bays;
                    side.vertices[1].across = perimeter_bays as f32;
                } else {
                    side.vertices[1].across = bays as f32;
                }
                if let Some(normals) = ends {
                    for (v, normal) in side.vertices.iter_mut().zip(normals) {
                        let normal = if normal.dot(n) < 0. { -normal } else { normal };
                        v.normal = [normal.dot(right) as f32, normal.dot(n) as f32, 0.];
                    }
                }
                m.templates.push(side);
                (m.templates.len() - 1) as u16
            } else {
                template
            };
            let ring = |p: DVec3, q: DVec3, along| {
                let k = (p.distance(q) / (2. * radius)) as f32;
                Ring {
                    anchor: ((p + q) / 2.).as_vec3(),
                    right: (q - p).try_normalize().unwrap_or(right).as_vec3(),
                    up: n.as_vec3(),
                    half: if course.roof_material.is_some() && p == q {
                        [0.; 2]
                    } else {
                        [radius as f32; 2]
                    },
                    along,
                    light: 1.,
                    shape: vec![[-k, 0.], [k, 0.]],
                    sky: vec![],
                }
            };
            m.sweeps.push(Sweep {
                template,
                // Half the distance between the rings along the sweep axis.
                // At a grazing view the width alone would fade a tall facade.
                // Capped prisms need the same extent as grounded buildings:
                // otherwise their tall walls fade as short strips in `widened`.
                reach: (0.25 * (c + d - a - b).dot(n.cross(right))).abs() as f32,
                rings: vec![ring(a, b, 0.), ring(c, d, grid.map_or(0., |g| g[0] as f32))],
            });
        };
    for i in 0..xy.len() {
        let (a, b) = (xy[i], xy[(i + 1) % xy.len()]);
        let normals = radial_normals
            .get(&key(a))
            .zip(radial_normals.get(&key(b)))
            .filter(|(u, v)| u.0 == v.0)
            .map(|(u, v)| [u.1, v.1].map(|d| (point(d, 0.) - point(DVec2::ZERO, 0.)).normalize()));
        face(
            point(a, course.bottom),
            point(b, course.bottom),
            point(a, course.top),
            point(b, course.top),
            true,
            normals,
        );
    }
    for t in tris.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| xy[i as usize]);
        face(
            point(a, course.top),
            point(b, course.top),
            point(c, course.top),
            point(c, course.top),
            false,
            None,
        );
        if course.roof_material.is_none() {
            face(
                point(b, course.bottom),
                point(a, course.bottom),
                point(c, course.bottom),
                point(c, course.bottom),
                false,
                None,
            );
        }
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct Arch {
    from: DVec2,
    to: DVec2,
    width: f64,
    clear: f64,
    max_tolerance: Option<f64>,
    crown: f64,
    spring: f64,
    material: Option<u8>,
}

/// A semicircular clear opening springing between two measured pier stations.
pub fn arch(m: &mut Model, plan: Plan, a: &Arch) -> Result<(), String> {
    if a.max_tolerance.is_some_and(|cut| m.tolerance as f64 >= cut) {
        return Ok(());
    }
    let axis = (a.to - a.from).normalize();
    let midpoint = (a.to + a.from) / 2.;
    let span = a.from.distance(a.to) / 2.;
    let r = a.clear / 2.;
    let n = (std::f64::consts::PI / (1. - (m.tolerance as f64 / r).min(1.)).acos())
        .ceil()
        .max(4.) as usize;
    let mut outline = vec![[-span, a.spring], [-r, a.spring]];
    for i in 1..n {
        let t = std::f64::consts::PI * i as f64 / n as f64;
        outline.push([-r * t.cos(), a.spring + r * t.sin()]);
    }
    outline.extend([
        [r, a.spring],
        [span, a.spring],
        [span, a.crown],
        [-span, a.crown],
    ]);
    // The polygon needs a positive thickness even at the crown of the opening.
    let course = Course {
        outline,
        bottom: -a.width / 2.,
        top: a.width / 2.,
        window_grid: None,
        arcs: Vec::new(),
        roof_material: None,
        opening: a.material.map(|_| a.clear),
        material: a
            .material
            .unwrap_or(landmark_format::mesh::material::BUFF_STONE),
    };
    prism(m, &course, |uv, w| {
        plan.position((midpoint + axis * uv.x - axis.perp() * w).extend(uv.y)) - plan.origin()
    })
}

/// A circular shaft with a measured taper and regularly cut vertical flutes.
#[derive(Deserialize)]
pub struct Shaft {
    centre: DVec2,
    bottom: f64,
    top: f64,
    radii: [f64; 2],
    flutes: usize,
    amplitude: f64,
    phase: f64,
    material: u8,
}

pub fn shaft(m: &mut Model, plan: Plan, s: &Shaft) -> Result<(), String> {
    let radius = s.radii[0];
    let tol = m.tolerance as f64;
    let fluted = 2. * s.amplitude > tol;
    let n = if fluted {
        s.flutes * 6
    } else {
        (std::f64::consts::PI / (1. - (tol / radius).min(1.)).acos())
            .ceil()
            .max(8.) as usize
    };
    let outline = (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / n as f64 + s.phase;
            let r = if fluted {
                radius + s.amplitude * ((t - s.phase) * s.flutes as f64).cos()
            } else {
                radius
            };
            (DVec2::from_angle(t) * r).to_array()
        })
        .collect();
    let course = Course {
        outline,
        bottom: s.bottom,
        top: s.top,
        material: s.material,
        window_grid: None,
        arcs: Vec::new(),
        roof_material: None,
        opening: None,
    };
    prism(m, &course, |xy, z| {
        let t = (z - s.bottom) / (s.top - s.bottom);
        let r = radius + t * (s.radii[1] - radius);
        plan.position((s.centre + xy * r / radius).extend(z)) - plan.origin()
    })
}

/// Straight hall with the same measured roof section at both ends. End caps
/// and roof are generated together from the measured transverse section.
#[derive(Deserialize)]
pub struct Vault {
    #[serde(default)]
    skylight: bool,
    skylight_material: Option<u8>,
    start: DVec2,
    end: DVec2,
    profile: Vec<[f64; 2]>,
    bottom: f64,
    material: u8,
}
pub fn vault(m: &mut Model, plan: Plan, v: &Vault) -> Result<(), String> {
    let axis = (v.end - v.start).normalize();
    fn section(
        m: &mut Model,
        plan: Plan,
        v: &Vault,
        axis: DVec2,
        profile: &[[f64; 2]],
        material: u8,
    ) -> Result<(), String> {
        let mut outline = profile.to_vec();
        let bottom = v
            .bottom
            .min(profile.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min))
            - 0.01;
        outline.extend([
            [profile.last().unwrap()[0], bottom],
            [profile[0][0], bottom],
        ]);
        let slab = Course {
            outline,
            bottom: 0.,
            top: v.end.distance(v.start),
            material,
            window_grid: None,
            arcs: Vec::new(),
            roof_material: None,
            opening: None,
        };
        prism(m, &slab, |p, d| {
            plan.position((v.start + axis * d + axis.perp() * p.x).extend(p.y)) - plan.origin()
        })
    }
    if v.skylight {
        // The lidar section is sampled in twelve intervals across the wing;
        // its recessed centre pair straddles the continuous strip of glazing.
        let mid = v.profile.len() / 2;
        section(m, plan, v, axis, &v.profile[..=mid - 1], v.material)?;
        section(
            m,
            plan,
            v,
            axis,
            &v.profile[mid - 1..=mid + 1],
            v.skylight_material
                .unwrap_or(landmark_format::mesh::material::GLAZING),
        )?;
        section(m, plan, v, axis, &v.profile[mid + 1..], v.material)
    } else {
        section(m, plan, v, axis, &v.profile, v.material)
    }
}
