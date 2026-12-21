//! A surface fitted to classified roof returns, clipped to the mapped eaves.
//! Sample a triangular lattice at each level. Every panel and the top of
//! every adjoining wall use the same plane. Glazing replaces roof material
//! within its measured outline without a second coplanar surface.
mod google;
mod meta;
use building::shape;
use glam::{DVec2, DVec3};
use landmark_format::{
    mesh::{Model, Ring, Sweep, Template, TemplateVertex, material},
    plan::{Plan, inside},
};
use serde::Deserialize;
use std::collections::BTreeMap;

// Finish rows in render/shaders/materials.wgsl. Reflecting glass, skylights
// and the lit subset of facade panes each retain their own surveyed footprint.
const PLANTED_ROOF: u8 = 57;
const PALE_SHEET: u8 = 58;
const DARK_FACADE: u8 = 61;
const OCCUPIED_FACADE: u8 = 62;

#[derive(Deserialize)]
pub struct Survey {
    pub name: String,
    pub attribution: Vec<String>,
    pub plan: Plan,
    roofs: Vec<Roof>,
    campus: Option<meta::Campus>,
    courtyard: Option<google::Courtyard>,
    pub shadow_level: Option<usize>,
    #[serde(default)]
    shells: Vec<Shell>,
}
#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Facets,
    Googleplex,
    Dragonscale,
    Terraces,
    Park,
    Tower,
    Garage,
    Classic,
    Membrane,
    Intake,
    MetalShell,
    Living,
    Depot,
}
#[derive(Deserialize)]
struct Hall {
    axis: DVec2,
    ends: [f64; 2],
}
#[derive(Deserialize)]
struct Roof {
    way: Option<i64>,
    storeys: Option<u8>,
    hall: Option<Hall>,
    /// Direction from the hall towards a glazed street frontage, east and north.
    glazed_front: Option<DVec2>,
    window_spacing: Option<DVec2>,
    outline: Vec<[f64; 2]>,
    garden: Vec<[f64; 2]>,
    #[serde(default)]
    garden_holes: Vec<Vec<[f64; 2]>>,
    base: f64,
    pitch: f64,
    kind: Kind,
    #[serde(default)]
    wall_material: Option<u8>,
    #[serde(default)]
    roof_material: Option<u8>,
    #[serde(default)]
    roof_only: bool,
    cell: f64,
    inlet: Vec<f64>,
    solar: Vec<Vec<DVec2>>,
    surface: Vec<[i32; 3]>,
    windows: Vec<Vec<DVec2>>,
    canopy: Vec<(DVec2, f64)>,
    collars: Vec<(DVec2, Vec<[f64; 2]>)>,
    seating: Vec<(Vec<DVec2>, DVec2, f64)>,
}
struct Skin {
    model: Model,
    plan: Plan,
}
impl Skin {
    /// The number of a facade's first storey: whole, so the panes stay
    /// where they are, and from `noise` of the face's corner, in
    /// decimetres of ECEF, so that each face has its own lit windows
    /// (`OCCUPIED`, landmark.wgsl, hashes the bay and the storey).
    fn first_storey(&self, corner: DVec3) -> f32 {
        let at = (self.plan.position(corner) * 10.).round().as_i64vec3();
        let words = [at.x, at.y, at.z].map(|v| v as u32);
        (noise::xxh32(noise::BUILDING_WINDOWS.key().0, &words) % 4096) as f32
    }

    fn face(&mut self, points: [DVec3; 4], mat: u8, extent: f64) {
        self.face_with_tip(points, mat, extent, false);
    }

    fn face_with_tip(&mut self, points: [DVec3; 4], mat: u8, extent: f64, tip: bool) {
        self.textured_face(points, mat, extent, tip, [0.; 2], [0.; 2]);
    }

