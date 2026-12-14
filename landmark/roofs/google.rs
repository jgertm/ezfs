//! Fit each side of a clerestory or a terrace independently. In a common
//! grid the two skins can share a plan edge without sharing a height.
use super::*;

// SF Bay-Delta 2025, class 6. Project adjacent 2 m cells with a height
// difference over 2.65 m onto the two axes. The strongest periodic
// component gives the angle, spacing and phase of the breaks. Coordinates
// are relative to the survey origin (mean of the first OSM outline).
// The event centre has no repeated breaks. Use a single patch there.
struct Grid {
    axis: DVec2,
    phase: DVec2,
    pitch: f64,
    terrace: bool,
}

impl Grid {
    fn new(roof: &Roof) -> Result<Self, String> {
        let (angle, pitch, x, y): (f64, _, _, _) = match roof.way {
            Some(741753434) => (-29.5, 32.6, 4.3, -12.5),
            Some(821621412) => (-33.25, 39.1, -15.2, -4.2),
            Some(821621411) => (-62.5, 38.7, -10.4, -6.8),
            Some(821621414) => (0., 80., 86., -135.),
            Some(1313390124) => (-15., 21.5, 0., 2.),
            Some(1313390490) => (-15., 21.5, 261.75, 2.),
            _ => return Err("no measured bay grid".into()),
        };
        Ok(Self {
            axis: DVec2::from_angle(angle.to_radians()),
            pitch,
            phase: DVec2::new(x, y),
            terrace: roof.kind == Kind::Terraces,
        })
    }
    fn local(&self, p: DVec2) -> DVec2 {
        (DVec2::new(self.axis.dot(p), self.axis.perp_dot(p)) - self.phase) / self.pitch
    }
    fn point(&self, q: DVec2) -> DVec2 {
        self.axis.rotate(q * self.pitch + self.phase)
    }
    // BIG shows switchbacks (https://css.big.dk/projects/google-caribbean-3648).
    // The class 6 profiles meet at alternate ends, mirrored across the
    // channel. Keep both sides of the walk at the same height there.
    fn turn(&self, row: i32) -> f64 {
        if (row % 2 == 0) == (self.phase.x == 0.) {
            1.
        } else {
            -1.
        }
    }
    fn path(&self, x: f64, row: i32, y: f64) -> bool {
        let side = if y > 0.84 {
            self.turn(row + 1)
        } else {
            self.turn(row)
        };
        if (0.72..0.84).contains(&y) {
            x.abs() < 2.625
        } else {
            (2.5..2.625).contains(&(x * side)) && (row > -2 || y > 0.84)
        }
    }
    // Sample just inside the patch, away from mixed returns on glass.
    // Along a terrace the slope continues across the full width.
    fn height(&self, field: &Heights, q: DVec2, bay: DVec2) -> f64 {
        let margin = DVec2::new(if self.terrace { 0. } else { 2.1 }, 2.1) / self.pitch;
        let centre = self.point(q.clamp(bay + margin, bay + DVec2::ONE - margin));
        if self.terrace {
            let row = q.y.round() as i32;
            if (q.y - row as f64).abs() < 1e-7
                && (-1..=2).contains(&row)
                && (2.5 - 1e-7..=2.625 + 1e-7).contains(&(q.x * self.turn(row)))
            {
                return field.at(self.point(q));
            }
            return field.at(centre);
        }
        // A tilted plane through nearby cells filters the sawtooth from
        // sampling on a rotated lattice. Fit only cells on this side of
        // the glass. At an eave, fall back to the measured edge height
        // if the available samples cannot constrain the slope.
        let p = self.point(q);
        let cell = (p / field.cell).floor().as_ivec2();
        let mut normal = glam::DMat3::ZERO;
        let mut rhs = DVec3::ZERO;
        for x in cell.x - 4..=cell.x + 4 {
            for y in cell.y - 4..=cell.y + 4 {
                let Some(&z) = field.samples.get(&(x, y)) else {
                    continue;
                };
                let point = (DVec2::new(x as f64, y as f64) + 0.5) * field.cell;
                let local = self.local(point) - bay;
                let d = point - p;
                if local.min_element() < 0.035
                    || local.max_element() > 0.965
                    || d.length_squared() >= 64.
                {
                    continue;
                }
                let row = d.extend(1.);
                let weight = (1. - d.length_squared() / 64.).powi(2);
                normal += glam::DMat3::from_cols(row * d.x, row * d.y, row) * weight;
                rhs += row * (weight * z);
            }
        }
        if normal.determinant() > 1. {
            let plane = normal.inverse() * rhs;
            if plane.truncate().length() < 1. && plane.z.is_finite() {
                return plane.z;
            }
        }
        field.at(centre)
    }
}

