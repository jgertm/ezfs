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
    pub way: i64,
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
    way: i64,
    low_deck: f64,
    sections: Vec<(f64, Vec<DVec2>)>,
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
            Self::Glass => material::OFFICE_CURTAIN,
            Self::Lagoon => material::OFFICE_LAGOON,
            Self::Stone => material::OFFICE_STONE,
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

fn diameter(p: &[DVec2]) -> (DVec2, DVec2) {
    p.iter()
        .flat_map(|&a| p.iter().map(move |&b| (a, b)))
        .max_by(|(a, b), (c, d)| a.distance(*b).total_cmp(&c.distance(*d)))
        .unwrap()
}

fn ellipse(c: DVec2, u: DVec2, rx: f64, ry: f64, n: usize) -> Vec<DVec2> {
    (0..n)
        .map(|i| {
            let (y, x) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
            c + u * (rx * x) + u.perp() * (ry * y)
        })
        .collect()
}

struct Builder {
    plan: Plan,
    model: Model,
    tolerance: f64,
}

impl Builder {
    fn panel(&mut self, points: [DVec3; 4], finish: u8, floors: [f32; 2], bays: f32) {
        let [a, b, c, d] = points.map(|q| self.plan.position(q) - self.model.origin);
        // Each face has a local grid. A whole-bay shift keeps the glass
        // in place and gives adjacent panels distinct noise cells.
        let first = if bays > 0. {
            (points[0].x.round() * 37. + points[0].y.round()).rem_euclid(4096.) as f32
        } else {
            0.
        };
        let template = self.model.templates.len() as u16;
        self.model.templates.push(Template {
            vertices: [-1., 1.]
                .map(|u| TemplateVertex {
                    u,
                    v: 0.,
                    normal: [0., 1., 0.],
                    material: finish,
                    light: 1.,
                    across: first + (u + 1.) * 0.5 * bays,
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
        let roof = t.parts[0].deck - 4.;
        self.solid(t, &corners, [0., roof], 0.72, t.wall.finish(), DVec2::ZERO)?;
        let rim = inset(&corners, 0.72);
        self.solid(
            t,
            &rim,
            [roof, t.height * 0.95],
            0.86,
            material::UNLIT_GLAZING,
            u * 0.22,
        )?;
        let tip = c.lerp(rim[1], 0.87);
        // Dusk photograph on the cover of the building fact sheet:
        // https://181fremont.com/wp-content/uploads/2022/03/181_FactSheet_Digital_030122.pdf
        self.belt(t, &rim, roof, 1.15, material::LIT_ALUMINIUM);
        let mast = [-u, -v, u, v].map(|d| tip + d * 1.02);
        self.solid(
            t,
            &mast,
            [roof, t.height],
            0.18,
            material::GALVANIZED_STEEL,
            DVec2::ZERO,
        )?;
        if self.tolerance < 7. {
            for [a, b] in edges(&corners) {
                let right = (b - a).normalize();
                let offset = -right.perp() * 0.22;
                let point = |x: f64, y: f64| {
                    (c.lerp(a.lerp(b, x), 1. - 0.28 * y) + offset).extend(t.base + y * roof)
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
                    beam(x, 0., 0.5, 0.36, 0.82);
                    beam(0.5, 0.36, x, 0.68, 0.82);
                    beam(x, 0.68, 1. - x, 1., 0.78);
                }
                for y in [0.36, 0.68, 0.99] {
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

    // The edges are in map order, with the solid on the left. Put real
    // ribs on the exposed side, independent of the window texture.
    fn piers(
        &mut self,
        t: &Tower,
        p: &[DVec2],
        lo: f64,
        hi: f64,
        pitch: f64,
        width: f64,
        depth: f64,
        finish: u8,
    ) -> Result<(), String> {
        if self.tolerance >= 2. || hi - lo < 4. {
            return Ok(());
        }
        for [a, b] in edges(p) {
            if a.distance(b) < pitch * 1.2 {
                continue;
            }
            let u = (b - a).normalize();
            let n = -u.perp() * depth;
            let w = u * width * 0.5;
            let count = (a.distance(b) / pitch).round() as usize;
            for j in 0..count {
                let q = a.lerp(b, (j as f64 + 0.5) / count as f64);
                // The wall closes the back. At flight distances the
                // narrow top cap occupies less than one sample.
                for [x, y] in [
                    [q - w, q - w + n],
                    [q - w + n, q + w + n],
                    [q + w + n, q + w],
                ] {
                    let (low, high) = (t.base + lo, t.base + hi);
                    self.panel(
                        [x.extend(low), y.extend(low), x.extend(high), y.extend(high)],
                        finish,
                        [0.; 2],
                        0.,
                    );
                }
            }
        }
        Ok(())
    }

    fn belt(&mut self, t: &Tower, p: &[DVec2], z: f64, depth: f64, finish: u8) {
        let rim = inset(p, 1.016);
        for [a, b] in edges(&rim) {
            let low = t.base + z - depth;
            self.panel(
                [
                    a.extend(low),
                    b.extend(low),
                    a.extend(low + depth),
                    b.extend(low + depth),
                ],
                finish,
                [0.; 2],
                0.,
            );
        }
    }

    // SOM's exterior photographs show the deep granite folds, the upper
    // setback and the recessed screen. https://www.som.com/projects/555-california-street/
    fn fluted(&mut self, t: &Tower) -> Result<(), String> {
        let [west, north, east, south, core, screen] = t.parts.as_slice() else {
            return Err("expected four bay strips, core and roof screen".into());
        };
        let strips = [north, east, south, west];
        // The strips and the core share exact OSM edges. Cancel the inner
        // edges before the simplifier can move the two faces apart.
        let mut boundary = vec![];
        for part in &t.parts[..5] {
            for [a, b] in edges(&simplify(&part.outline, 0.)) {
                if let Some(i) = boundary.iter().position(|e| *e == [b, a]) {
                    boundary.swap_remove(i);
                } else {
                    boundary.push([a, b]);
                }
            }
        }
        let mut outer = vec![boundary[0][0]];
        while !boundary.is_empty() {
            let i = boundary
                .iter()
                .position(|e| e[0] == *outer.last().unwrap())
                .ok_or("open bay strip")?;
            outer.push(boundary.swap_remove(i)[1]);
        }
        if outer.pop() != Some(outer[0]) {
            return Err("open tower plan".into());
        }
        let mut decks = strips.map(|s| s.deck);
        decks.sort_by(f64::total_cmp);
        let shoulder = (decks[1] + decks[2]) * 0.5;
        let detailed = self.tolerance < 3.;
        let tolerance = if detailed { 0.15 } else { 2.5 };
        for (outline, lo, hi, roof) in [
            (&outer, 0., shoulder, false),
            (&core.outline, shoulder, core.deck, false),
            (&screen.outline, core.deck, t.height, true),
        ] {
            let p = simplify(outline, tolerance);
            let wall = if roof {
                material::UNLIT_GLAZING
            } else {
                t.wall.finish()
            };
            self.block(t, &p, lo, hi, wall)?;
            if self.tolerance < 2. || (detailed && roof) {
                for i in 0..p.len() {
                    let (a, b, c) = (p[(i + p.len() - 1) % p.len()], p[i], p[(i + 1) % p.len()]);
                    let u = (b - a).normalize();
                    let v = (c - b).normalize();
                    if u.perp_dot(v) < 0.35 {
                        continue;
                    }
                    let n = -(u + v).normalize().perp();
                    let width = if roof { 1.1 } else { 0.85 };
                    let tip = b + n * if roof { 1.25 } else { 0.72 };
                    // Two faces of a pointed pier. The other faces are
                    // inside the wall. The screen fins stand above its lip.
                    for [l, r] in [[b - u * width, tip], [tip, b + v * width]] {
                        let high = t.base + hi + if roof { 0.55 } else { 0. };
                        self.panel(
                            [
                                l.extend(t.base + lo),
                                r.extend(t.base + lo),
                                l.extend(high),
                                r.extend(high),
                            ],
                            material::ROSE_GRANITE,
                            [0.; 2],
                            0.,
                        );
                    }
                }
            }
            self.belt(
                t,
                &p,
                hi,
                if roof { 0.65 } else { 1.1 },
                material::ROSE_GRANITE,
            );
        }
        Ok(())
    }

    // The two pairs of skew wings run along the diagonals of the street
    // grid. Keep the opening between them. Narrow enclosed walks connect
    // the hotel floors. The last two small ways locate the two masts.
    fn twins(&mut self, t: &Tower) -> Result<(), String> {
        let h = t.height;
        let mut masts = vec![];
        for s in &t.parts {
            let p = simplify(&s.outline, self.tolerance.min(1.8));
            let z = s.deck;
            if s.outline.iter().all(|v| v.distance(centre(&p)) < 3.) {
                masts.push(centre(&p));
                self.block(t, &p, h * 0.87, h * 0.947, material::PALE_MASONRY)?;
                self.belt(t, &p, h * 0.947, 0.85, material::PAINTED_METAL);
                self.solid(
                    t,
                    &inset(&p, 0.44),
                    [h * 0.947, h],
                    0.38,
                    material::GALVANIZED_STEEL,
                    DVec2::ZERO,
                )?;
            } else if z < 0.8 * h {
                self.block(t, &p, 0., z, t.wall.finish())?;
            } else if s.outline.len() == 8 || p.iter().any(|v| v.distance(centre(&p)) > 10.) {
                // The four diamond-shaped OSM ways are the taller core
                // pair and the two outer wings of the hotel. Recess
                // their glazing behind the vertical stone frame.
                let shoulder = h * 0.69;
                self.block(t, &p, 0., shoulder, t.wall.finish())?;
                self.block(t, &inset(&p, 0.95), shoulder, z, material::OFFICE_GRID)?;
                for &q in &p {
                    let pier = ellipse(q, DVec2::X, 0.78, 0.78, 4);
                    self.block(t, &pier, shoulder, z, material::PALE_MASONRY)?;
                }
                self.piers(t, &p, shoulder, z, 2.85, 0.88, 0.48, material::PALE_MASONRY)?;
                self.belt(t, &p, z, 1.45, material::PALE_MASONRY);
                self.block(t, &inset(&p, 0.73), z, z + 2., material::PAINTED_METAL)?;
            } else {
                self.block(t, &p, 0., h * 0.72, material::OFFICE_CURTAIN)?;
                for floor in 0..8 {
                    let z = h * 0.724 + floor as f64 * 3.8;
                    self.block(t, &p, z, z + 3.05, material::OFFICE_LAGOON)?;
                    self.belt(t, &p, z + 3.05, 0.47, material::PALE_MASONRY);
                }
            }
        }
        if masts.len() != 2 {
            return Err("expected two crown masts".into());
        }
        Ok(())
    }

    // Trace the setbacks in the horizontal lidar cuts.
    fn stepped(&mut self, t: &Tower, s: &Part, p: &[DVec2], h: f64) -> Result<(), String> {
        let wall = t.wall.finish();
        let form = t.form.as_str();
        let near = self.tolerance < 2.;
        let mut foot = p.to_vec();
        let mut lo = 0.;
        let mut steps = s.sections.clone();
        if form == "bell" {
            let c = centre(&steps.last().ok_or("missing telephone crown")?.1);
            self.solid(
                t,
                &ellipse(c, DVec2::X, 0.37, 0.37, 4),
                [h, h + 9.],
                0.52,
                material::GALVANIZED_STEEL,
                DVec2::ZERO,
            )?;
        }
        steps.push((h, vec![]));
        for (i, (z, above)) in steps.iter().enumerate() {
            let end = above.is_empty();
            let roof = if end { h } else { *z };
            if roof <= lo {
                continue;
            }
            let stone = matches!(form, "bell" | "russ" | "shell" | "terraces");
            let finish = if end && stone {
                material::OFFICE_STONE
            } else if end
                && matches!(
                    form,
                    "blade" | "horizontal" | "pine" | "chamfer" | "lobby" | "loggia"
                )
            {
                material::UNLIT_GLAZING
            } else if i == 0 && matches!(form, "bladeglass" | "pergola" | "chamfer") {
                material::OFFICE_CURTAIN
            } else {
                wall
            };
            if form == "loggia" && i == 0 {
                // Two recessed strips and the white frame of the long
                // balcony stack on the photograph from Salesforce Park.
                for [a, b] in edges(&foot) {
                    if a.distance(b) < 40. {
                        continue;
                    }
                    let n = -(b - a).normalize().perp();
                    let strip = |x: f64, y: f64, d: f64| {
                        let l = a.lerp(b, x);
                        let r = a.lerp(b, y);
                        [l + n * d, r + n * d, r, l]
                    };
                    for (x, y) in [(0.39, 0.49), (0.76, 0.835)] {
                        let top = if x < 0.5 { roof * 0.93 } else { roof };
                        self.block(t, &strip(x, y, 0.8), 5., top, material::UNLIT_GLAZING)?;
                        for start in [x - 0.014, y] {
                            self.block(
                                t,
                                &strip(start, start + 0.014, 1.12),
                                4.,
                                top,
                                material::PALE_MASONRY,
                            )?;
                        }
                        self.block(
                            t,
                            &strip(x - 0.014, y + 0.014, 1.12),
                            top - 1.,
                            top,
                            material::PALE_MASONRY,
                        )?;
                    }
                    if near {
                        for j in 3..t.floors - 3 {
                            let z = j as f64 * h / t.floors as f64;
                            self.block(
                                t,
                                &strip(0., 0.1, 1.65),
                                z,
                                z + 0.45,
                                material::PALE_MASONRY,
                            )?;
                        }
                    }
                }
            }
            if matches!(form, "terraces" | "shell" | "russ") && end {
                // Corner pavilions along the upper setback at 333 Bush.
                for &q in &foot {
                    let q = q.lerp(centre(&foot), 0.18);
                    self.block(
                        t,
                        &ellipse(q, DVec2::X, 2.25, 2.25, 4),
                        lo - 6.,
                        roof,
                        material::OFFICE_STONE,
                    )?;
                }
            }
            if form == "bladeglass" && i == 1 {
                let [a, b] = edges(&foot)
                    .max_by(|[a, b], [c, d]| a.distance(*b).total_cmp(&c.distance(*d)))
                    .unwrap();
                let n = -(b - a).normalize().perp();
                let x = a.lerp(b, 0.09);
                self.block(
                    t,
                    &[a + n * 1.2, x + n * 1.2, x, a],
                    lo,
                    h,
                    material::UNLIT_GLAZING,
                )?;
                self.piers(
                    t,
                    &foot,
                    lo,
                    roof,
                    2.5,
                    0.25,
                    0.58,
                    material::GALVANIZED_STEEL,
                )?;
            }
            if form == "pergola" && end {
                self.piers(t, &foot, lo, roof, 4.5, 1., 0.9, material::PALE_MASONRY)?;
                self.block(t, &foot, roof - 1.6, roof, material::PALE_MASONRY)?;
                self.block(
                    t,
                    &inset(&foot, 0.64),
                    lo,
                    roof - 1.,
                    material::PAINTED_METAL,
                )?;
            } else {
                self.block(t, &foot, lo, roof, finish)?;
            }
            if stone || matches!(form, "steps" | "gables" | "blade" | "loggia") {
                self.piers(
                    t,
                    &foot,
                    lo,
                    roof,
                    if form == "blade" { 2.3 } else { 4.8 },
                    if stone { 0.95 } else { 0.62 },
                    0.72,
                    material::PALE_MASONRY,
                )?;
            }
            if form == "steps" && i == 1 {
                self.belt(t, &foot, roof, 2.5, material::PALE_MASONRY);
                self.piers(t, &foot, lo, roof, 8., 1.45, 0.95, material::PALE_MASONRY)?;
            }
            if end || stone || form == "pine" {
                self.belt(
                    t,
                    &foot,
                    roof,
                    if form == "blade" { 3.5 } else { 1.15 },
                    material::PALE_MASONRY,
                );
            }
            if near && matches!(form, "bands" | "horizontal" | "pine" | "flanks" | "loggia") {
                let stride = if form == "pine" { 4 } else { 2 };
                for n in (1..t.floors).step_by(stride) {
                    let z = n as f64 * h / t.floors as f64;
                    if z > lo + 1. && z < roof {
                        self.belt(
                            t,
                            &foot,
                            z,
                            if form == "pine" { 1.9 } else { 0.64 },
                            if form == "bands" {
                                material::UNLIT_GLAZING
                            } else {
                                material::PALE_MASONRY
                            },
                        );
                    }
                }
            }
            if !end {
                foot = if form == "chamfer" && i == 0 {
                    inset(p, 0.96)
                } else if form == "steps" {
                    inset(&simplify(above, 1.6), if i == 0 { 0.95 } else { 0.81 })
                } else if form == "russ" && i == 0 {
                    inset(&simplify(above, 1.6), 0.79)
                } else {
                    simplify(above, self.tolerance.clamp(0.85, 2.))
                };
                lo = roof;
            }
        }
        Ok(())
    }

    fn hyatt(&mut self, t: &Tower, s: &Part, p: &[DVec2]) -> Result<(), String> {
        // The OSM north wall runs west from the Ferry Building. In the
        // NOAA roof grid (2 m cells) the high west wing occupies the first
        // 14 m. The atrium starts 35 m along the wall. Each 3 m rise
        // moves the corner about 3 m inland and the outer end 4.4 m east.
        let [east, west] = edges(p)
            .max_by(|[a, b], [c, d]| (a.x - b.x).total_cmp(&(c.x - d.x)))
            .unwrap();
        let u = (east - west).normalize();
        let inland = -u.perp();
        let at = |x: f64, y: f64| west + u * x + inland * y;
        let (cap, levels) = s.sections.split_last().ok_or("missing restaurant")?;
        let mut low: f64 = 0.;
        for (i, (z, _)) in levels.iter().enumerate() {
            if self.tolerance >= 3. && i % 3 != 0 && i + 1 < levels.len() {
                continue;
            }
            let mut q = vec![];
            let depth = low;
            let extent = (35. + (depth - 14.) * 1.47).min(east.distance(west) - 1.);
            for [a, b] in edges(p) {
                q.push(a);
                if a == east && b == west && i != 0 {
                    let notch = [
                        at(extent, 0.),
                        at(35., depth - 13.),
                        at(14., depth - 13.),
                        at(14., 0.),
                    ];
                    q.extend(notch);
                    if self.tolerance < 2. {
                        for [l, r] in notch.windows(2).map(|w| [w[0], w[1]]) {
                            let d = -(r - l).normalize().perp() * 0.24;
                            self.panel(
                                [
                                    (l + d).extend(t.base + *z - 0.65),
                                    (r + d).extend(t.base + *z - 0.65),
                                    (l + d).extend(t.base + *z),
                                    (r + d).extend(t.base + *z),
                                ],
                                material::PALE_MASONRY,
                                [0.; 2],
                                0.,
                            );
                        }
                        let root = at(extent - 1.6, 0.);
                        // Solid precast blades close the end of each step.
                        self.block(
                            t,
                            &[
                                root - inland * 1.8,
                                root + inland,
                                root + u * 3.2 + inland,
                                root + u * 3.2 - inland * 1.8,
                            ],
                            10.,
                            *z,
                            material::PALE_MASONRY,
                        )?;
                    }
                }
            }
            self.block(t, &q, low, *z, t.wall.finish())?;
            low = *z;
        }
        // The last lidar cut surrounds only the round roof above the
        // mechanical floor. Measure its centre and mean radius in plan.
        let (deck, top) = cap;
        let c = centre(top);
        let r = top.iter().map(|v| v.distance(c)).sum::<f64>() / top.len() as f64;
        let roof = ellipse(c, u, r, r, if self.tolerance < 3. { 20 } else { 10 });
        let core = [-u - inland, -u + inland, u + inland, u - inland].map(|v| c + v * (r * 0.72));
        self.block(t, &core, low, *deck, material::PALE_MASONRY)?;
        self.block(t, &roof, *deck, s.top, material::OFFICE_CURTAIN)?;
        self.belt(t, &roof, s.top, 1.1, material::PALE_MASONRY);
        Ok(())
    }

    fn tower(&mut self, t: &Tower) -> Result<(), String> {
        let wall = t.wall.finish();
        let form = t.form.as_str();
        let tol = self.tolerance;
        let near = tol < 2.;
        let h = t.height;
        let p = simplify(&t.outline, tol.min(2.2));
        // The coarsest level supplies the cascades. Do not carry the
        // street relief, crown rails or the terrace layers into them.
        if tol >= 12. {
            let top = match form {
                "round" => t.parts[0].top.min(h),
                "blade" | "flanks" => t.parts[0].top.min(h),
                "twins" => h * 0.89,
                "braced" => h * 0.93,
                _ => h,
            };
            let shaft = if form == "fin" {
                &t.parts
                    .iter()
                    .max_by(|a, b| a.deck.total_cmp(&b.deck))
                    .unwrap()
                    .outline
            } else {
                &t.outline
            };
            if matches!(form, "drum" | "hotel" | "vertical" | "arcade") {
                self.block(t, &simplify(shaft, 6.), 0., 12., wall)?;
                let core = t
                    .parts
                    .iter()
                    .max_by(|a, b| a.deck.total_cmp(&b.deck))
                    .unwrap();
                self.block(t, &simplify(&core.outline, 5.), 12., top, wall)?;
            } else {
                self.block(t, &simplify(shaft, 6.), 0., top, wall)?;
            }
            if form == "twins" || form == "braced" {
                let poles: Vec<_> = if form == "braced" {
                    vec![p[0]]
                } else {
                    t.parts
                        .iter()
                        .filter(|s| {
                            s.outline
                                .iter()
                                .all(|v| v.distance(centre(&s.outline)) < 3.)
                        })
                        .map(|s| centre(&s.outline))
                        .collect()
                };
                for q in poles {
                    self.block(
                        t,
                        &ellipse(q, DVec2::X, 0.95, 0.95, 4),
                        top,
                        h,
                        material::PALE_MASONRY,
                    )?;
                }
            }
            return Ok(());
        }
        match form {
            "fluted" => return self.fluted(t),
            "braced" => return self.braced(t, &p),
            "twins" => return self.twins(t),
            "hyatt" => return self.hyatt(t, &t.parts[0], &p),
            _ => (),
        }
        for part in &t.parts {
            let mut p = simplify(
                &part.outline,
                tol.min(if form == "slab" { 1.1 } else { 2.8 }),
            );
            let mut roof = part.deck.min(h);
            let mut finish = wall;
            // The stairs beside the Hyatt and the crescent of 101
            // California share the same street grid, not a world axis.
            if !part.sections.is_empty() {
                let top = match form {
                    "flanks" | "blade" => part.top.min(h),
                    _ => h,
                };
                self.stepped(t, part, &p, top)?;
                continue;
            }

            match form {
                "wedge" => {
                    let bottom = part.deck - 5.;
                    self.block(t, &p, 0., bottom, material::OFFICE_LAGOON)?;
                    let slope = DVec2::new(-0.16, 0.155);
                    self.solid(t, &p, [bottom, h], 1., material::OFFICE_LAGOON, slope)?;
                    self.belt(t, &p, bottom, 1.35, material::PALE_MASONRY);
                    self.piers(
                        t,
                        &p,
                        0.,
                        bottom,
                        12.,
                        0.52,
                        0.45,
                        material::GALVANIZED_STEEL,
                    )?;
                    continue;
                }
                "round" => {
                    // The long axis follows the chord between the two
                    // most distant points of the surveyed oval.
                    let (a, b) = diameter(&p);
                    let u = (b - a).normalize();
                    let v = u.perp();
                    let c = centre(&p);
                    let width = p.iter().map(|&q| (q - c).dot(v).abs()).fold(0., f64::max);
                    p = ellipse(
                        c,
                        u,
                        a.distance(b) * 0.5,
                        width,
                        if near {
                            24
                        } else if tol < 3. {
                            16
                        } else {
                            10
                        },
                    );
                    let crest = part.top.min(h);
                    roof = crest - 9.;
                    self.block(t, &p, 0., roof, wall)?;
                    self.block(t, &p, roof, crest, material::PALE_MASONRY)?;

                    self.belt(t, &p, crest, 1.25, material::PAINTED_METAL);
                    // A projecting stack of glazed balconies interrupts the
                    // oval on the bay side. The screen stops short of the
                    // rounded upper band.
                    let v = if v.x > 0. { v } else { -v };
                    let u = -v.perp();
                    let front = c + v * width;
                    let wing = [
                        front - u * 5. - v * 2.,
                        front + u * 5. - v * 2.,
                        front + u * 5. + v,
                        front - u * 5. + v,
                    ];
                    self.block(t, &wing, 0., roof - 7., wall)?;
                    for a in [front - u * 5., front + u * 5.] {
                        self.block(
                            t,
                            &[
                                a - u * 0.55 - v,
                                a + u * 0.55 - v,
                                a + u * 0.55 + v * 1.7,
                                a - u * 0.55 + v * 1.7,
                            ],
                            0.,
                            roof - 7.,
                            material::PALE_MASONRY,
                        )?;
                    }
                    self.block(
                        t,
                        &inset(&p, 1.002),
                        crest - 6.,
                        crest - 1.8,
                        material::UNLIT_GLAZING,
                    )?;
                    if near {
                        for i in (1..t.floors).step_by(2) {
                            self.belt(
                                t,
                                &p,
                                i as f64 * roof / t.floors as f64,
                                0.38,
                                material::PALE_MASONRY,
                            );
                        }
                    }
                    continue;
                }
                "drum" if roof > h * 0.8 => {
                    // A recessed vertical joint in the circular tower,
                    // and a sloping rim above the last full floor.
                    let q = simplify(&part.outline, if near { 0.14 } else { 1.15 });
                    self.block(t, &q, 0., h - 16., wall)?;
                    self.solid(t, &q, [h - 16., h], 1., wall, DVec2::new(0.12, 0.17))?;
                    self.belt(t, &q, h - 16., 1.2, material::PALE_MASONRY);
                    for [a, b] in edges(&q) {
                        if a.distance(b) > 5. {
                            let n = -(b - a).normalize().perp();
                            self.block(
                                t,
                                &[a + n, b + n, b, a],
                                0.,
                                h - 10.,
                                material::UNLIT_GLAZING,
                            )?;
                        }
                    }
                    continue;
                }
                "drum" => {
                    // The podium glass steps up to the main shaft.
                    let n = if near { 7 } else { 3 };
                    let peak = if part.outline.len() > 30 { 34. } else { roof };
                    for i in 0..n {
                        let x = i as f64 / n as f64;
                        let step = inset(&p, 1. - 0.63 * x);
                        self.block(
                            t,
                            &step,
                            x * peak,
                            (i + 1) as f64 * peak / n as f64,
                            material::OFFICE_LAGOON,
                        )?;
                    }
                    continue;
                }
                "slab" => {
                    // Each slab is a separate narrow OSM way. Express
                    // the dark spandrels and the exposed concrete ends.
                    finish = material::OFFICE_GRID;
                    let [a, b] = edges(&p)
                        .max_by(|[a, b], [c, d]| a.distance(*b).total_cmp(&c.distance(*d)))
                        .unwrap();
                    self.belt(t, &p, roof, 1.5, material::PAINTED_METAL);
                    for end in [a, b] {
                        let d = (b - a).normalize() * 0.34;
                        let n = -d.perp();
                        self.block(
                            t,
                            &[end - d + n, end + d + n, end + d - n, end - d - n],
                            0.,
                            roof,
                            material::PAINTED_METAL,
                        )?;
                    }
                    for [a, b] in edges(&p) {
                        if a.distance(b) < 12. {
                            let out = -(b - a).normalize().perp() * 0.36;
                            if a.distance(b) > 3. {
                                let (x, y) = (a.lerp(b, 0.15), a.lerp(b, 0.85));
                                self.block(
                                    t,
                                    &[x + out * 1.6, y + out * 1.6, y, x],
                                    0.,
                                    roof - 1.5,
                                    material::OFFICE_GRID,
                                )?;
                            }
                            self.block(
                                t,
                                &[a + out, b + out, b, a],
                                0.,
                                roof,
                                material::PALE_MASONRY,
                            )?;
                        }
                    }
                    if near {
                        for i in (1..t.floors).step_by(2) {
                            let z = h * i as f64 / t.floors as f64;
                            if z < roof {
                                self.belt(t, &p, z, 0.56, material::PALE_MASONRY)
                            }
                        }
                    }
                }
                "plaza" => {
                    self.belt(t, &p, roof, 4.2, material::PALE_MASONRY);
                    self.piers(t, &p, 0., roof, 7., 0.92, 0.5, material::PALE_MASONRY)?;
                    if tol < 3. {
                        for i in (1..t.floors).step_by(2) {
                            self.belt(
                                t,
                                &p,
                                i as f64 * roof / t.floors as f64,
                                0.94,
                                material::PALE_MASONRY,
                            )
                        }
                    }
                }
                "atrium" => {
                    self.block(t, &p, 0., roof, wall)?;
                    self.solid(
                        t,
                        &inset(&p, 0.92),
                        [roof, roof + 2.],
                        0.85,
                        material::OFFICE_CURTAIN,
                        DVec2::ZERO,
                    )?;
                    continue;
                }
                "fin" if roof > 0.8 * h => {
                    let crest = if matches!(t.wall, Wall::Lagoon) {
                        part.top.min(h)
                    } else {
                        h
                    };
                    roof = roof.min(crest - 6.);
                    self.block(t, &p, 0., roof, wall)?;
                    self.block(t, &inset(&p, 0.91), roof, crest, material::UNLIT_GLAZING)?;
                    self.belt(t, &p, roof, 1.4, material::PALE_MASONRY);
                    if tol < 3. {
                        self.fins(t, &p, crest)?
                    }
                    if matches!(t.wall, Wall::Lagoon) {
                        self.piers(t, &p, 0., roof, 5.2, 0.75, 0.7, material::PALE_MASONRY)?;
                        if near {
                            for i in (1..t.floors).step_by(3) {
                                self.belt(
                                    t,
                                    &p,
                                    roof * i as f64 / t.floors as f64,
                                    0.9,
                                    material::PALE_MASONRY,
                                )
                            }
                        }
                    }
                    continue;
                }
                "balconies" if roof > 0.9 * h => {
                    let [a, b] = edges(&p)
                        .max_by(|[a, b], [c, d]| {
                            (b.x + b.y - a.x - a.y).total_cmp(&(d.x + d.y - c.x - c.y))
                        })
                        .unwrap();
                    let n = -(b - a).normalize().perp();
                    let end = a.lerp(b, 0.55);
                    let slab = [a + n * 5.5, end + n * 5.5, end - n * 0.3, a - n * 0.3];
                    for i in 0..5 {
                        let z = h * (0.61 + 0.068 * i as f64);
                        self.block(t, &slab, z, z + 1., material::PALE_MASONRY)?;
                    }
                    self.belt(t, &p, roof, 1.3, material::PALE_MASONRY);
                }
                "vertical" if roof > 0.75 * h => {
                    self.piers(t, &p, 0., roof, 3., 0.82, 0.8, material::PALE_MASONRY)?;
                    self.belt(t, &p, roof, 2., material::PALE_MASONRY);
                }
                "arcade" if roof > 0.75 * h => {
                    self.piers(t, &p, 0., 18., 6., 1.45, 1., material::PALE_MASONRY)?;
                    self.belt(t, &p, roof, 2., material::PALE_MASONRY);
                    if near {
                        for i in (4..t.floors).step_by(2) {
                            self.belt(
                                t,
                                &p,
                                i as f64 * h / t.floors as f64,
                                1.2,
                                material::PALE_MASONRY,
                            )
                        }
                    }
                }
                "second" => {
                    // The low wing faces Second Street. Its OSM height
                    // repeats the shaft height. Use the low roof peak.
                    if part.way == 80296709 {
                        finish = material::OFFICE_LAGOON;
                    } else if part.way == 80296724 {
                        roof = part.low_deck
                    }
                    if roof > 100. {
                        finish = material::OFFICE_LAGOON;
                        self.piers(t, &p, 0., roof, 3., 0.48, 0.86, material::PALE_MASONRY)?;
                        self.belt(t, &p, roof, 1.6, material::PALE_MASONRY)
                    } else if part.way != 80296709 {
                        finish = material::OFFICE_STONE
                    }
                }
                "hotel" if roof > 0.8 * h => {
                    self.block(t, &p, 0., roof, wall)?;
                    self.block(t, &inset(&p, 0.92), roof, h - 5., material::OFFICE_STONE)?;
                    self.belt(t, &inset(&p, 0.92), h - 5., 1., material::PALE_MASONRY);
                    self.piers(
                        t,
                        &p,
                        13.,
                        roof - 7.,
                        5.5,
                        0.77,
                        0.64,
                        material::PALE_MASONRY,
                    )?;
                    self.block(t, &inset(&p, 0.67), h - 5., h, material::OFFICE_GRID)?;
                    self.belt(t, &p, roof, 1.8, material::PALE_MASONRY);
                    self.piers(
                        t,
                        &p,
                        roof - 7.,
                        roof,
                        3.,
                        0.58,
                        0.47,
                        material::PALE_MASONRY,
                    )?;
                    continue;
                }
                "fairmont" => {
                    for [a, b] in edges(&p) {
                        if a.distance(b) < 23. {
                            let out = -(b - a).normalize().perp() * 0.5;
                            self.block(
                                t,
                                &[a + out, b + out, b, a],
                                0.,
                                roof,
                                material::PALE_MASONRY,
                            )?;
                        }
                    }
                    for [a, b] in edges(&p) {
                        if a.distance(b) < 15. || a.distance(b) > 23. {
                            continue;
                        }
                        let n = -(b - a).normalize().perp();
                        let l = a.lerp(b, 0.31);
                        let r = a.lerp(b, 0.425);
                        self.block(t, &[l + n * 0.65, r + n * 0.65, r, l], 10., roof - 4., wall)?;
                    }
                    self.piers(t, &p, 0., roof, 3., 0.55, 1., material::PALE_MASONRY)?;
                    self.block(
                        t,
                        &inset(&p, 0.72),
                        roof,
                        part.top.min(h),
                        material::PALE_MASONRY,
                    )?;
                    self.block(
                        t,
                        &inset(&p, 0.32),
                        part.top.min(h),
                        h,
                        material::PAINTED_METAL,
                    )?;
                    self.belt(t, &p, roof, 1.45, material::PALE_MASONRY);
                }
                _ => (),
            }
            self.block(t, &p, 0., roof, finish)?;
            if let Some(plant) = &part.plant {
                let top = part.top.min(h);
                if top - roof > tol {
                    self.block(t, plant, roof, top, material::PAINTED_METAL)?;
                    if near {
                        for i in 0..3 {
                            let z = roof + (top - roof) * (i as f64 + 1.) / 4.;
                            self.belt(t, plant, z, 0.25, material::GALVANIZED_STEEL);
                        }
                    }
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