    fn textured_face(
        &mut self,
        points: [DVec3; 4],
        mat: u8,
        extent: f64,
        tip: bool,
        bays: [f32; 2],
        floors: [f32; 2],
    ) {
        let [a, b, c, d] = points.map(|p| self.plan.position(p) - self.model.origin);
        let Some(axis) = (b - a).try_normalize() else {
            return;
        };
        let Some(normal) = (b - a).cross(c + d - a - b).try_normalize() else {
            return;
        };
        let ring = |p: DVec3, q: DVec3, along| {
            let width = p.distance(q) * 0.5;
            let half = width.max(extent);
            let k = (width / half) as f32;
            Ring {
                anchor: ((p + q) * 0.5).as_vec3(),
                right: (q - p).try_normalize().unwrap_or(axis).as_vec3(),
                up: normal.as_vec3(),
                half: [half as f32; 2],
                along,
                light: 1.,
                shape: vec![[-k, 0.], [k, 0.]],
                sky: vec![],
            }
        };
        let template = self
            .model
            .templates
            .iter()
            .position(|t| {
                t.vertices[0].material == mat
                    && t.vertices[0].across == bays[0]
                    && t.vertices[1].across == bays[1]
            })
            .unwrap_or_else(|| {
                self.model.templates.push(Template {
                    vertices: [-1., 1.]
                        .map(|u| TemplateVertex {
                            u,
                            v: 0.,
                            normal: [0., 1., 0.],
                            material: mat,
                            light: 1.,
                            across: bays[usize::from(u > 0.)],
                        })
                        .to_vec(),
                    edges: vec![[0, 1]],
                });
                self.model.templates.len() - 1
            });
        let mut end = ring(c, d, floors[1]);
        if tip {
            end.half = [0.; 2];
        }
        self.model.sweeps.push(Sweep {
            template: template as u16,
            reach: extent as f32,
            rings: vec![ring(a, b, floors[0]), end],
        });
    }
    fn windows(&mut self, points: [DVec3; 4], finish: u8, spacing: DVec2) {
        let length = points[0].distance(points[1]);
        let height = (points[2].z + points[3].z - points[0].z - points[1].z) / 2.;
        self.textured_face(
            points, finish, length * 0.5, false,
            [0., (length / spacing.x).round().max(1.) as f32],
            [0., (height / spacing.y).round().max(1.) as f32],
        );
    }
    fn polygon(
        &mut self,
        rings: &[Vec<DVec2>],
        z: &impl Fn(DVec2) -> f64,
        mat: u8,
        extent: f64,
    ) -> Result<(), String> {
        let xy = rings
            .iter()
            .map(|r| r.iter().map(|p| p.to_array()).collect())
            .collect::<Vec<_>>();
        let vertices = rings.iter().flatten().collect::<Vec<_>>();
        for t in shape::triangulate(&xy)?.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| {
                let p = *vertices[i as usize];
                p.extend(z(p))
            });
            self.face([a, b, c, c], mat, extent);
        }
        Ok(())
    }
}
fn edges<T>(v: &[T]) -> impl Iterator<Item = (&T, &T)> {
    v.iter().zip(v.iter().cycle().skip(1))
}
fn clipped(poly: &[DVec2], tri: &[DVec2]) -> Vec<DVec2> {
    let mut out = poly.to_vec();
    for (&a, &b) in edges(tri) {
        let old = std::mem::take(&mut out);
        let side = |p| (b - a).perp_dot(p - a);
        for (&p, &q) in edges(&old) {
            let (dp, dq) = (side(p), side(q));
            if (dp > 0.) != (dq > 0.) {
                out.push(p.lerp(q, dp / (dp - dq)));
            }
            if dq > 0. {
                out.push(q);
            }
        }
    }
    out
}
struct Heights {
    cell: f64,
    samples: BTreeMap<(i32, i32), f64>,
}
impl Heights {
    fn at(&self, p: DVec2) -> f64 {
        let centre = p / self.cell - DVec2::splat(0.5);
        let x = centre.x.round() as i32;
        let y = centre.y.round() as i32;
        // Outside a clipped panel use its nearest measured eave. The local
        // inverse-distance fit also spans small gaps where glass reflects away.
        for r in [1, 3, 8, 18] {
            let (mut sum, mut weights) = (0., 0.);
            for i in x - r..=x + r {
                for j in y - r..=y + r {
                    if let Some(&h) = self.samples.get(&(i, j)) {
                        let w = 1.
                            / (0.05 + centre.distance_squared(DVec2::new(i as f64, j as f64)))
                                .powi(2);
                        sum += w * h;
                        weights += w;
                    }
                }
            }
            if weights > 0. {
                return sum / weights;
            }
        }
        self.samples
            .iter()
            .min_by(|((x, y), _), ((i, j), _)| {
                centre
                    .distance_squared(DVec2::new(*x as f64, *y as f64))
                    .total_cmp(&centre.distance_squared(DVec2::new(*i as f64, *j as f64)))
            })
            .map(|(_, h)| *h)
            .unwrap()
    }
}
impl Roof {
    /// Start with the mapped eaves. Insert a lidar cell centre only when the
    /// interpolated plane misses its measured elevation by more than this
    /// level's tolerance. Flat roofs and pitched wings need few triangles.
    fn depot(
        &self,
        out: &mut Skin,
        boundary: &[DVec2],
        field: &Heights,
        tol: f64,
    ) -> Result<(), String> {
        let mut corners = vec![];
        for (&a, &b) in edges(boundary) {
            let n = (a.distance(b) / field.cell).ceil().max(1.) as usize;
            let eave: Vec<_> = (0..=n)
                .map(|i| {
                    let p = a.lerp(b, i as f64 / n as f64);
                    p.extend(field.at(p))
                })
                .collect();
            let mut runs = vec![(0, n)];
            while let Some((lo, hi)) = runs.pop() {
                let height = |i: usize| {
                    eave[lo].z + (eave[hi].z - eave[lo].z) * (i - lo) as f64 / (hi - lo) as f64
                };
                let worst = (lo + 1..hi)
                    .map(|i| (i, (eave[i].z - height(i)).abs()))
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((i, _)) = worst.filter(|r| r.1 > tol) {
                    runs.extend([(i, hi), (lo, i)]);
                } else {
                    corners.push(eave[lo]);
                }
            }
        }
        let ring: Vec<_> = corners.iter().map(|p| p.truncate().to_array()).collect();
        let mut cells: Vec<_> = field
            .samples
            .iter()
            .map(|(&(x, y), &z)| {
                ((DVec2::new(x as f64, y as f64) + DVec2::splat(0.5)) * field.cell).extend(z)
            })
            .collect();
        cells.extend_from_slice(&corners);
        let coordinates = |[a, b, c]: [DVec3; 3], p: DVec3| {
            let ab = (b - a).truncate();
            let ac = (c - a).truncate();
            let d = (p - a).truncate();
            let area = ab.perp_dot(ac);
            let u = d.perp_dot(ac) / area;
            let v = ab.perp_dot(d) / area;
            [1. - u - v, u, v]
        };
        let fit = |triangle: [DVec3; 3]| {
            let mut split = None;
            let mut worst = tol;
            for &p in &cells {
                let weights = coordinates(triangle, p);
                if weights.iter().any(|&w| w < -1e-9) {
                    continue;
                }
                let height: f64 = weights.iter().zip(triangle).map(|(w, v)| w * v.z).sum();
                let error = (p.z - height).abs();
                if error > worst {
                    worst = error;
                    split = Some(p);
                }
            }
            (triangle, split, worst)
        };
        let mut panels: Vec<_> = shape::triangulate(&[ring])?
            .chunks_exact(3)
            .map(|t| fit([t[0], t[1], t[2]].map(|i| corners[i as usize])))
            .collect();
        while let Some(p) = panels
            .iter()
            .filter(|v| v.1.is_some())
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .and_then(|v| v.1)
        {
            // A sample on a common edge splits both adjoining panels so their
            // shared ridge stays closed after the elevation is inserted.
            let mut children = vec![];
            panels.retain(|(tri, _, _)| {
                let w = coordinates(*tri, p);
                if w.iter().any(|&v| v < -1e-9) {
                    return true;
                }
                for i in 0..3 {
                    if w[(i + 2) % 3] > 1e-9 {
                        children.push(fit([tri[i], tri[(i + 1) % 3], p]));
                    }
                }
                false
            });
            panels.extend(children);
            // Restore the local constrained Delaunay triangulation. Without this,
            // successive insertions leave long slivers between separate wings:
            // the cell elevations fit but the intervening roof has false ridges.
            loop {
                let mut flip = None;
                'search: for (i, (tri, _, _)) in panels.iter().enumerate() {
                    let Some(k) = tri.iter().position(|&v| v == p) else {
                        continue;
                    };
                    let (a, b) = (tri[(k + 1) % 3], tri[(k + 2) % 3]);
                    for (j, (other, _, _)) in panels.iter().enumerate() {
                        let Some(l) = other.iter().position(|&v| v == b) else {
                            continue;
                        };
                        if other[(l + 1) % 3] != a {
                            continue;
                        }
                        let c = other[(l + 2) % 3];
                        let xy = |v: DVec3| (v - c).truncate();
                        let (u, v, w) = (xy(p), xy(a), xy(b));
                        let det = u.length_squared() * v.perp_dot(w)
                            + v.length_squared() * w.perp_dot(u)
                            + w.length_squared() * u.perp_dot(v);
                        if det
                            > 1e-9
                                * (u.length_squared() + v.length_squared() + w.length_squared())
                                    .powi(2)
                            && (a - p).truncate().perp_dot((c - p).truncate()) > 1e-8
                            && (c - p).truncate().perp_dot((b - p).truncate()) > 1e-8
                        {
                            flip = Some((i, j, [p, a, c], [p, c, b]));
                            break 'search;
                        }
                    }
                }
                let Some((i, j, first, second)) = flip else {
                    break;
                };
                panels[i] = fit(first);
                panels[j] = fit(second);
            }
        }
        let cap = self.roof_material.unwrap_or(material::CANOPY_METAL);
        for ([a, b, c], _, _) in panels {
            out.face_with_tip([a, b, c, c], cap, a.distance(b) * 0.5, true);
        }
        if let Some(wall) = self.wall_material {
            for (&a, &b) in edges(&corners) {
                let points = [
                    a.truncate().extend(self.base),
                    b.truncate().extend(self.base),
                    a,
                    b,
                ];
                if let Some(front) = self.glazed_front {
                    let edge = (b - a).truncate();
                    if (-edge.perp()).dot(front) > 0.4 * edge.length() {
                        // Representative bays and two tall tiers in the public lobby.
                        let bays = (edge.length() / 3.).round().max(1.) as f32;
                        out.textured_face(points, material::CURTAIN_WALL, edge.length() * 0.5, false, [0., bays], [0., 2.]);
                        continue;
                    }
                }
                if let Some(hall) = &self.hall {
                    let [lo, hi] = hall.ends;
                    let along = [a, b].map(|p| p.truncate().dot(hall.axis));
                    let middle = (along[0] + along[1]) * 0.5;
                    let length = a.truncate().distance(b.truncate());
                    if (along[1] - along[0]).abs() > 0.8 * length {
                        let central = (lo..=hi).contains(&middle);
                        let bays = along.map(|t| (3. * (t - lo) / (hi - lo)) as f32);
                        let mat = if central {
                            material::HALL_WINDOWS
                        } else {
                            material::WING_WINDOWS
                        };
                        out.textured_face(
                            points,
                            mat,
                            length * 0.5,
                            false,
                            bays,
                            [0., if central { 1. } else { 2. }],
                        );
                        continue;
                    }
                }
                if let Some(spacing) = self.window_spacing {
                    out.windows(points, wall, spacing);
                } else {
                    out.face(points, wall, a.distance(b) * 0.5);
                }
            }
        }
        Ok(())
    }
    /// Split the local height panel along each nearby finish boundary.
    /// Classify the resulting faces in plan. Splitting the faces avoids
    /// asking the roof triangulator to treat a cut reaching an outside
    /// edge as a hole, and a skylight only adds vertices to nearby panels.
    fn planted_panel(
        out: &mut Skin,
        panel: &[DVec2],
        garden: &[DVec2],
        holes: &[Vec<DVec2>],
        z: &impl Fn(DVec2) -> f64,
        extent: f64,
    ) -> Result<(), String> {
        let mut pieces = vec![panel.to_vec()];
        let low = panel.iter().copied().reduce(DVec2::min).unwrap();
        let high = panel.iter().copied().reduce(DVec2::max).unwrap();
        for ring in std::iter::once(garden).chain(holes.iter().map(Vec::as_slice)) {
            for (&a, &b) in edges(ring) {
                if a.max(b).cmplt(low).any() || a.min(b).cmpgt(high).any() {
                    continue;
                }
                let mut next = Vec::new();
                let side = |p: DVec2| (b - a).perp_dot(p - a);
                for poly in pieces {
                    if poly.iter().all(|&p| side(p) >= -1e-8)
                        || poly.iter().all(|&p| side(p) <= 1e-8)
                    {
                        next.push(poly);
                        continue;
                    }
                    let mut left = vec![];
                    let mut right = vec![];
                    for (&p, &q) in edges(&poly) {
                        let (dp, dq) = (side(p), side(q));
                        if dp >= 0. {
                            left.push(p);
                        }
                        if dp <= 0. {
                            right.push(p);
                        }
                        if dp * dq < 0. {
                            let cut = p.lerp(q, dp / (dp - dq));
                            left.push(cut);
                            right.push(cut);
                        }
                    }
                    next.extend([left, right].into_iter().filter(|p| p.len() >= 3));
                }
                pieces = next;
            }
        }
        for piece in pieces {
            let middle = piece.iter().sum::<DVec2>() / piece.len() as f64;
            let covered = |r: &[DVec2]| {
                edges(r)
                    .filter(|(a, b)| {
                        (a.y > middle.y) != (b.y > middle.y)
                            && middle.x < a.x + (middle.y - a.y) * (b.x - a.x) / (b.y - a.y)
                    })
                    .count()
                    % 2
                    == 1
            };
            let finish = if !covered(garden) {
                material::PHOTOVOLTAIC
            } else if holes.iter().any(|r| covered(r)) {
                material::UNLIT_GLAZING
            } else {
                PLANTED_ROOF
            };
            out.polygon(&[piece], z, finish, extent)?;
        }
        Ok(())
    }
    fn draw(&self, out: &mut Skin, tol: f64) -> Result<(), String> {
        let fitted_depot =
            self.kind == Kind::Depot && (self.wall_material.is_some() || self.roof_only);
        // Limit simplification by the transverse dimension of a depot; a
        // long narrow wing collapsing must not restore its detailed eaves.
        let outline_tol = if fitted_depot {
            let perimeter: f64 = edges(&self.outline)
                .map(|(a, b)| DVec2::from_array(*a).distance(DVec2::from_array(*b)))
                .sum();
            tol.min(shape::signed_area2(&self.outline).abs() / perimeter / 3.)
        } else {
            tol
        };
        let simple = shape::simplify(&self.outline, outline_tol)
            .or_else(|| shape::simplify(&self.outline, self.cell))
            .ok_or("roof lost its boundary")?;
        let mut ring = simple
            .iter()
            .copied()
            .map(DVec2::from_array)
            .collect::<Vec<_>>();
        if shape::signed_area2(&simple) < 0. {
            ring.reverse()
        }
        let field = Heights {
            cell: self.cell,
            samples: self
                .surface
                .iter()
                .map(|&[x, y, z]| ((x, y), z as f64 * 0.01))
                .collect(),
        };
        if field.samples.is_empty() {
            return Err("roof has no elevations".into());
        }
        if self.kind == Kind::Googleplex {
            return google::deck(self, out, &ring, tol);
        }
        if matches!(self.kind, Kind::Dragonscale | Kind::Terraces) {
            return google::draw(self, out, &ring, &field, tol);
        }
        if fitted_depot {
            return self.depot(out, &ring, &field, tol);
        }
        let (&start, &end) = edges(&ring)
            .max_by(|(a, b), (c, d)| a.distance_squared(**b).total_cmp(&c.distance_squared(**d)))
            .ok_or("empty outline")?;
        let u = (end - start).normalize();
        let v = DVec2::new(-u.y, u.x);
        let size = self.pitch.max(tol * 4.);
        let row = size * 3f64.sqrt() / 2.;
        let local = |p: DVec2| DVec2::new((p - start).dot(u) / size, (p - start).dot(v) / row);
        let lo = ring.iter().map(|&p| local(p)).reduce(DVec2::min).unwrap();
        let hi = ring.iter().map(|&p| local(p)).reduce(DVec2::max).unwrap();
        let extent = (hi.x - lo.x) * size * 0.25;
        let at = |i: i32, j: i32| {
            start + u * (size * (i as f64 + 0.5 * j.rem_euclid(2) as f64)) + v * (row * j as f64)
        };
        // Apply the level's tolerance to the finishes as well as the eaves.
        // Otherwise the edge of a distant skylight can split an entire roof panel.
        let finish_ring = |outline: &[[f64; 2]]| {
            let ring = if tol < self.cell {
                Some(outline.to_vec())
            } else {
                shape::simplify(outline, tol)
            };
            ring.map(|r| r.into_iter().map(DVec2::from_array).collect::<Vec<_>>())
        };
        let garden = finish_ring(&self.garden).unwrap_or_default();
        let mut holes: Vec<_> = self
            .garden_holes
            .iter()
            .filter_map(|r| finish_ring(r))
            .collect();
        if self.kind == Kind::Living {
            holes.extend(
                self.windows
                    .iter()
                    .filter(|vent| {
                        let size = vent.iter().copied().reduce(DVec2::max).unwrap()
                            - vent.iter().copied().reduce(DVec2::min).unwrap();
                        size.max_element() >= 2. * tol
                    })
                    .cloned(),
            );
        }
        let mut heights = BTreeMap::new();
        for j in lo.y.floor() as i32 - 1..=hi.y.ceil() as i32 {
            for i in lo.x.floor() as i32 - 1..=hi.x.ceil() as i32 {
                let k = j.rem_euclid(2);
                for keys in [
                    [(i, j), (i + 1, j), (i + k, j + 1)],
                    [(i, j), (i + k, j + 1), (i + k - 1, j + 1)],
                ] {
                    let tri = keys.map(|(x, y)| at(x, y));
                    let poly = clipped(&ring, &tri);
                    if poly.len() < 3 {
                        continue;
                    }
                    let zs = keys.map(|key| {
                        *heights
                            .entry(key)
                            .or_insert_with(|| field.at(at(key.0, key.1)))
                    });
                    let [a, b, c] = tri;
                    let z = |p: DVec2| {
                        let den = (b - a).perp_dot(c - a);
                        zs[0]
                            + (p - a).perp_dot(c - a) / den * (zs[1] - zs[0])
                            + (b - a).perp_dot(p - a) / den * (zs[2] - zs[0])
                    };
                    let centre = poly.iter().sum::<DVec2>() / poly.len() as f64;
                    let exterior = self.wall_material.unwrap_or(match self.kind {
                        Kind::Facets | Kind::Park | Kind::Depot | Kind::Living => material::GLAZING,
                        _ => material::ARENA_CLADDING,
                    });
                    if self.kind == Kind::Living {
                        Self::planted_panel(out, &poly, &garden, &holes, &z, extent)?;
                    } else {
                        let sheet = match self.kind {
                            Kind::Facets => self.roof_material.unwrap_or(PALE_SHEET),
                            Kind::Membrane => material::LIGHT_MEMBRANE,
                            Kind::MetalShell | Kind::Intake => material::ARENA_CLADDING,
                            Kind::Depot => self.roof_material.unwrap_or(material::CANOPY_METAL),
                            Kind::Googleplex | Kind::Dragonscale | Kind::Terraces | Kind::Living | Kind::Tower | Kind::Garage | Kind::Classic => unreachable!("separate roof model"),
                            Kind::Park if inside(&self.garden, centre) => PLANTED_ROOF,
                            Kind::Park => material::PALE_MASONRY,
                        };
                        let mut surfaces = vec![poly.clone()];
                        for (window, finish) in self
                            .windows
                            .iter()
                            .map(|w| (w, material::GLAZING))
                            .chain(self.solar.iter().map(|w| (w, material::PHOTOVOLTAIC)))
                        {
                            let dlo = window.iter().copied().reduce(DVec2::min).unwrap();
                            let dhi = window.iter().copied().reduce(DVec2::max).unwrap();
                            if (dhi - dlo).max_element() < tol * 2.
                                || tri.iter().all(|p| p.x < dlo.x)
                                || tri.iter().all(|p| p.x > dhi.x)
                                || tri.iter().all(|p| p.y < dlo.y)
                                || tri.iter().all(|p| p.y > dhi.y)
                            {
                                continue;
                            }
                            let glass = clipped(window, &tri);
                            if glass.len() < 3 {
                                continue;
                            }
                            out.polygon(std::slice::from_ref(&glass), &z, finish, extent)?;
                            surfaces.push(glass);
                        }
                        out.polygon(&surfaces, &z, sheet, extent)?;
                    }
                    if self.kind == Kind::Membrane || self.roof_only {
                        continue;
                    }
                    for (&p, &q) in edges(&poly) {
                        let mid = (p + q) * 0.5;
                        if q.distance_squared(p) < 1e-8 {
                            continue;
                        }
                        if let Some((&e, &f)) = edges(&ring).find(|(e, f)| {
                            let d = **f - **e;
                            let t = (mid - **e).dot(d) / d.length_squared();
                            (0.0..=1.).contains(&t) && mid.distance(**e + t * d) < 1e-5
                        }) {
                            let inlet = self.kind == Kind::Intake && e == start && f == end;
                            if inlet {
                                self.mouth(out, start, end, p, q, &z, tol)?;
                            } else if exterior == material::GLAZING {
                                self.office_wall(out, e, f, p, q, &z, tol);
                            } else {
                                let points = [p.extend(self.base), q.extend(self.base), p.extend(z(p)), q.extend(z(q))];
                                if let Some(spacing) = self.window_spacing {
                                    let axis = (f - e).normalize();
                                    let bays = [p, q].map(|x| ((x - e).dot(axis) / spacing.x) as f32);
                                    let floors = ((z(p) + z(q)) * 0.5 - self.base) / spacing.y;
                                    out.textured_face(points, exterior, extent, false, bays, [0., floors as f32]);
                                } else {
                                    out.face(points, exterior, extent);
                                }
                            }
                        }
                    }
                }
            }
        }
        for (seat, gradient, offset) in &self.seating {
            out.polygon(
                std::slice::from_ref(seat),
                &|p| gradient.dot(p) + offset,
                material::RED_SEATING,
                extent,
            )?;
        }
        self.details(out, |p| field.at(p), tol);
        Ok(())
    }
    /// A representative occupied office floor below the roof. The regional
    /// office rule gives the pane and lit fractions; a stable bay belongs to
    /// the same room on both sides of a roof triangle boundary.
    fn office_wall(
        &self,
        out: &mut Skin,
        e: DVec2,
        f: DVec2,
        p: DVec2,
        q: DVec2,
        z: &impl Fn(DVec2) -> f64,
        tol: f64,
    ) {
        use building::{Kind as BuildingKind, rules};
        let axis = (f - e).normalize();
        let x0 = (p - e).dot(axis);
        let x1 = (q - e).dot(axis);
        let storey = rules::storey(BuildingKind::Commercial);
        let k = BuildingKind::Commercial.code() as usize;
        let lit_height = storey * f64::from(rules::WINDOW_ALONG[k]);
        // Three metres is BUILDING_BAY in the regional facade shader.
        let bay = 3.;
        let width = bay * f64::from(rules::WINDOW_ACROSS[k]);
        let dark = DARK_FACADE;
        if tol >= bay {
            // Preserve the illuminated pane area when individual bays are unresolved.
            let height = lit_height * f64::from(rules::LIT * rules::WINDOW_ACROSS[k]);
            let pane = [
                p.extend((z(p) - height).max(self.base)),
                q.extend((z(q) - height).max(self.base)),
            ];
            let extent = p.distance(q).max(storey);
            out.face(
                [p.extend(self.base), q.extend(self.base), pane[0], pane[1]],
                dark,
                extent,
            );
            out.face(
                [pane[0], pane[1], p.extend(z(p)), q.extend(z(q))],
                OCCUPIED_FACADE,
                extent,
            );
            return;
        }
        let seed = noise::BUILDING_WINDOWS.key().0;
        for i in (x0 / bay).floor() as i32..(x1 / bay).ceil() as i32 {
            let from = (i as f64 * bay).max(x0);
            let to = ((i + 1) as f64 * bay).min(x1);
            let lit = noise::xxh32(
                seed,
                &[
                    e.x.round() as i32 as u32,
                    e.y.round() as i32 as u32,
                    i as u32,
                ],
            ) as f64
                / (u32::MAX as f64 + 1.)
                < rules::LIT as f64;
            let mut cuts = vec![from, to];
            if lit {
                let w = i as f64 * bay + width;
                if w > from && w < to {
                    cuts.push(w);
                    cuts.sort_by(f64::total_cmp);
                }
            }
            for pair in cuts.windows(2) {
                let a = e + axis * pair[0];
                let b = e + axis * pair[1];
                let cap = [a.extend(z(a)), b.extend(z(b))];
                let foot = [a.extend(self.base), b.extend(self.base)];
                if lit && (pair[0] + pair[1]) * 0.5 < i as f64 * bay + width {
                    let pane = [
                        a.extend((z(a) - lit_height).max(self.base)),
                        b.extend((z(b) - lit_height).max(self.base)),
                    ];
                    out.face([foot[0], foot[1], pane[0], pane[1]], dark, storey);
                    out.face(
                        [pane[0], pane[1], cap[0], cap[1]],
                        OCCUPIED_FACADE,
                        storey,
                    );
                } else {
                    out.face([foot[0], foot[1], cap[0], cap[1]], dark, storey);
                }
            }
        }
    }
    /// NASA Ames NFAC fact sheet, p. 9, gives the clear opening as 360 by
    /// 130 feet. Its two jambs share the remainder of the mapped front edge.
    /// https://ntrs.nasa.gov/citations/20190000815
    /// The exterior grille has 102 vertical vanes (Dromiack & Wagner, 2021).
    /// https://ntrs.nasa.gov/citations/20210000290
    fn mouth(
        &self,
        out: &mut Skin,
        start: DVec2,
        end: DVec2,
        p: DVec2,
        q: DVec2,
        roof: &impl Fn(DVec2) -> f64,
        tol: f64,
    ) -> Result<(), String> {
        let axis = (end - start).normalize();
        let [width, height, count] = *self.inlet.as_slice() else {
            return Err("missing intake dimensions".into());
        };
        let jamb = (end.distance(start) - width) * 0.5;
        if jamb <= 0. {
            return Err("mapped inlet lip is narrower than the published opening".into());
        }
        let x0 = (p - start).dot(axis);
        let x1 = (q - start).dot(axis);
        let mut breaks = vec![x0, x1];
        let count = count as usize;
        let pitch = width / count as f64;
        for x in [jamb, jamb + width] {
            if x0 < x && x < x1 {
                breaks.push(x);
            }
        }
        if pitch > tol {
            for i in 0..count {
                // Alternating facets represent the lit edges and shaded gaps
                // of the grille. The bird screen itself is below resolution.
                for f in [0., 0.5] {
                    let x = jamb + (i as f64 + f) * pitch;
                    if x0 < x && x < x1 {
                        breaks.push(x);
                    }
                }
            }
        }
        breaks.sort_by(f64::total_cmp);
        for pair in breaks.windows(2) {
            let x = (pair[0] + pair[1]) * 0.5;
            let a = start + axis * pair[0];
            let b = start + axis * pair[1];
            let top = [a.extend(roof(a)), b.extend(roof(b))];
            let foot = [a.extend(self.base), b.extend(self.base)];
            if x < jamb || x > jamb + width {
                out.face(
                    [foot[0], foot[1], top[0], top[1]],
                    material::PALE_MASONRY,
                    jamb,
                );
            } else {
                let cap = [a.extend(self.base + height), b.extend(self.base + height)];
                let mat = if pitch > tol && ((x - jamb) / pitch).fract() < 0.5 {
                    material::GALVANIZED_STEEL
                } else {
                    material::ROOFING
                };
                out.face([foot[0], foot[1], cap[0], cap[1]], mat, height);
                out.face(
                    [cap[0], cap[1], top[0], top[1]],
                    material::PALE_MASONRY,
                    jamb,
                );
            }
        }
        Ok(())
    }
    fn details(&self, out: &mut Skin, height: impl Fn(DVec2) -> f64, tol: f64) {
        // Locate each crown at its local maximum and constrain its diameter
        // by the connected half-height foliage on the four cardinal rays.
        let mut canopy: BTreeMap<_, _> = self
            .canopy
            .iter()
            .map(|&(p, z)| {
                (
                    (
                        (p.x / self.cell).floor() as i32,
                        (p.y / self.cell).floor() as i32,
                    ),
                    z,
                )
            })
            .collect();
        let measured = canopy.clone();
        let mut peaks = self.canopy.clone();
        peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (p, z) in peaks {
            let (x, y) = (
                (p.x / self.cell).floor() as i32,
                (p.y / self.cell).floor() as i32,
            );
            if canopy.remove(&(x, y)).is_none() {
                continue;
            }
            let base = height(p);
            let h = z - base;
            if h < self.cell {
                continue;
            }
            let mut widths = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(dx, dy)| {
                let mut n = 1;
                while measured
                    .get(&(x + dx * n, y + dy * n))
                    .is_some_and(|v| *v > base + h * 0.5)
                {
                    n += 1
                }
                (n as f64 - 0.5) * self.cell
            });
            widths.sort_by(f64::total_cmp);
            let r = ((widths[1] + widths[2]) * 0.5).min(h);
            let limit = (r / self.cell).ceil() as i32;
            for i in -limit..=limit {
                for j in -limit..=limit {
                    if (i as f64).hypot(j as f64) * self.cell <= r {
                        canopy.remove(&(x + i, y + j));
                    }
                }
            }
            if r < self.cell || r < tol {
                continue;
            }
            // Keep the crown clear of the path. A smaller upper ring
            // rounds the canopy without changing its measured peak.
            let rim = std::array::from_fn::<_, 6, _>(|i| {
                let angle = std::f64::consts::TAU * i as f64 / 6.;
                (p + 0.9 * r * DVec2::from_angle(angle)).extend(base + h * 0.53)
            });
            if tol > 4. {
                // Only the upper silhouette remains visible from this range.
                let top = p.extend(z);
                for (&a, &b) in edges(&[rim[0], rim[2], rim[4]]) {
                    out.face_with_tip([a, b, top, top], material::FOLIAGE, r, true);
                }
                continue;
            }
            let bottom = p.extend(base + h * 0.22);
            for (&a, &b) in edges(&rim) {
                let top = p.extend(z);
                if tol < 1. {
                    let c = a.lerp(top, 0.52);
                    let d = b.lerp(top, 0.52);
                    let lift = DVec3::Z * h * 0.12;
                    out.face([a, b, c + lift, d + lift], material::FOLIAGE, r);
                    out.face_with_tip([c + lift, d + lift, top, top], material::FOLIAGE, r, true);
                } else {
                    out.face_with_tip([a, b, top, top], material::FOLIAGE, r, true);
                }
                out.face_with_tip([b, a, bottom, bottom], material::FOLIAGE, r, true);
            }
            if tol >= 1. {
                continue;
            }
            for axis in [DVec3::X, DVec3::Y] {
                let foot = p.extend(base);
                let side = axis * 0.18;
                out.face([foot-side, foot+side, bottom-side, bottom+side], material::BALLAST, r);
            }
        }
        for (p, profile) in &self.collars {
            // The fabric narrows to a collar. Its first nearly vertical
            // band locates the painted metal above it on each surveyed peak.
            let mut collar = false;
            for band in profile.windows(2) {
                let [bottom, r0] = band[0];
                let [top, r1] = band[1];
                collar |= (r1 - r0).abs() < 0.15 * (top - bottom);
                let finish = if r0.max(r1) < self.cell * 0.5 {
                    material::GALVANIZED_STEEL
                } else if collar {
                    material::AVIATION_ORANGE
                } else {
                    material::AVIATION_WHITE
                };
                if tol > self.cell && r0.max(r1) < tol * 0.5 {
                    continue;
                }
                let ring =
                    |angle: f64, r: f64, z: f64| (*p + r * DVec2::from_angle(angle)).extend(z);
                for j in 0..8 {
                    let a = j as f64 * std::f64::consts::TAU / 8.;
                    let b = a + std::f64::consts::TAU / 8.;
                    out.face(
                        [
                            ring(a, r0, bottom),
                            ring(b, r0, bottom),
                            ring(a, r1, top),
                            ring(b, r1, top),
                        ],
                        finish,
                        r0.max(r1),
                    );
                }
            }
        }
    }
}
pub fn model(s: &Survey, tol: f64) -> Result<Model, String> {
    let mut out = Skin {
        plan: s.plan,
        model: Model {
            origin: s.plan.origin(),
            tolerance: tol as f32,
            lines: vec![],
            templates: vec![],
            sweeps: vec![],
        },
    };
    if let Some(campus) = &s.campus {
        campus.draw(&mut out, &s.roofs, tol)?;
    } else {
        for roof in &s.roofs {
            roof.draw(&mut out, tol)?;
        }
    }
    if let Some(court) = &s.courtyard {
        court.draw(&mut out, s.roofs[0].base, tol)?;
    }
    for shell in &s.shells {
        shell.draw(&mut out, tol)?;
    }
    Ok(out.model)
}

