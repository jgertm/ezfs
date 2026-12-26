//! A seating bowl around a playing surface. Each radial survey section runs
//! from the foot of the first row to the outside of the stands and back down.
//! Changes in radius and elevation carry low outfield stands and open ends.
mod shell;
mod soccer;
mod terraces;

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
    #[serde(flatten)]
    venue: Venue,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Venue {
    Covered { shell: shell::Shell },
    Terraces { terraces: terraces::Terraces },
    Open(Bowl),
}

#[derive(Deserialize)]
struct Bowl {
    pub floor: f64,
    pub field_plane: f64,
    pub sport: String,
    #[serde(default)]
    college_field: bool,
    soccer: Option<soccer::Soccer>,
    pub seating: String,
    pub exterior: String,
    pub bounds: Vec<[f64; 2]>,
    pub against_suite: Vec<bool>,
    pub stands: Vec<Stand>,
    pub field: Vec<DVec2>,
    pub fence: Vec<DVec2>,
    pub fence_height: Option<f64>,
    pub infield: Vec<Vec<DVec2>>,
    pub suite: Vec<DVec2>,
    pub suite_top: Option<f64>,
    pub banks: Vec<Bank>,
    pub screens: Vec<(Vec<DVec2>, f64, f64)>,
    /// What carries the screens where the map does not say, from the ground.
    screen_columns: Vec<Column>,
}

