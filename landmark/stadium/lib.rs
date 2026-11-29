//! A seating bowl around a playing surface. Each radial survey section runs
//! from the foot of the first row to the outside of the stands and back down.
//! Changes in radius and elevation carry low outfield stands and open ends.
use building::shape;
use glam::{DVec2, DVec3};
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex, material},
    plan::Plan,
};
use serde::Deserialize;
use std::f64::consts::TAU;

#[derive(Deserialize)]
pub struct Survey {
    pub name: String,
    pub attribution: Vec<String>,
    pub plan: Plan,
    pub floor: f64,
    pub field_plane: f64,
    pub sport: String,
    pub seating: String,
    pub exterior: String,
    pub sections: Vec<Vec<[f64; 2]>>,
    pub field: Vec<DVec2>,
    pub fence: Vec<DVec2>,
    pub fence_height: Option<f64>,
    pub infield: Vec<Vec<DVec2>>,
    pub suite: Vec<DVec2>,
    pub suite_top: Option<f64>,
    pub banks: Vec<Bank>,
    pub screens: Vec<(Vec<DVec2>, f64, f64)>,
}

#[derive(Deserialize)]
pub struct Bank {
    outline: [DVec2; 4],
    bottom: f64,
    top: f64,
    supports: Vec<(DVec2, f64)>,
}

// Remove intermediate stations only when *all* corresponding points on a
// section agree with linear interpolation to tolerance. Apply around the
// bowl and across it to retain cliffs in the tiers at every distance.
fn stations(last: usize, tolerance: f64, error: impl Fn(usize, usize, usize) -> f64) -> Vec<usize> {
    let mut chosen = vec![false; last + 1];
    chosen[0] = true;
    chosen[last] = true;
    let mut work = vec![(0, last)];
    while let Some((a, b)) = work.pop() {
        let worst = (a + 1..b)
            .map(|i| (i, error(a, b, i)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, e)) = worst
            && e > tolerance
        {
            chosen[i] = true;
            work.extend([(a, i), (i, b)]);
        }
    }
    (0..=last).filter(|&i| chosen[i]).collect()
}

