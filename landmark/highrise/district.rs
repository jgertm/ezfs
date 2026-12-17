//! A group of towers shares a draw. Keep a separate survey for each shaft.
//! Wall finishes, bay widths and proportions estimated from the individual
//! photographs in https://en.wikipedia.org/wiki/List_of_tallest_buildings_in_San_Francisco.
use glam::{DVec2, DVec3};
use landmark_format::{
    mesh::{Model, Template, TemplateVertex, material},
    plan::Plan,
};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Tower {
    base: f64,
    height: f64,
    floors: usize,
    pitch: f64,
    wall: Wall,
    form: String,
    outline: Vec<DVec2>,
    parts: Vec<Part>,
}

#[derive(Deserialize)]
struct Part {
    outline: Vec<DVec2>,
    deck: f64,
    top: f64,
    plant: Option<[DVec2; 4]>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Wall {
    Bronze,
    Glass,
    Lagoon,
    Stone,
    Precast,
    Grid,
}

impl Wall {
    fn finish(&self) -> u8 {
        match self {
            Self::Bronze => material::BRONZE_BAYS,
            Self::Glass => material::CAMPUS_CURTAIN,
            Self::Lagoon => 68, // Blue-green curtain glass in materials.wgsl.
            Self::Stone => material::CIVIC_CASEMENT,
            Self::Precast => material::PRECAST_BAYS,
            Self::Grid => material::OFFICE_GRID,
        }
    }
}

fn centre(p: &[DVec2]) -> DVec2 {
    let lo = p.iter().copied().reduce(DVec2::min).unwrap();
    let hi = p.iter().copied().reduce(DVec2::max).unwrap();
    (lo + hi) * 0.5
}

fn inset(p: &[DVec2], factor: f64) -> Vec<DVec2> {
    let c = centre(p);
    p.iter().map(|&q| c.lerp(q, factor)).collect()
}

// Remove the shallowest bends first. Keep at least four corners even on
// the small returns of a stepped roof. Always traverse the exterior CCW.
fn simplify(points: &[DVec2], tolerance: f64) -> Vec<DVec2> {
    let mut p = points.to_vec();
    while p.len() > 4 {
        let n = p.len();
        let error = |i: usize| {
            let a = p[(i + n - 1) % n];
            let edge = p[(i + 1) % n] - a;
            let v = p[i] - a;
            (v - edge * (v.dot(edge) / edge.length_squared()).clamp(0., 1.)).length()
        };
        let (i, d) = (0..n)
            .map(|i| (i, error(i)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        if d > tolerance {
            break;
        }
        p.remove(i);
    }
    if edges(&p).map(|[a, b]| a.perp_dot(b)).sum::<f64>() < 0. {
        p.reverse()
    }
    p
}

fn edges(p: &[DVec2]) -> impl Iterator<Item = [DVec2; 2]> + '_ {
    p.iter()
        .zip(p.iter().cycle().skip(1))
        .map(|(&a, &b)| [a, b])
}

struct Builder {
    plan: Plan,
    model: Model,
    tolerance: f64,
}

impl Builder {
    fn panel(&mut self, points: [DVec3; 4], finish: u8, floors: [f32; 2], bays: f32) {
        let [a, b, c, d] = points.map(|q| self.plan.position(q) - self.model.origin);
        let template = self.model.templates.len() as u16;
        self.model.templates.push(Template {
            vertices: [-1., 1.]
                .map(|u| TemplateVertex {
                    u,
                    v: 0.,
                    normal: [0., 1., 0.],
                    material: finish,
                    light: 1.,
                    across: (u + 1.) * 0.5 * bays,
                })
                .to_vec(),
            edges: vec![[0, 1]],
        });
        // The widening rule projects the half span onto the view plane.
        // With zero span a narrow bay becomes transparent at eye level.
        let reach = ((c + d - a - b).length() * 0.25) as f32;
        super::rectangular::panel(&mut self.model, template, [a, b], [c, d], floors, reach);
    }

    fn cap(&mut self, points: &[DVec3]) -> Result<(), String> {
        let flat: Vec<_> = points.iter().flat_map(|p| [p.x, p.y]).collect();
        for t in earcutr::earcut(&flat, &[], 2)
            .map_err(|e| format!("tower roof: {e:?}"))?
            .chunks_exact(3)
        {
            let [a, b, c] = [points[t[0]], points[t[1]], points[t[2]]];
            self.panel([a, b, c, c], material::ROOFING, [0.; 2], 0.);
        }
        Ok(())
    }

    fn solid(
        &mut self,
        t: &Tower,
        p: &[DVec2],
        z: [f64; 2],
        scale: f64,
        finish: u8,
        slope: DVec2,
    ) -> Result<(), String> {
        let c = centre(p);
        let top: Vec<_> = p.iter().map(|&v| c.lerp(v, scale)).collect();
        let peak = top
            .iter()
            .map(|v| v.dot(slope))
            .fold(f64::NEG_INFINITY, f64::max);
        let upper = |q: DVec2| q.extend(t.base + z[1] + q.dot(slope) - peak);
        let floors = z.map(|h| (h * t.floors as f64 / t.height) as f32);
        for ([a, b], [u, v]) in edges(p).zip(edges(&top)) {
            let bays = (a.distance(b) / t.pitch).round().max(1.) as f32;
            self.panel(
                [
                    a.extend(t.base + z[0]),
                    b.extend(t.base + z[0]),
                    upper(u),
                    upper(v),
                ],
                finish,
                floors,
                bays,
            );
        }
        self.cap(&top.into_iter().map(upper).collect::<Vec<_>>())
    }

    fn block(
        &mut self,
        t: &Tower,
        p: &[DVec2],
        bottom: f64,
        top: f64,
        finish: u8,
    ) -> Result<(), String> {
        self.solid(t, p, [bottom, top], 1., finish, DVec2::ZERO)
    }

    // The four main corners of the mapped parcel fix the local frame.
    // The two storey groups have reversed diagonals and a common belt.
    fn braced(&mut self, t: &Tower, p: &[DVec2]) -> Result<(), String> {
        let axis = edges(p)
            .max_by(|[a, b], [c, d]| a.distance(*b).total_cmp(&c.distance(*d)))
            .unwrap();
        let u = (axis[1] - axis[0]).normalize();
        let v = u.perp();
        let uv: Vec<_> = p.iter().map(|q| DVec2::new(u.dot(*q), v.dot(*q))).collect();
        let mid = centre(&uv);
        let c = u * mid.x + v * mid.y;
        let half = uv
            .iter()
            .map(|q| (q - mid).abs())
            .reduce(DVec2::max)
            .unwrap();
        let corners = [
            -u * half.x - v * half.y,
            u * half.x - v * half.y,
            u * half.x + v * half.y,
            -u * half.x + v * half.y,
        ]
        .map(|d| c + d);
        let roof = t.height * 0.91;
        self.solid(t, &corners, [0., roof], 0.78, t.wall.finish(), DVec2::ZERO)?;
        let rim = inset(&corners, 0.78);
        self.solid(
            t,
            &rim,
            [roof, t.height * 0.95],
            0.86,
            material::UNLIT_GLAZING,
            u * 0.22,
        )?;
        let tip = rim[1];
        let mast = [-u, -v, u, v].map(|d| tip + d * 0.65);
        self.solid(
            t,
            &mast,
            [roof, t.height],
            0.18,
            material::GALVANIZED_STEEL,
            DVec2::ZERO,
        )?;
        if self.tolerance < 3. {
            for [a, b] in edges(&corners) {
                let right = (b - a).normalize();
                let offset = -right.perp() * 0.22;
                let point = |x: f64, y: f64| {
                    (c.lerp(a.lerp(b, x), 1. - 0.22 * y) + offset).extend(t.base + y * roof)
                };
                let mut beam = |x, y, w, z, width: f64| {
                    let d = (right * width).extend(0.);
                    let (lo, hi) = (point(x, y), point(w, z));
                    self.panel(
                        [lo - d, lo + d, hi - d, hi + d],
                        material::PALE_MASONRY,
                        [0.; 2],
                        0.,
                    );
                };
                for x in [0., 1.] {
                    beam(x, 0., x, 1., 0.82);
                    beam(x, 0., 0.5, 0.43, 0.66);
                    beam(0.5, 0.43, x, 0.68, 0.66);
                    beam(x, 0.68, 1. - x, 1., 0.55);
                }
                for y in [0.43, 0.68, 0.99] {
                    self.panel(
                        [
                            point(0., y),
                            point(1., y),
                            point(0., y + 0.008),
                            point(1., y + 0.008),
                        ],
                        material::PALE_MASONRY,
                        [0.; 2],
                        0.,
                    );
                }
            }
        }
        Ok(())
    }

    // A narrow band at the edge of the plan, flush with a long wall.
    fn fins(&mut self, t: &Tower, p: &[DVec2], height: f64) -> Result<(), String> {
        let [a, b] = edges(p)
            .max_by(|[a, b], [c, d]| a.distance(*b).total_cmp(&c.distance(*d)))
            .unwrap();
        let inward = (b - a).normalize().perp();
        let strip = |u: f64, v: f64| {
            let x = a.lerp(b, u) - inward * 0.3;
            let y = a.lerp(b, v) - inward * 0.3;
            [x, y, y + inward * 0.9, x + inward * 0.9]
        };
        let (n, depth) = if matches!(t.wall, Wall::Lagoon) {
            (2, 0.9)
        } else {
            (6, 0.22)
        };
        for i in 0..n {
            let x = i as f64 / (n - 1) as f64;
            self.block(
                t,
                &strip((x - 0.035).max(0.), (x + 0.035).min(1.)),
                height * (1. - depth),
                height,
                material::PALE_MASONRY,
            )?;
        }
        Ok(())
    }

    fn tower(&mut self, t: &Tower) -> Result<(), String> {
        let wall = t.wall.finish();
        let tol = self.tolerance;
        let footprint = simplify(&t.outline, tol.min(5.));
        let h = t.height;
        if t.form == "braced" {
            return self.braced(t, &footprint);
        }
        // At long range one silhouette suffices for the shoulders and
        // roof plant. Keep the two narrow spires and the braced mast.
        if tol >= 12. {
            let height = match t.form.as_str() {
                "round" => t.parts[0].top.min(h),
                "twins" => t.parts.iter().map(|p| p.deck).fold(0., f64::max),
                _ => h.min(
                    t.parts
                        .iter()
                        .map(|p| p.deck)
                        .fold(0., f64::max)
                        .max(h * 0.96),
                ),
            };
            self.block(t, &simplify(&t.outline, 8.), 0., height, wall)?;
            if t.form == "twins" {
                for part in &t.parts {
                    let p = &part.outline;
                    if p.len() == 4 && p.iter().all(|q| q.distance(centre(p)) < 3.) {
                        self.block(t, &simplify(p, 0.), height, h, material::PALE_MASONRY)?;
                    }
                }
            }
            return Ok(());
        }
        if t.form == "terraces" {
            // A series of square shoulders recedes to a cruciform cap.
            for (bottom, top, width) in [
                (0., 0.72, 1.),
                (0.72, 0.83, 0.86),
                (0.83, 0.96, 0.67),
                (0.96, 1., 0.48),
            ] {
                self.block(t, &inset(&footprint, width), bottom * h, top * h, wall)?;
            }
            return Ok(());
        }
        for part in &t.parts {
            let p = simplify(&part.outline, tol.min(4.));
            let deck = part.deck;
            let top = part.top;
            if t.form == "twins" && p.len() == 4 && p.iter().all(|q| q.distance(centre(&p)) < 3.) {
                self.block(t, &p, 0.8 * h, 0.95 * h, material::PALE_MASONRY)?;
                self.solid(
                    t,
                    &inset(&p, 0.45),
                    [0.95 * h, h],
                    0.2,
                    material::GALVANIZED_STEEL,
                    DVec2::ZERO,
                )?;
                continue;
            }
            if t.form == "wedge" {
                self.block(t, &p, 0., h - 13., wall)?;
                self.solid(t, &p, [h - 13., h], 1., wall, DVec2::new(0.15, 0.17))?;
                continue;
            }
            if t.form == "steps" {
                self.block(t, &p, 0., h * 0.69, wall)?;
                self.block(t, &inset(&p, 0.9), h * 0.69, h * 0.93, wall)?;
                self.block(t, &inset(&p, 0.78), h * 0.93, h, wall)?;
                continue;
            }
            let roof = deck.min(h);
            // A narrow glazed link between the two stone wings.
            let wall = if t.form == "twins" && (0.68 * h..0.8 * h).contains(&roof) {
                material::CAMPUS_CURTAIN
            } else {
                wall
            };
            if t.form == "drum" && roof > 0.8 * h {
                // The cut across the cylindrical shaft leaves a high crescent.
                let axis = DVec2::new(0.12, 0.17);
                self.block(t, &p, 0., roof - 16., wall)?;
                self.solid(t, &p, [roof - 16., h], 1., wall, axis)?;
                continue;
            }
            self.block(t, &p, 0., roof, wall)?;
            if matches!(t.form.as_str(), "round" | "fin") && roof > 0.8 * h {
                // The lidar sees the occupied roof below the screen. The
                // southern rounded crown ends at its surveyed top.
                let crest = if t.form == "round" { top.min(h) } else { h };
                if crest > roof {
                    let screen = if matches!(t.wall, Wall::Lagoon) {
                        material::PALE_MASONRY
                    } else {
                        material::UNLIT_GLAZING
                    };
                    self.block(t, &inset(&p, 0.86), roof, crest, screen)?;
                }
                if tol < 2. {
                    self.fins(t, &p, crest)?;
                }
                continue;
            }
            // Project the upper terraces along the long edge facing the bay.
            if t.form == "balconies" && roof > 0.9 * h && tol < 2. {
                let [a, b] = edges(&p)
                    .max_by(|[a, b], [c, d]| {
                        let score = |a: DVec2, b: DVec2| (b - a).perp_dot(-DVec2::ONE);
                        score(*a, *b).total_cmp(&score(*c, *d))
                    })
                    .unwrap();
                let out = -(b - a).normalize().perp();
                let end = a.lerp(b, 0.46);
                let slab = [
                    a + out * 2.8,
                    end + out * 2.8,
                    end - out * 0.2,
                    a - out * 0.2,
                ];
                for i in 0..5 {
                    let z = h * (0.61 + 0.068 * i as f64);
                    self.block(t, &slab, z, z + 0.8, material::PALE_MASONRY)?;
                }
            }
            if let Some(plant) = &part.plant {
                if top.min(h) - roof > tol {
                    self.block(t, plant, roof, top.min(h), material::PAINTED_METAL)?;
                }
            }
        }
        Ok(())
    }
}

pub fn model(plan: Plan, towers: &[Tower], tolerance: f64) -> Result<Model, String> {
    let mut builder = Builder {
        plan,
        tolerance,
        model: Model {
            origin: plan.origin(),
            tolerance: tolerance as f32,
            lines: vec![],
            templates: vec![],
            sweeps: vec![],
        },
    };
    for t in towers {
        builder.tower(t)?
    }
    Ok(builder.model)
}
