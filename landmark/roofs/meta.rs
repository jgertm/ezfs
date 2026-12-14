//! MPK 20 and 21 have level decks, with courts below and pavilions above.
//! Interpolation across those steps makes a pitched roof out of a flat one.
use super::*;
use material as mat;

#[derive(Deserialize)]
pub(super) struct Campus {
    paths: Vec<Vec<[DVec2; 2]>>,
    square: Vec<DVec2>,
    parking: Vec<Vec<DVec2>>,
    aisles: Vec<[DVec2; 2]>,
    street: Vec<DVec2>,
    sign: DVec2,
    link: Vec<DVec2>,
    shelter: Vec<DVec2>,
}

// Blue-green glass with the regional office occupancy schedule.
const GLASS: u8 = 68;
fn median(mut z: Vec<f64>) -> f64 {
    let i = z.len() / 2;
    *z.select_nth_unstable_by(i, f64::total_cmp).1
}

fn ring(points: &[[f64; 2]], tol: f64) -> Vec<DVec2> {
    let mut simple = shape::simplify(points, tol).unwrap_or_else(|| points.to_vec());
    if shape::signed_area2(&simple) < 0. {
        simple.reverse();
    }
    simple.into_iter().map(DVec2::from_array).collect()
}

fn band(out: &mut Skin, a: DVec2, b: DVec2, lo: f64, hi: f64, m: u8) {
    out.face(
        [a.extend(lo), b.extend(lo), a.extend(hi), b.extend(hi)],
        m,
        a.distance(b) * 0.5,
    );
}

fn strip(out: &mut Skin, a: DVec3, b: DVec3, width: f64, m: u8) {
    let d = (b - a).truncate().normalize_or_zero().perp().extend(0.) * width * 0.5;
    out.face([a - d, b - d, a + d, b + d], m, a.distance(b) * 0.5);
}

fn column(out: &mut Skin, c: DVec2, lo: f64, hi: f64, r: f64) {
    let corners = [DVec2::NEG_X, DVec2::NEG_Y, DVec2::X, DVec2::Y].map(|v| c + v * r);
    for (&a, &b) in edges(&corners) {
        band(out, a, b, lo, hi, mat::FORMED_CONCRETE);
    }
}

fn windows(out: &mut Skin, a: DVec2, b: DVec2, lo: f64, hi: f64, floors: u8, m: u8) {
    let first = out.first_storey(a.extend(lo));
    out.textured_face(
        [a.extend(lo), b.extend(lo), a.extend(hi), b.extend(hi)],
        m,
        a.distance(b) * 0.5,
        false,
        [0., (a.distance(b) / 2.5).round().max(1.) as f32],
        [first, first + f32::from(floors)],
    );
}

impl Roof {
    pub(super) fn deck(&self) -> f64 {
        // A second, high mode on 21 is the equipment enclosure. The
        // valley between it and the planted deck is at about 17 m AGL.
        median(
            self.surface
                .iter()
                .map(|v| v[2] as f64 / 100.)
                .filter(|z| self.kind != Kind::Park || (12. ..17.).contains(&(z - self.base)))
                .collect(),
        )
    }

    // Trace contiguous class-6 cells above the deck. The small isolated
    // islands represent roof lights, the broad ones mechanical penthouses.
    pub(super) fn steps(&self, deck: f64, tol: f64, low: bool) -> Vec<(Vec<DVec2>, f64)> {
        let span = |k: usize| {
            let v = self.surface.iter().map(|p| p[k]);
            let start = v.clone().min().unwrap();
            (start, (v.max().unwrap() - start + 1) as usize)
        };
        let (x, w) = span(0);
        let (y, h) = span(1);
        let mut grid = vec![false; w * h];
        let mut points = vec![];
        for &[i, j, z] in &self.surface {
            let z = z as f64 / 100.;
            let selected = if low { z < deck - 5. } else { z > deck + 1.55 };
            if selected {
                grid[(j - y) as usize * w + (i - x) as usize] = true;
                points.push(((DVec2::new(i as f64, j as f64) + 0.5) * self.cell, z));
            }
        }
        shape::trace(&grid, w, h)
            .into_iter()
            .filter_map(|boundary| {
                let xy = boundary
                    .into_iter()
                    .map(|(i, j)| {
                        [
                            (x as f64 + i as f64) * self.cell,
                            (y as f64 + j as f64) * self.cell,
                        ]
                    })
                    .collect::<Vec<_>>();
                let area = shape::signed_area2(&xy) * 0.5;
                if area
                    < if low {
                        300.
                    } else {
                        16f64.max(if tol > 4. { 8. } else { 2. } * tol * tol)
                    }
                {
                    return None;
                }
                let region = shape::simplify(&xy, tol.clamp(1.6, 10.))?;
                let heights = points
                    .iter()
                    .filter(|(p, _)| inside(&region, *p))
                    .map(|(_, z)| *z)
                    .collect::<Vec<_>>();
                if heights.is_empty() {
                    return None;
                }
                Some((
                    region.into_iter().map(DVec2::from_array).collect(),
                    median(heights),
                ))
            })
            .collect()
    }