// Depths are metres perpendicular to the field-facing edge. One profile
// supplies every station on a side, including both ends of each tier.
#[derive(Deserialize)]
pub struct Stand {
    start: usize,
    stop: usize,
    bands: Vec<Band>,
    stations: Vec<Station>,
    exterior_top: f64,
}
#[derive(Deserialize)]
struct Station {
    radii: Vec<f64>,
    width: f64,
}
#[derive(Deserialize)]
struct Band {
    front: [f64; 2],
    back: [f64; 2],
    kind: Finish,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Finish {
    Seats,
    Concourse,
    Roof,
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

/// A column under a screen: its outline, its foot and its top.
type Column = (Vec<DVec2>, f64, f64);

struct Builder {
    model: Model,
    plan: Plan,
}
impl Builder {
    // Two line segments of a ruled face, in the same direction. Coincident
    // ends make a single triangle. The first edge and the advance set winding.
    fn face(&mut self, p: [DVec3; 4], mat: u8) {
        self.ruled_face(p, mat, 0., 0.);
    }
    // The roof and turf are continuous panels. A sweep's longitudinal
    // reach participates in projected coverage just as its width does.
    // Zero length would fade full-sized panels viewed across the sweep.
    fn panel(&mut self, p: [DVec3; 4], mat: u8) {
        self.skin(p, mat, [0.; 2]);
    }
    // The adjoining strips of a roof share the extent of their sector.
    // Their physical edge positions are written separately in each ring.
    fn skin(&mut self, p: [DVec3; 4], mat: u8, extent: [f64; 2]) {
        let [a, b, c, d] = p;
        let axis = (b - a).try_normalize().or_else(|| (d - c).try_normalize());
        let delta = (c + d - a - b) * 0.5;
        let reach = axis.map_or(0., |v| (delta - v * delta.dot(v)).length() * 0.5);
        self.ruled_face(p, mat, reach.max(extent[1]) as f32, extent[0]);
    }
    fn ruled_face(&mut self, p: [DVec3; 4], mat: u8, reach: f32, half_width: f64) {
        // A clipped band can end at a point on either bearing. Make the
        // non-degenerate edge the first ring so the last triangle survives.
        let [a, b, c, d] = p;
        let p = if a == b { [d, c, b, a] } else { p };
        let [a, b, c, d] = p.map(|p| self.plan.position(p) - self.plan.origin());
        let Some(right) = (b - a).try_normalize() else {
            return;
        };
        let Some(normal) = (b - a).cross(c + d - a - b).try_normalize() else {
            return;
        };
        let ring = |a: DVec3, b: DVec3| {
            let edge = a.distance(b) * 0.5;
            let extent = if edge == 0. { 0. } else { edge.max(half_width) };
            let fraction = if extent == 0. {
                0.
            } else {
                (edge / extent) as f32
            };
            Ring {
                anchor: ((a + b) * 0.5).as_vec3(),
                right: (b - a).try_normalize().unwrap_or(right).as_vec3(),
                up: normal.as_vec3(),
                half: [extent as f32; 2],
                along: 0.,
                light: 1.,
                shape: if half_width > 0. {
                    vec![[-fraction, 0.], [fraction, 0.]]
                } else {
                    vec![]
                },
                sky: vec![],
            }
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
            reach,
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
    // A column goes when it is thinner than the level can show.
    fn columns(&mut self, columns: &[Column], tol: f64) -> Result<(), String> {
        for (outline, bottom, top) in columns {
            if outline[0].distance(outline[1]) * 2. > tol {
                self.prism(outline, *bottom, *top, material::GALVANIZED_STEEL, material::GALVANIZED_STEEL)?;
            }
        }
        Ok(())
    }
    fn football(
        &mut self,
        field: &[DVec2],
        z: f64,
        tolerance: f64,
        college: bool,
    ) -> Result<(), String> {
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
        let inner = if college {
            // NCAA Rule 1-2, Appendix D: 120 by 53 1/3 yards including the
            // end zones. Mapped school fields include different safety margins.
            let centre = p.iter().sum::<DVec2>() * 0.25;
            let along = ((p[3] - p[0]) + (p[2] - p[1])).normalize() * (60. * 0.9144);
            let across = -along.normalize().perp() * (80. * 0.3048);
            let inner = [
                centre - along - across,
                centre - along + across,
                centre + along + across,
                centre + along - across,
            ];
            self.surface(&p, Some(&inner), z, material::FILL)?;
            inner
        } else {
            let side = (p[1] - p[0]).normalize() * 1.8288;
            let along = (p[3] - p[0]).normalize() * 1.8288;
            let inner = [
                p[0] + side + along,
                p[1] - side + along,
                p[2] - side - along,
                p[3] + side - along,
            ];
            self.surface(&p, Some(&inner), z, material::AVIATION_WHITE)?;
            inner
        };
        let p = inner;
        let length = p[1].distance(p[2]);
        // NFL Rule 1, section 1: the transverse white stripes are four inches.
        // Keep their surveyed pitch at the finest level, drop subpixel paint.
        let mut cuts = vec![(0., material::FILL)];
        if tolerance <= 0.5 || (college && tolerance <= 2.) {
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
            if college {
                self.skin(
                    [a, b, c, d],
                    w[0].1,
                    [p[0].distance(p[1]) * 0.5, length * 0.5],
                );
            } else {
                self.face([a, b, c, d], w[0].1);
            }
        }
        Ok(())
    }
}

impl Stand {
    fn section(&self, s: &Bowl, bearing: usize, seat: u8, wall: u8) -> Vec<(DVec3, Option<u8>)> {
        let i = bearing % s.bounds.len();
        let st = &self.stations[bearing - self.start];
        let [foot, outside] = s.bounds[i];
        let dir = DVec2::from_angle(TAU * i as f64 / s.bounds.len() as f64);
        let width = st.width;
        let mut line = vec![((dir * foot).extend(s.field_plane), Some(wall))];
        for (j, band) in self.bands.iter().enumerate() {
            let mat = match band.kind {
                Finish::Seats => seat,
                Finish::Roof => material::ROOFING,
                Finish::Concourse => material::CONCRETE,
            };
            let roof = matches!(band.kind, Finish::Roof);
            if band.front[0] >= width {
                let last = line.last().unwrap().0;
                line.extend([(last, None), (last, Some(mat))]);
                if roof {
                    line.extend([(last, None); 2]);
                }
                continue;
            }
            let front = (dir * st.radii[j]).extend(band.front[1]);
            let [x, z] = band.back;
            let fraction = ((width - band.front[0]) / (x - band.front[0])).min(1.);
            let back = (dir * st.radii[j + 1]).extend(band.front[1] + fraction * (z - band.front[1]));
            if roof {
                // Behind the last row are a floor and the inner face of the
                // rear wall, up to the underside of the roof.
                let floor = back.truncate().extend(line.last().unwrap().0.z);
                line.extend([(floor, Some(material::CONCRETE)), (back, Some(material::CONCRETE))]);
            }
            line.push((front, Some(if roof { mat } else { material::CONCRETE })));
            line.push((back, Some(mat)));
        }
        let rear = line.last().unwrap().0;
        let top = if s.against_suite[i] {
            rear.z
        } else {
            self.exterior_top
        };
        line.push((rear.truncate().extend(top), Some(wall)));
        line.push(((dir * outside).extend(top), Some(material::CONCRETE)));
        line.push((
            (dir * outside).extend(s.floor),
            (!s.against_suite[i]).then_some(wall),
        ));
        line
    }
}

// At the end of a stand, close the difference of the two profiles. Shared
// internal walls would otherwise put two surfaces in the same depth plane.
fn close_step(
    out: &mut Builder,
    left: &[(DVec3, Option<u8>)],
    right: &[(DVec3, Option<u8>)],
    wall: u8,
) {
    let spans = |p: &[(DVec3, Option<u8>)]| {
        p.windows(2)
            .filter_map(|w| {
                let (a, b) = (w[0].0, w[1].0);
                let (r, t) = (a.truncate().length(), b.truncate().length());
                (t - r > 1e-6).then_some((r, t, a, b))
            })
            .collect::<Vec<_>>()
    };
    let other = spans(right);
    for (r, t, a, b) in spans(left) {
        for &(u, v, c, d) in &other {
            let (lo, hi) = (r.max(u), t.min(v));
            if hi <= lo {
                continue;
            }
            let points = |x| [a.lerp(b, (x - r) / (t - r)), c.lerp(d, (x - u) / (v - u))];
            let start = points(lo);
            let end = points(hi);
            let z0 = start[0].z - start[1].z;
            let z1 = end[0].z - end[1].z;
            let face = |out: &mut Builder, [a, b]: [DVec3; 2], [c, d]: [DVec3; 2]| {
                out.face([a, c, b, d], wall);
            };
            if z0 * z1 < 0. {
                let mid = points(lo + (hi - lo) * z0 / (z0 - z1));
                face(out, start, mid);
                face(out, mid, end);
            } else {
                face(out, start, end);
            }
        }
    }
}

// Keep matching cross-section edges on all bearings. At distant levels a
// short fascia can disappear into its seating tier; its colour then comes
// from the face spanning most of the merged section on this side.
fn reduce_rows(sections: &mut [Vec<(DVec3, Option<u8>)>], tol: f64) {
    let last = sections[0].len() - 1;
    let rows = stations(last, tol, |a, b, i| {
        sections
            .iter()
            .map(|s| {
                let [start, end, p] = [s[a].0, s[b].0, s[i].0];
                let line = end - start;
                let t = if line.length_squared() > 0. {
                    ((p - start).dot(line) / line.length_squared()).clamp(0., 1.)
                } else {
                    0.
                };
                p.distance(start + t * line)
            })
            .fold(0., f64::max)
    });
    let colours: Vec<_> = rows
        .windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            (a + 1..=b)
                .max_by(|&i, &j| {
                    let weight = |i: usize| {
                        sections
                            .iter()
                            .map(|s| s[i].0.distance(s[i - 1].0))
                            .sum::<f64>()
                    };
                    weight(i).total_cmp(&weight(j))
                })
                .unwrap()
        })
        .collect();
    for s in sections {
        let mut reduced = vec![s[0]];
        reduced.extend(
            rows[1..]
                .iter()
                .zip(&colours)
                .map(|(&i, &mat)| (s[i].0, s[mat].1)),
        );
        *s = reduced;
    }
}

pub fn model(s: &Survey, tol: f64) -> Result<Model, String> {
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
    let s = match &s.venue {
        Venue::Covered { shell } => {
            shell.draw(&mut out, tol)?;
            return Ok(out.model);
        }
        Venue::Terraces { terraces } => {
            terraces.draw(&mut out, tol)?;
            return Ok(out.model);
        }
        Venue::Open(bowl) => bowl,
    };
    let n = s.bounds.len();
    if n < 4 || s.against_suite.len() != n || s.stands.is_empty() || tol <= 0. {
        return Err("incomplete stadium survey or invalid tolerance".into());
    }
    let football = s.sport == "american_football";
    let seat = match s.seating.as_str() {
        "red" => material::RED_SEATING,
        "aluminum" => material::BENCH_SEATING,
        "green" => material::GREEN_SEATING,
        _ => return Err(format!("unknown seating colour {}", s.seating)),
    };
    let wall = match s.exterior.as_str() {
        "brick" => material::BALLPARK_BRICK,
        "concrete" => material::FORMED_CONCRETE,
        _ => return Err(format!("unknown exterior {}", s.exterior)),
    };
    let mut opening = Vec::new();
    let mut ends = Vec::new();
    for (k, stand) in s.stands.iter().enumerate() {
        let other = &s.stands[(k + 1) % s.stands.len()];
        if stand.start >= stand.stop
            || stand.stop % n != other.start
            || stand.bands.is_empty()
            || stand.stations.len() != stand.stop - stand.start + 1
            || stand
                .stations
                .iter()
                .any(|p| p.radii.len() != stand.bands.len() + 1)
        {
            return Err("disconnected stadium stands".into());
        }
        let mut sections: Vec<_> = (stand.start..=stand.stop)
            .map(|i| stand.section(s, i, seat, wall))
            .collect();
        if tol > 2. {
            reduce_rows(&mut sections, tol);
        }
        let count = stand.stop - stand.start;
        let bearings = stations(count, tol, |a, b, i| {
            let f = (i - a) as f64 / (b - a) as f64;
            let left = &sections[a];
            let right = &sections[b];
            sections[i]
                .iter()
                .zip(left.iter().zip(right))
                .map(|(&(p, _), (&(a, _), &(b, _)))| p.distance(a.lerp(b, f)))
                .fold(0., f64::max)
        });
        for pair in bearings.windows(2) {
            let a = &sections[pair[0]];
            let b = &sections[pair[1]];
            opening.push(a[0].0.truncate());
            for (p, q) in a.windows(2).zip(b.windows(2)) {
                if let Some(mat) = p[1].1.or(q[1].1) {
                    out.face([p[0].0, p[1].0, q[0].0, q[1].0], mat);
                }
            }
        }
        ends.push((sections[0].clone(), sections.last().unwrap().clone()));
    }
    for ((_, left), (right, _)) in ends.iter().zip(ends.iter().cycle().skip(1)) {
        close_step(&mut out, left, right, wall);
    }
    // The coarsest field is one patch when even its narrower dimension
    // spans just a couple of tolerances. The survey's outer edge meets the
    // same first row used by the simplified stands.
    let field_extent = s.field.iter().copied().fold(
        (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(p), hi.max(p)),
    );
    let field_width = (field_extent.1 - field_extent.0).min_element();
    if let Some(pitch) = &s.soccer {
        pitch.draw(&mut out, &opening, s.field_plane, tol)?;
    } else if tol * 4. >= field_width {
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
            out.football(&s.field, s.field_plane, tol, s.college_field)?;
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
            material::ARENA_GLASS,
            if s.college_field {
                material::ROOFING
            } else {
                material::FILL
            },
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
    out.columns(&s.screen_columns, tol)?;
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