// Use a different part of the occupied-pane pattern for each facade.
// A repeated origin on the short segments lights whole strips at once.
fn glass(out: &mut Skin, points: [DVec3; 4]) {
    let [a, b, c, d] = points;
    let length = a.distance(b);
    let first = out.first_storey(a);
    let floors = ((c.z + d.z - a.z - b.z) / 9.).round().max(1.);
    out.textured_face(
        points,
        material::CAMPUS_CURTAIN,
        length * 0.5,
        false,
        [0., (length / 2.6).round().max(1.) as f32],
        [first, first + floors as f32],
    );
}

// A solar array is one planar group. Trace the high roof returns
// separately so that interpolation over equipment cannot tear the array.
pub(super) fn deck(roof: &Roof, out: &mut Skin, ring: &[DVec2], tol: f64) -> Result<(), String> {
    let z = roof.deck();
    out.polygon(&[ring.to_vec()], &|_| z, PALE_SHEET, 25.)?;
    for (&a, &b) in edges(ring) {
        let base = roof.base - landmark_format::mesh::EMBED;
        glass(
            out,
            [a.extend(base), b.extend(base), a.extend(z), b.extend(z)],
        );
    }
    let panels: Vec<Vec<_>> = roof
        .solar
        .iter()
        .map(|panel| panel.iter().map(|p| p.to_array()).collect())
        .collect();
    if tol < 3. {
        for (edge, top) in roof.steps(z, tol, false) {
            let mid = edge.iter().sum::<DVec2>() / edge.len() as f64;
            if panels.iter().any(|p| inside(p, mid)) {
                continue;
            }
            for (&a, &b) in edges(&edge) {
                out.face(
                    [a.extend(z), b.extend(z), a.extend(top), b.extend(top)],
                    material::CANOPY_METAL,
                    5.,
                );
            }
            out.polygon(&[edge], &|_| top, material::REGIONAL_ROOF + 1, 10.)?;
        }
    }
    for points in panels {
        let simplified = if tol < 1. {
            Some(points)
        } else {
            shape::simplify(&points, tol)
        };
        if let Some(poly) = simplified {
            let vertices = poly.into_iter().map(DVec2::from_array).collect();
            out.polygon(&[vertices], &|_| z + 0.2, material::PHOTOVOLTAIC, 10.)?;
        }
    }
    Ok(())
}