    fn exterior(&self, out: &mut Skin, edge: &[DVec2], deck: f64, tol: f64) -> Result<(), String> {
        let park = self.kind == Kind::Park;
        let classic = self.kind == Kind::Classic;
        let garage = self.kind == Kind::Garage;
        // ASLA-NCC, Facebook MPK20: parking at grade under one office.
        // https://asla-ncc.org/portfolio-items/facebook-mpk20/
        // MG McGrath's steel panels and canopies: https://mgmcgrath.com/projects/facebook-mpk20/
        // Estimate the soffit and bay spacing where the roof hides the columns.
        let floor = if park {
            self.base + 4.6
        } else {
            self.base - 1.
        };
        if park {
            out.polygon(&[edge.to_vec()], &|_| floor, mat::CONCRETE, 15.)?;
            out.polygon(&[edge.to_vec()], &|_| self.base + 0.25, mat::ROAD, 15.)?;
        }
        // Four floors at MPK 22, seven full decks over the partial basement
        // at the garage. https://www.truebeck.com/project/facebook-mpk-22/
        let levels = if garage {
            7
        } else if park {
            1
        } else {
            self.storeys.unwrap_or(4)
        };
        for (&a, &b) in edges(edge) {
            let d = b - a;
            let length = d.length();
            let inward = d.normalize_or_zero().perp();
            let count = (length / 10.).ceil() as usize;
            // At distant levels the bands are narrower than a
            // pixel. Keep the office courses in the facade shader.
            if tol > 4. {
                if garage {
                    band(out, a, b, floor, deck, mat::GALVANIZED_STEEL);
                } else {
                    windows(
                        out,
                        a,
                        b,
                        floor,
                        deck,
                        levels,
                        if classic { mat::CIVIC_CASEMENT } else { GLASS },
                    );
                }
                continue;
            }
            if garage {
                for i in 0..levels {
                    let height = floor + (deck - floor) * f64::from(i + 1) / f64::from(levels);
                    band(out, a, b, height - 1.1, height, mat::CONCRETE);
                    band(
                        out,
                        a + inward,
                        b + inward,
                        height - 1.55,
                        height - 1.1,
                        mat::TUNNEL_CONCRETE,
                    );
                    band(
                        out,
                        a + inward,
                        b + inward,
                        height - (deck - floor) / f64::from(levels),
                        height - 1.55,
                        mat::UNLIT_GLAZING,
                    );
                }
            } else if classic {
                classic_wall(out, a, b, self.base, deck, levels);
                continue;
            } else {
                let sill = if park { floor + 0.9 } else { self.base + 0.65 };
                band(out, a, b, floor, sill, mat::FORMED_CONCRETE);
                windows(out, a, b, sill, deck - 0.95, levels, GLASS);
                band(out, a, b, deck - 0.95, deck, mat::CANOPY_METAL);
            }
            for j in 0..count {
                let p = a + d * (j as f64 / count as f64);
                let q = p + d / count as f64;
                if park || garage {
                    column(
                        out,
                        p.lerp(q, 0.5) + inward * 1.2,
                        self.base - 1.,
                        if park { floor } else { deck },
                        0.65,
                    );
                }
                if garage {
                    continue;
                }
                let steel = mat::GALVANIZED_STEEL;
                let u = p - inward * 0.32;
                let v = q - inward * 0.32;
                band(out, u, u + d.normalize() * 0.38, floor, deck, steel);
                if tol < 1. && p.distance(q) > 6. {
                    let (l, r) = if j % 2 == 0 { (u, v) } else { (v, u) };
                    out.face(
                        [
                            l.extend(floor + 0.6),
                            r.extend(deck - 1.4),
                            l.extend(floor + 1.2),
                            r.extend(deck - 0.8),
                        ],
                        steel,
                        4.,
                    );
                }
            }
        }
        Ok(())
    }
}