// A wall band joins corresponding vertices of two surveyed contours. Holes
// have the opposite winding from the outer contour. Coordinates are metres
// in the survey's tangent frame. The optional cap uses the upper vertices.
#[derive(Deserialize)]
struct Shell {
    min_tolerance: Option<f64>,
    glazed_front: Option<DVec2>,
    #[serde(default)]
    window_spacing: Option<DVec2>,
    #[serde(default)]
    upright: bool,
    /// Normal, station and change of slope at a measured roof ridge.
    fold: Option<[f64;4]>,
    #[serde(default)]
    facade: bool,
    lower: Vec<Vec<DVec3>>,
    upper: Vec<Vec<DVec3>>,
    wall: u8,
    cap: Option<u8>,
    max_tolerance: Option<f64>,
    outline_tolerance_limit: Option<f64>,
    /// A wordmark is one feature: keep its small strokes together until
    /// max_tolerance removes the whole sign, rather than erasing thin rows.
    #[serde(default)]
    preserve_small_faces: bool,
}
impl Shell {
    fn ridge_cut(&self,a:DVec3,b:DVec3)->Option<(f64,DVec3)> {
        let [x,y,station,slope]=self.fold?;
        let side=|p:DVec3|x*p.x+y*p.y-station;
        let (da,db)=(side(a),side(b));
        if da*db>=0. || da.abs().min(db.abs())<1e-7{return None;}
        let t=da/(da-db);
        let mut cut=a.lerp(b,t);
        cut.z-=slope*((1.-t)*da.abs()+t*db.abs());
        Some((t,cut))
    }