struct Builder {
    model: Model,
    plan: Plan,
}
impl Builder {
    // Two line segments of a ruled face, in the same direction. Coincident
    // ends make a single triangle. The first edge and the advance set winding.
    fn face(&mut self, p: [DVec3; 4], mat: u8) {
        let [a, b, c, d] = p.map(|p| self.plan.position(p) - self.plan.origin());
        let Some(right) = (b - a).try_normalize() else {
            return;
        };
        let Some(normal) = (b - a).cross(c + d - a - b).try_normalize() else {
            return;
        };
        let ring = |a: DVec3, b: DVec3| Ring {
            anchor: ((a + b) * 0.5).as_vec3(),
            right: (b - a).try_normalize().unwrap_or(right).as_vec3(),
            up: normal.as_vec3(),
            half: [(a.distance(b) * 0.5) as f32; 2],
            along: 0.,
            light: 1.,
            shape: vec![],
            sky: vec![],
        };
        let template = self
            .model
            .templates
            .iter()
            .position(|t| t.vertices[0].material == mat)
            .unwrap_or_else(|| {
                self.model.templates.push(Template {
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
                self.model.templates.len() - 1
            });
        self.model.sweeps.push(Sweep {
            template: template as u16,
            reach: 0.,
            rings: vec![ring(a, b), ring(c, d)],
        });
    }
    fn surface(
        &mut self,
        outer: &[DVec2],
        hole: Option<&[DVec2]>,
        z: f64,
        mat: u8,
    ) -> Result<(), String> {
        let rings = std::iter::once(outer)
            .chain(hole)
            .map(|p| p.iter().map(|x| x.to_array()).collect())
            .collect::<Vec<Vec<_>>>();
        let xy: Vec<_> = rings
            .iter()
            .flatten()
            .map(|&p| DVec2::from_array(p).extend(z))
            .collect();
        for t in shape::triangulate(&rings)?.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| xy[i as usize]);
            self.face([a, b, c, c], mat);
        }
        Ok(())
    }
    fn prism(
        &mut self,
        outline: &[DVec2],
        bottom: f64,
        top: f64,
        wall: u8,
        roof: u8,
    ) -> Result<(), String> {
        let mut p = outline.to_vec();
        if shape::signed_area2(&p.iter().map(|p| p.to_array()).collect::<Vec<_>>()) < 0. {
            p.reverse();
        }
        for (&a, &b) in p.iter().zip(p.iter().cycle().skip(1)) {
            self.face(
                [
                    a.extend(bottom),
                    b.extend(bottom),
                    a.extend(top),
                    b.extend(top),
                ],
                wall,
            );
        }
        self.surface(&p, None, top, roof)
    }
    fn football(&mut self, field: &[DVec2], z: f64, tolerance: f64) -> Result<(), String> {
        // The mapped rectangle sometimes includes a collinear node. Its
        // measured corners set the yard lines, independently of NFL length.
        let xy: Vec<_> = field.iter().map(|p| p.to_array()).collect();
        let corners = shape::simplify(&xy, 0.1).ok_or("missing playing field")?;
        if corners.len() != 4 {
            return Err("football field is not a mapped rectangle".into());
        }
        let mut p = corners
            .iter()
            .map(|&v| DVec2::from_array(v))
            .collect::<Vec<_>>();
        if shape::signed_area2(&corners) < 0. {
            p.reverse()
        }
        if p[0].distance(p[1]) > p[1].distance(p[2]) {
            p.rotate_left(1);
        }
        // The map traces the outside of the six-foot solid white border
        // (NFL Football Operations, Rule 1, section 1). Inset perpendicular
        // to the fitted sidelines and end lines for the actual playing area.
        let side = (p[1] - p[0]).normalize() * 1.8288;
        let along = (p[3] - p[0]).normalize() * 1.8288;
        let inside = [
            p[0] + side + along,
            p[1] - side + along,
            p[2] - side - along,
            p[3] + side - along,
        ];
        self.surface(&p, Some(&inside), z, material::AVIATION_WHITE)?;
        let p = inside;
        let length = p[1].distance(p[2]);
        // NFL Rule 1, section 1: the transverse white stripes are four inches.
        // Keep their surveyed pitch at the finest level, drop subpixel paint.
        let mut cuts = vec![(0., material::FILL)];
        if tolerance <= 0.5 {
            for i in 2..=22 {
                let f = i as f64 / 24.;
                cuts.extend([
                    (f - 0.0508 / length, material::AVIATION_WHITE),
                    (f + 0.0508 / length, material::FILL),
                ]);
            }
        }
        cuts.push((1., material::FILL));
        for w in cuts.windows(2) {
            let edge = |f: f64| [p[0].lerp(p[3], f).extend(z), p[1].lerp(p[2], f).extend(z)];
            let [a, b] = edge(w[0].0);
            let [c, d] = edge(w[1].0);
            self.face([a, b, c, d], w[0].1);
        }
        Ok(())
    }
}