impl Campus {
    pub(super) fn draw(&self, out: &mut Skin, roofs: &[Roof], tol: f64) -> Result<(), String> {
        let decks = roofs.iter().map(Roof::deck).collect::<Vec<_>>();
        for (i, r) in roofs.iter().enumerate() {
            let deck = decks[i];
            let edge = ring(&r.outline, tol.min(14.));
            let park = r.kind == Kind::Park;
            r.exterior(out, &edge, deck, tol)?;
            let mut cap = vec![edge];
            let mut lawn = vec![];
            if park {
                lawn.push(ring(&r.garden, tol.min(10.)));
                // Keep the internal depression. Low returns along the
                // exterior also include the exposed edges of parking decks.
                let mut courts = vec![];
                for (hole, z) in r.steps(deck, tol, true) {
                    if !hole.iter().all(|p| inside(&r.garden, *p)) {
                        continue;
                    }
                    out.polygon(std::slice::from_ref(&hole), &|_| z, mat::BUFF_STONE, 12.)?;
                    for (&p, &q) in edges(&hole) {
                        windows(out, q, p, z, deck, 1, GLASS);
                    }
                    cap.push(hole.clone());
                    courts.push((hole.iter().map(|p| p.to_array()).collect::<Vec<_>>(), z));
                    lawn.push(hole);
                }
                out.polygon(&lawn, &|_| deck + 0.12, PLANTED_ROOF, 20.)?;
                if tol <= 4. {
                    for &[a, b] in &self.paths[i] {
                        let mid = (a + b) * 0.5;
                        if courts.iter().any(|(hole, _)| inside(hole, mid)) {
                            continue;
                        }
                        strip(
                            out,
                            a.extend(deck + 0.23),
                            b.extend(deck + 0.23),
                            2.6,
                            mat::BUFF_STONE,
                        );
                    }
                }
                for panel in &r.solar {
                    // The solar strip on 21 sits over the raised west end.
                    let xy = panel.iter().map(|v| v.to_array()).collect::<Vec<_>>();
                    let samples = r
                        .surface
                        .iter()
                        .filter_map(|&[x, y, z]| {
                            let p = (DVec2::new(x as f64, y as f64) + 0.5) * r.cell;
                            inside(&xy, p).then_some(z as f64 / 100.)
                        })
                        .collect::<Vec<_>>();
                    let top = if samples.is_empty() {
                        deck
                    } else {
                        median(samples)
                    };
                    out.polygon(
                        std::slice::from_ref(panel),
                        &|_| top + 0.4,
                        mat::PHOTOVOLTAIC,
                        10.,
                    )?;
                }
                r.details(
                    out,
                    |p| {
                        courts
                            .iter()
                            .find(|(hole, _)| inside(hole, p))
                            .map_or(deck, |(_, z)| *z)
                    },
                    tol,
                );
            }
            let finish = match r.kind {
                Kind::Garage => mat::PHOTOVOLTAIC,
                Kind::Classic if r.storeys == Some(2) => mat::CIVIC_COPPER,
                Kind::Classic => mat::REGIONAL_ROOF + 1,
                _ => mat::CANOPY_METAL,
            };
            out.polygon(&cap, &|_| deck, finish, 20.)?;
            if r.kind == Kind::Classic {
                if tol <= 6.4 {
                    r.classic_roof(out, deck, tol)?;
                }
                continue;
            }
            if tol < 20. {
                for (ridge, z) in r.steps(deck, tol, false) {
                    let area = edges(&ridge)
                        .map(|(a, b)| a.perp_dot(*b))
                        .sum::<f64>()
                        .abs()
                        * 0.5;
                    let skylight = park && area < 115.;
                    for (&a, &b) in edges(&ridge) {
                        if tol <= 4. && park && !skylight && z - deck > 3. {
                            windows(out, a, b, deck, z - 0.45, 1, GLASS);
                            band(out, a, b, z - 0.45, z, mat::PALE_ROOF_SHEETS);
                        } else {
                            band(out, a, b, deck, z, mat::GALVANIZED_STEEL);
                        }
                    }
                    out.polygon(
                        &[ridge],
                        &|_| z,
                        if skylight {
                            mat::GLAZING
                        } else {
                            mat::PALE_ROOF_SHEETS
                        },
                        8.,
                    )?;
                }
            }
        }
        let grade = roofs[4].base;
        for lot in &self.parking {
            let simplified;
            let boundary = if tol > 4. {
                simplified = ring(
                    &lot.iter().map(|p| p.to_array()).collect::<Vec<_>>(),
                    tol.min(12.),
                );
                &simplified
            } else {
                lot
            };
            out.polygon(
                std::slice::from_ref(boundary),
                &|_| grade + 0.23,
                mat::ROAD,
                25.,
            )?;
        }
        if tol <= 4. {
            // Approximate stall divisions along surveyed aisle axes. Test
            // both ends so the paint never crosses the outer kerb.
            let lots: Vec<Vec<_>> = self
                .parking
                .iter()
                .map(|r| r.iter().map(|p| p.to_array()).collect())
                .collect();
            for &[a, b] in &self.aisles {
                let d = (b - a).normalize_or_zero();
                let z = grade + 0.3;
                strip(out, a.extend(z), b.extend(z), 5.6, mat::BALLAST);
                if tol > 1. {
                    continue;
                }
                for j in 1..(a.distance(b) / 2.8) as usize {
                    let p = a + d * (j as f64 * 2.8);
                    for side in [-1., 1.] {
                        let q = p + side * d.perp() * 3.;
                        let end = q + side * d.perp() * 4.7;
                        if lots.iter().any(|r| inside(r, q) && inside(r, end)) {
                            strip(out, q.extend(z), end.extend(z), 0.15, mat::MARKING_WHITE);
                        }
                    }
                }
            }
        }
        out.polygon(
            std::slice::from_ref(&self.square),
            &|_| grade + 0.65,
            mat::TERRACOTTA,
            18.,
        )?;
        for pair in self.street.windows(2) {
            strip(
                out,
                pair[0].extend(grade + 0.55),
                pair[1].extend(grade + 0.55),
                13.,
                mat::BUFF_STONE,
            );
        }
        if tol <= 4. {
            for (&a, &b) in edges(&self.shelter) {
                band(out, a, b, decks[0], decks[0] + 3., mat::ARENA_GLASS);
            }
            out.polygon(
                std::slice::from_ref(&self.shelter),
                &|_| decks[0] + 3.,
                mat::LIGHT_MEMBRANE,
                6.,
            )?;
            self.gate(out, grade);
        }
        // At the coarsest level even the gap between decks spans only one pixel.
        if tol > 20. {
            return Ok(());
        }
        // Estimate the ramp grade from the adjacent levels. The central
        // cycle bridge across Bayfront remains in the regional bridge set.
        let start = decks[2] - 11.;
        let end = roofs[1].base + 5.5;
        let at = |p: DVec2| {
            p.extend(
                start
                    + (end - start) * p.distance(self.link[0])
                        / self.link[0].distance(*self.link.last().unwrap()),
            )
        };
        for pair in self.link.windows(2) {
            let [a, b] = [at(pair[0]), at(pair[1])];
            strip(out, a, b, 6., mat::CONCRETE);
            for side in [-1., 1.] {
                let v = (b - a).truncate().normalize().perp().extend(0.) * side * 3.;
                out.face(
                    [a + v, b + v, a + v + DVec3::Z * 1.4, b + v + DVec3::Z * 1.4],
                    mat::PAINTED_METAL,
                    5.,
                );
            }
        }
        // The garage and office are connected on three levels.
        // https://forell.com/projects/facebook-mpk-22
        for floor in 1..=3 {
            let z = roofs[2].base + (decks[2] - roofs[2].base) * floor as f64 / 4.;
            let a = DVec3::new(-988., 74., z);
            let b = DVec3::new(-951., 70., z);
            strip(out, a, b, 5., mat::CONCRETE);
            for y in [-2.5, 2.5] {
                band(
                    out,
                    a.truncate() + DVec2::Y * y,
                    b.truncate() + DVec2::Y * y,
                    z,
                    z + 1.2,
                    mat::CANOPY_METAL,
                );
            }
        }
        Ok(())
    }