    fn draw(&self, out: &mut Skin, tol: f64) -> Result<(), String> {
        if self.max_tolerance.is_some_and(|limit| tol > limit) || self.min_tolerance.is_some_and(|limit| tol < limit) {
            return Ok(());
        }
        if self.lower.is_empty() || self.upper.len() != self.lower.len() {
            return Err("invalid shell contours".into());
        }
        let mut rings = vec![];
        let mut vertices = vec![];
        for (bottom, top) in self.lower.iter().zip(&self.upper) {
            if bottom.len() < 3 || bottom.len() != top.len() {
                return Err("unmatched shell vertices".into());
            }
            if self.upright && (self.fold.is_some() || bottom.iter().zip(top).any(|(a, b)| {
                !a.is_finite() || !b.is_finite() || a.truncate() != b.truncate()
                    || a.z != self.lower[0][0].z || b.z != self.upper[0][0].z || b.z <= a.z
            })) {
                return Err("roof region needs vertical walls and horizontal decks".into());
            }
            let xy: Vec<_> = top.iter().map(|v| v.truncate().to_array()).collect();
            let outline_tol = self
                .outline_tolerance_limit
                .map_or(tol, |limit| tol.min(limit));
            let simple = shape::simplify(&xy, outline_tol);
            if simple.is_none() && !rings.is_empty() {
                continue;
            }
            let indices: Vec<_> = (0..xy.len())
                .filter(|&i| simple.as_ref().is_none_or(|ring| ring.contains(&xy[i])))
                .collect();
            for (&i, &j) in edges(&indices) {
                if !self.preserve_small_faces
                    && (self.max_tolerance.is_some() || self.outline_tolerance_limit.is_some())
                    && bottom[i].distance(top[i]).max(bottom[j].distance(top[j])) < tol
                {
                    continue;
                }

                let mut wall = |a:DVec3,b:DVec3,c:DVec3,d:DVec3|{
                    let points=[a,b,c,d];
                    let length=a.distance(b);
                    if let Some(spacing) = self.window_spacing {
                        let edge = (b - a).truncate();
                        let glass = self.glazed_front.is_some_and(|front| -edge.perp().normalize().dot(front) > 0.3);
                        out.windows(points, if glass { material::CURTAIN_WALL } else { self.wall }, spacing);
                    } else if self.facade {
                        let bays=(length/3.).round().max(1.) as f32;
                        let floors=(c.distance(a)/3.5).round().max(1.) as f32;
                        let first=out.first_storey(a);
                        out.textured_face(points,self.wall,length*0.5,false,[0.,bays],[first,first+floors]);
                    }else{out.face(points,self.wall,length*0.5);}
                };
                if let Some((t,cut))=self.ridge_cut(top[i],top[j]){
                    let foot=bottom[i].lerp(bottom[j],t);
                    wall(bottom[i],foot,top[i],cut);
                    wall(foot,bottom[j],cut,top[j]);
                }else{wall(bottom[i],bottom[j],top[i],top[j]);}

            }
            rings.push(indices.iter().map(|&i| xy[i]).collect());
            vertices.extend(indices.into_iter().map(|i| top[i]));
        }
        if let Some(mat) = self.cap {
            for t in shape::triangulate(&rings)?.chunks_exact(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| vertices[i as usize]);
                let mut triangle=|p:DVec3,q:DVec3,r:DVec3|{
                    out.face_with_tip([p,q,r,r],mat,p.distance(q)*0.5,self.max_tolerance.is_some() || self.outline_tolerance_limit.is_some());
                };
                if let Some([x,y,station,_])=self.fold{
                    let vertices=[a,b,c];
                    for sign in [-1.,1.]{
                        let mut side=vec![];
                        for (&p,&q) in edges(&vertices){
                            if sign*(p.x*x+p.y*y-station)>=-1e-8{side.push(p);}
                            if let Some((_,cut))=self.ridge_cut(p,q){side.push(cut);}
                        }
                        for t in side.get(1..).unwrap_or_default().windows(2){triangle(side[0],t[0],t[1]);}
                    }
                }else{triangle(a,b,c);}
            }
        }
        Ok(())
    }
}