pub(super) fn draw(
    roof: &Roof,
    out: &mut Skin,
    ring: &[DVec2],
    field: &Heights,
    tol: f64,
) -> Result<(), String> {
    let g = Grid::new(roof)?;
    // Beyond the range of the individual landings, keep the planted
    // slope between the low north edge and the high south edge.
    if g.terrace && tol >= 10. {
        let base = roof.base - landmark_format::mesh::EMBED;
        out.polygon(&[ring.to_vec()], &|p| field.at(p), PLANTED_ROOF, g.pitch)?;
        for (&a, &b) in edges(ring) {
            glass(
                out,
                [
                    a.extend(base),
                    b.extend(base),
                    a.extend(field.at(a)),
                    b.extend(field.at(b)),
                ],
            );
        }
        return Ok(());
    }
    // When the clerestories are subpixel, connect the surveyed eaves
    // directly to the central high point. Keep the same metallic finish.
    if !g.terrace && tol >= 10. {
        let centre = ring.iter().copied().sum::<DVec2>() / ring.len() as f64;
        let peak = centre.extend(field.at(centre));
        let base = roof.base - landmark_format::mesh::EMBED;
        for (&a, &b) in edges(ring) {
            let (u, v) = (a.extend(field.at(a)), b.extend(field.at(b)));
            out.face_with_tip([u, v, peak, peak], material::DRAGONSCALE, g.pitch, true);
            glass(out, [a.extend(base), b.extend(base), u, v]);
        }
        return Ok(());
    }
    let outline: Vec<_> = ring.iter().map(|&p| g.local(p)).collect();
    let lo = outline
        .iter()
        .copied()
        .reduce(DVec2::min)
        .unwrap()
        .floor()
        .as_ivec2();
    let hi = outline
        .iter()
        .copied()
        .reduce(DVec2::max)
        .unwrap()
        .ceil()
        .as_ivec2();
    // Each level keeps the complete grid, including all the glass seams.
    let n = if tol < 1. {
        8
    } else if tol < 2. {
        6
    } else if tol < 5. {
        2
    } else {
        1
    };
    let cuts: Vec<_> = (0..=n).map(|i| i as f64 / n as f64).collect();
    // The mapped paths end at grade. Estimate a continuous walk near
    // the north edge of each planted ramp, reversing at alternate ends.
    let rows = if g.terrace && tol < 3. {
        vec![0., 0.25, 0.5, 0.72, 0.84, 1.]
    } else {
        cuts.clone()
    };
    for j in lo.y..hi.y {
        for i in lo.x..hi.x {
            let bay = DVec2::new(i.into(), j.into());
            let mut columns = cuts.clone();
            if g.terrace && tol < 3. && matches!(i, -3 | 2) {
                columns.extend([0.5, if i == 2 { 0.625 } else { 0.375 }]);
                columns.sort_by(f64::total_cmp);
                columns.dedup();
            }
            for x in columns.windows(2) {
                for y in rows.windows(2) {
                    let rect =
                        [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(a, b)| bay + DVec2::new(x[a], y[b]));
                    let piece = clipped(&outline, &rect);
                    if piece.len() < 3 {
                        continue;
                    }
                    let lift = |q: DVec2, b: DVec2| {
                        g.point(q)
                            .extend(g.height(field, q, b).max(roof.base + 0.3))
                    };
                    let points: Vec<_> = piece.iter().map(|&q| lift(q, bay)).collect();
                    let finish = if !g.terrace {
                        material::DRAGONSCALE
                    } else if j < -2 {
                        material::CANOPY_METAL
                    } else if tol < 3.
                        && g.path(bay.x + (x[0] + x[1]) * 0.5, j, (y[0] + y[1]) * 0.5)
                    {
                        material::PALE_MASONRY
                    } else {
                        PLANTED_ROOF
                    };
                    let reach = g.pitch * 0.5;
                    if let [a, b, c, d] = points[..] {
                        out.face([a, b, d, c], finish, reach);
                    } else {
                        for t in points[1..].windows(2) {
                            out.face_with_tip([points[0], t[0], t[1], t[1]], finish, reach, true);
                        }
                    }
                    for (k, (&p, &q)) in edges(&piece).enumerate() {
                        let a = points[k];
                        let b = points[(k + 1) % points.len()];
                        if a.truncate().distance(b.truncate()) < 0.001 {
                            continue;
                        }
                        let mid = (p + q) * 0.5;
                        let side = (q - p).normalize().perp();
                        let boundary = edges(&outline).any(|(&u, &v)| {
                            let d = v - u;
                            mid.distance(
                                u + d * ((mid - u).dot(d) / d.length_squared()).clamp(0., 1.),
                            ) < 1e-7
                        });
                        if boundary {
                            let base = roof.base - landmark_format::mesh::EMBED;
                            glass(
                                out,
                                [a.truncate().extend(base), b.truncate().extend(base), a, b],
                            );
                            continue;
                        }
                        // Only the positive edge owns the seam.
                        let next = (mid - side * 1e-6).floor();
                        if next.y > bay.y || (!g.terrace && next.x > bay.x) {
                            let c = lift(p, next);
                            let d = lift(q, next);
                            let face = if a.z + b.z > c.z + d.z {
                                [c, d, a, b]
                            } else {
                                [b, a, d, c]
                            };
                            glass(out, face);
                        }
                    }
                }
            }
        }
    }
    if g.terrace && tol < 5. {
        roof.details(
            out,
            |p| {
                let q = g.local(p);
                g.height(field, q, q.floor())
            },
            tol,
        );
    }
    Ok(())
}

#[derive(Deserialize)]
pub(super) struct Courtyard {
    plaza: Vec<DVec2>,
    sand: Vec<DVec2>,
    walks: Vec<[DVec2; 2]>,
}

impl Courtyard {
    pub(super) fn draw(&self, out: &mut Skin, grade: f64, tol: f64) -> Result<(), String> {
        if tol > 10. {
            return Ok(());
        }
        // Allow for the difference between the office grade and the
        // regional terrain, as at Hacker Square.
        out.polygon(
            std::slice::from_ref(&self.plaza),
            &|_| grade + 0.6,
            material::TERRACOTTA,
            16.,
        )?;
        out.polygon(
            std::slice::from_ref(&self.sand),
            &|_| grade + 0.55,
            material::BUFF_STONE,
            10.,
        )?;
        if tol < 4. {
            for &[a, b] in &self.walks {
                let d = (b - a).normalize().perp() * 1.4;
                out.face(
                    [a - d, b - d, a + d, b + d].map(|p| p.extend(grade + 0.45)),
                    material::FORMED_CONCRETE,
                    a.distance(b) * 0.5,
                );
            }
        }
        Ok(())
    }
}