    fn gate(&self, out: &mut Skin, grade: f64) {
        // Historic blue thumb, without the lettering. Estimated proportions.
        let at = |x: f64, z: f64| self.sign.extend(grade) + DVec3::new(x, 0., z);
        out.face(
            [at(-3.8, 0.), at(3.8, 0.), at(-3.8, 3.6), at(3.8, 3.6)],
            mat::PALE_MASONRY,
            4.,
        );
        for [x, y, u, v] in [
            [-1.7, 0.7, -1., 2.],
            [-0.9, 0.7, 1.5, 2.1],
            [-0.85, 2., -0.25, 2.6],
            [-0.45, 2.5, 0.06, 3.1],
        ] {
            out.face(
                [at(x, y), at(u, y), at(x, v), at(u, v)].map(|p| p - DVec3::Y * 0.08),
                73, // Blue sign enamel in materials.wgsl
                1.,
            );
        }
    }
}

// The paired low wings have dark grey-green roofs. The three-storey
// elbows have pale roofs with long, rectangular mechanical enclosures.
// https://www.businessinsider.com/facebooks-disneyland-inspired-campus-2013-10
// https://www.setteb.it/e-ufficiale-facebook-si-trasferisce-nellex-sede-di-sun-10568
impl Roof {
    fn classic_roof(&self, out: &mut Skin, deck: f64, tol: f64) -> Result<(), String> {
        // Centreline picks from the 2 m class-6 grid, measured from the
        // start of the longest OSM side, along and left of that side.
        // A pair follows the two wings, or the two legs of an L.
        let runs: &[[f64; 4]] = match self.way {
            Some(149388080) => &[[20., -14., 20., -54.], [-33., -30., -38., -70.]],
            Some(28571492) => &[[-1., -54., -1., -31.]],
            Some(28571486) => &[[0., -19., 61., -19.], [53., -27., 53., -53.]],
            Some(28571487) => &[[-4., -19., 59., -19.], [4., -27., 4., -53.]],
            Some(149388083) => &[[0., -19., 50., -19.], [-6., -72., 36., -78.]],
            Some(28571488) => &[[14., -19., 84., -19.], [76., -11., 76., 34.]],
            Some(28571490) => &[[5., -19., 76., -19.], [68., -27., 68., -73.]],
            Some(28571489) => &[[3., -19., 44., -19.], [17., -72., 58., -78.]],
            _ => &[],
        };
        let outline = self
            .outline
            .iter()
            .copied()
            .map(DVec2::from_array)
            .collect::<Vec<_>>();
        let (&origin, &end) = edges(&outline)
            .max_by(|(a, b), (c, d)| a.distance_squared(**b).total_cmp(&c.distance_squared(**d)))
            .unwrap();
        let u = (end - origin).normalize();
        let at = |x, y| origin + u * x + u.perp() * y;
        for &[x, y, x1, y1] in runs {
            let a = at(x, y);
            let b = at(x1, y1);
            let dir = (b - a).normalize();
            let right = dir.perp();
            // Dark screen, pale equipment pad, then individual banks of
            // air handlers. Estimate widths from the repeated cross-section.
            strip(
                out,
                a.extend(deck + 0.15),
                b.extend(deck + 0.15),
                16.,
                mat::REGIONAL_ROOF + 4,
            );
            strip(
                out,
                (a + dir).extend(deck + 0.26),
                (b - dir).extend(deck + 0.26),
                13.8,
                mat::REGIONAL_ROOF + 1,
            );
            if tol > 4. {
                continue;
            }
            let n = (a.distance(b) / 8.).round() as usize;
            for j in 0..n {
                let c = a.lerp(b, (j as f64 + 0.5) / n as f64);
                let half = a.distance(b) / n as f64 * 0.4;
                let mut values = self
                    .surface
                    .iter()
                    .filter_map(|&[x, y, z]| {
                        let v = (DVec2::new(x as f64, y as f64) + 0.5) * self.cell - c;
                        (v.dot(dir).abs() <= half && v.dot(right).abs() <= 6.)
                            .then_some(z as f64 / 100.)
                    })
                    .collect::<Vec<_>>();
                if values.is_empty() {
                    continue;
                }
                let k = values.len() * 3 / 4;
                let top = *values.select_nth_unstable_by(k, f64::total_cmp).1;
                if top < deck + 0.65 {
                    continue;
                }
                let along = dir * half;
                let side = right * 4.2;
                let corners = [
                    c - along - side,
                    c + along - side,
                    c + along + side,
                    c - along + side,
                ];
                for (&p, &q) in edges(&corners) {
                    band(out, p, q, deck + 0.26, top, mat::GALVANIZED_STEEL);
                }
                out.polygon(&[corners.to_vec()], &|_| top, mat::PALE_ROOF_SHEETS, 4.)?;
                strip(
                    out,
                    (c - side * 0.75).extend(top + 0.1),
                    (c + side * 0.75).extend(top + 0.1),
                    half,
                    mat::METAL_ROOF,
                );
            }
            // Low hipped end caps at the outside ends of paired wings.
            if self.storeys == Some(2) && a.distance(b) > 32. {
                for (p, d) in [(a, -dir), (b, dir)] {
                    let crest = p + d * 7.;
                    let z = deck + 2.1;
                    for sign in [-1., 1.] {
                        let v = right * sign;
                        out.face(
                            [
                                (p + v * 18.).extend(deck + 0.1),
                                (p + v * 8.).extend(deck + 0.1),
                                (crest + v * 12.).extend(z),
                                (crest + v * 8.).extend(z),
                            ],
                            mat::CIVIC_COPPER,
                            6.,
                        );
                    }
                    strip(
                        out,
                        p.extend(deck + 0.1),
                        crest.extend(z),
                        16.,
                        mat::CIVIC_COPPER,
                    );
                    out.face(
                        [
                            (crest - right * 12.).extend(z),
                            (crest + right * 12.).extend(z),
                            (p + d * 12. - right * 18.).extend(deck + 0.1),
                            (p + d * 12. + right * 18.).extend(deck + 0.1),
                        ],
                        mat::CIVIC_COPPER,
                        8.,
                    );
                }
            }
        }
        Ok(())
    }
}