pub fn model(s: &Survey, tol: f64) -> Result<Model, String> {
    let n = s.sections.len();
    let m = s.sections.first().map_or(0, Vec::len);
    if n < 4 || m < 4 || s.sections.iter().any(|r| r.len() != m) || tol <= 0. {
        return Err("incomplete stadium sections or invalid tolerance".into());
    }
    let xyz = |i: usize, j: usize| {
        let [r, mut z] = s.sections[i % n][j];
        if j < 2 {
            z = z.max(s.field_plane);
        }
        (DVec2::from_angle(TAU * (i % n) as f64 / n as f64) * r).extend(z)
    };
    let span = |a, b, i| (i - a) as f64 / (b - a) as f64;
    let bearings = stations(n, tol, |a, b, i| {
        (0..m)
            .map(|j| xyz(i, j).distance(xyz(a, j).lerp(xyz(b, j), span(a, b, i))))
            .fold(0., f64::max)
    });
    let rows = stations(m - 1, tol, |a, b, j| {
        bearings
            .iter()
            .map(|&i| xyz(i, j).distance(xyz(i, a).lerp(xyz(i, b), span(a, b, j))))
            .fold(0., f64::max)
    });
    let mut out = Builder {
        plan: s.plan,
        model: Model {
            origin: s.plan.origin(),
            tolerance: tol as f32,
            lines: vec![],
            sweeps: vec![],
            templates: vec![],
        },
    };
    let football = s.sport == "american_football";
    let seat = match s.seating.as_str() {
        "red" => material::RED_SEATING,
        "green" => material::GREEN_SEATING,
        _ => return Err(format!("unknown seating colour {}", s.seating)),
    };
    let wall = match s.exterior.as_str() {
        "brick" => material::TERRACOTTA,
        "concrete" => material::CONCRETE,
        _ => return Err(format!("unknown exterior {}", s.exterior)),
    };
    for pair in bearings.windows(2) {
        for row in rows.windows(2) {
            let [a, b, c, d] = [
                xyz(pair[0], row[0]),
                xyz(pair[0], row[1]),
                xyz(pair[1], row[0]),
                xyz(pair[1], row[1]),
            ];
            // Only faces ascending away from the playing surface carry seats.
            // A return over an outer concourse, or the back of the rake, is the
            // grandstand structure. Do not wrap seat colour around its facade.
            let rise = (b.z + d.z - a.z - c.z) * 0.5;
            let run = ((b - a).truncate().length() + (d - c).truncate().length()) * 0.5;
            let mat = if row[0] == 0 || row[1] == m - 1 {
                wall
            } else if rise <= 0.0 || rise > run {
                material::CONCRETE
            } else {
                seat
            };
            out.face([a, b, c, d], mat);
        }
    }
    let opening: Vec<_> = bearings[..bearings.len() - 1]
        .iter()
        .map(|&i| xyz(i, 0).truncate())
        .collect();
    // The coarsest field is one patch when even its narrower dimension
    // spans just a couple of tolerances. The survey's outer edge meets the
    // same first row used by the simplified stands.
    let field_extent = s.field.iter().copied().fold(
        (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(p), hi.max(p)),
    );
    let field_width = (field_extent.1 - field_extent.0).min_element();
    if tol * 4. >= field_width {
        out.surface(&opening, None, s.field_plane, material::FILL)?;
    } else {
        out.surface(
            &opening,
            Some(&s.field),
            s.field_plane,
            if football {
                material::FILL
            } else {
                material::GRAVEL
            },
        )?;
        if football {
            out.football(&s.field, s.field_plane, tol)?;
        } else {
            let mut ring = s.field.as_slice();
            let mut mat = material::FILL;
            for hole in &s.infield {
                out.surface(ring, Some(hole), s.field_plane, mat)?;
                ring = hole;
                mat = if mat == material::FILL {
                    material::TERRACOTTA
                } else {
                    material::FILL
                };
            }
            out.surface(ring, None, s.field_plane, mat)?;
        }
    }
    if let Some(top) = s.suite_top {
        out.prism(
            &s.suite,
            s.floor,
            top,
            material::UNLIT_GLAZING,
            material::FILL,
        )?;
    }
    for (outline, bottom, top) in &s.screens {
        out.prism(
            outline,
            *bottom,
            *top,
            material::ROOFING,
            material::GALVANIZED_STEEL,
        )?;
    }
    if let Some(h) = s.fence_height
        && h > tol
    {
        for pair in s.fence.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            out.face(
                [
                    a.extend(s.floor),
                    b.extend(s.floor),
                    a.extend(s.floor + h),
                    b.extend(s.floor + h),
                ],
                material::PAINTED_STEEL,
            );
        }
    }
    for bank in &s.banks {
        for (&a, &b) in bank.outline.iter().zip(bank.outline.iter().cycle().skip(1)) {
            out.face(
                [
                    a.extend(bank.bottom),
                    b.extend(bank.bottom),
                    a.extend(bank.top),
                    b.extend(bank.top),
                ],
                material::GALVANIZED_STEEL,
            );
        }
        out.surface(&bank.outline, None, bank.top, material::GALVANIZED_STEEL)?;
        // A post has the measured array's depth; its detailed lattice is
        // unresolved. Drop the supports once that width is below tolerance.
        let width = bank.outline[0].distance(bank.outline[3]);
        if width > tol {
            for &(centre, z) in &bank.supports {
                let u = (bank.outline[3] - bank.outline[0]) * 0.25;
                let p = [
                    centre - u - u.perp(),
                    centre + u - u.perp(),
                    centre + u + u.perp(),
                    centre - u + u.perp(),
                ];
                for (&a, &b) in p.iter().zip(p.iter().cycle().skip(1)) {
                    out.face(
                        [
                            a.extend(z),
                            b.extend(z),
                            a.extend(bank.bottom),
                            b.extend(bank.bottom),
                        ],
                        material::GALVANIZED_STEEL,
                    );
                }
            }
        }
    }
    Ok(out.model)
}