// Alpha Restoration's photographs 2, 11, 20 and 24 show cream stucco,
// terracotta, ochre and blue panels with pale frames and projecting shades.
// https://alpharestoration.com/project/facebook-menlo-park/
// Panel boundaries and the colour assignment to each elevation are estimates.
fn classic_wall(out: &mut Skin, a: DVec2, b: DVec2, base: f64, deck: f64, levels: u8) {
    let n = (a.distance(b) / 13.).round().max(1.) as usize;
    band(out, a, b, base - 1., base + 0.8, mat::COLUSA_STONE);
    band(out, a, b, deck - 0.45, deck, mat::PALE_MASONRY);
    let dir = (b - a).normalize_or_zero();
    for j in 0..n {
        let p = a.lerp(b, j as f64 / n as f64);
        let q = a.lerp(b, (j + 1) as f64 / n as f64);
        let accent = match (j, levels) {
            (0, 2) => mat::TERRACOTTA,
            (2, 2) => mat::SKY_BLUE_ROOF,
            (3, 2) => 63, // Ochre paint
            (0, 3) => mat::TERRACOTTA,
            _ => 66, // Pale stucco
        };
        let inset = if n > 1 { dir * 1.7 } else { DVec2::ZERO };
        if n > 1 {
            band(out, p, p + inset, base + 0.8, deck - 0.45, accent);
            band(out, q - inset, q, base + 0.8, deck - 0.45, accent);
        }
        windows(
            out,
            p + inset,
            q - inset,
            base + 0.8,
            deck - 0.45,
            levels,
            if j == 0 && levels == 2 {
                mat::WING_WINDOWS
            } else if j % 3 == 1 {
                GLASS
            } else {
                mat::CIVIC_CASEMENT
            },
        );
        if n > 1 {
            strip(
                out,
                (p + inset).extend(deck - 0.6),
                (q - inset).extend(deck - 0.6),
                2.,
                mat::PALE_MASONRY,
            );
        }
    }
}
