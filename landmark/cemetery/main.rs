//! Flight-distance cemetery scenery from the pinned OSM boundaries and avenues.
//! Plot rows are illustrative, never a claim to individual grave locations.
mod tombs;

use clap::Parser;
use glam::{DVec2, DVec3};
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{Model, Ring, Sweep, Template, TemplateVertex, material},
    plan::{Plan, inside},
};
use landmark_ground::Ground;
use landmark_records::osm::Extract;
use std::{fs, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    name: String,
    #[arg(long, value_delimiter = ',')]
    terrain: Vec<PathBuf>,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long)]
    report: PathBuf,
    #[arg(long)]
    ownership: PathBuf,
    #[arg(long)]
    millionaires_row: bool,
    #[arg(long, value_delimiter = ',')]
    out: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',')]
    path: Vec<String>,
}
struct Area {
    id: i64,
    name: String,
    rings: Vec<Vec<[f64; 2]>>,
}
fn contains(rings: &[Vec<[f64; 2]>], p: DVec2) -> bool {
    rings.iter().filter(|r| inside(r, p)).count() % 2 == 1
}
fn distance(line: &[[f64; 2]], p: DVec2) -> f64 {
    line.windows(2)
        .map(|w| {
            let a = DVec2::from_array(w[0]);
            let d = DVec2::from_array(w[1]) - a;
            p.distance(a + d * ((p - a).dot(d) / d.length_squared().max(1e-9)).clamp(0., 1.))
        })
        .fold(f64::INFINITY, f64::min)
}
fn overlaps(a: [DVec2; 4], b: [DVec2; 4]) -> bool {
    let axes = [a[1] - a[0], a[3] - a[0], b[1] - b[0], b[3] - b[0]];
    let interval = |r: [DVec2; 4], axis: DVec2| {
        r.into_iter()
            .map(|p| p.dot(axis))
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p), hi.max(p))
            })
    };
    axes.into_iter().all(|axis| {
        let (a0, a1) = interval(a, axis);
        let (b0, b1) = interval(b, axis);
        a0 <= b1 && b0 <= a1
    })
}

struct Skin<'a> {
    model: Model,
    plan: Plan,
    ground: &'a Ground,
    /// How many times as large the lawn's panels may be, and as far
    /// from the ground, as the finest level's.
    coarse: f64,
}
impl Skin<'_> {
    fn point(&self, p: DVec2, lift: f64) -> Result<DVec3, String> {
        let g = geodesy::from_ecef(self.plan.on_ellipsoid(p, 0.));
        let h = self
            .ground
            .height(g.lat.to_degrees(), g.lon.to_degrees())
            .ok_or("cemetery outside terrain")?;
        Ok(self.plan.on_ellipsoid(p, h + lift) - self.model.origin)
    }
    fn face(&mut self, p: [DVec3; 4], mat: u8) {
        let [a, b, c, d] = p;
        let Some(normal) = (b - a).cross(c - a).try_normalize() else {
            return;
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
        let ring = |p: DVec3, q: DVec3| {
            let width = p.distance(q) * 0.5;
            Ring {
                anchor: ((p + q) * 0.5).as_vec3(),
                right: (q - p).try_normalize().unwrap_or(DVec3::X).as_vec3(),
                up: normal.as_vec3(),
                half: [width as f32; 2],
                along: 0.,
                light: 1.,
                shape: vec![],
                sky: vec![],
            }
        };
        self.model.sweeps.push(Sweep {
            template: template as u16,
            reach: ((c + d - a - b) * 0.25).length() as f32,
            rings: vec![ring(a, b), ring(d, c)],
        });
    }
    fn patch(&mut self, p: [DVec2; 4], lift: f64, mat: u8) -> Result<(), String> {
        let mut q = [DVec3::ZERO; 4];
        for i in 0..4 {
            q[i] = self.point(p[i], lift)?;
        }
        self.face(q, mat);
        Ok(())
    }
    fn triangle(&mut self, p: [DVec2; 3], mat: u8) -> Result<(), String> {
        let lengths = [
            p[0].distance(p[1]),
            p[1].distance(p[2]),
            p[2].distance(p[0]),
        ];
        let k = (0..3)
            .max_by(|&a, &b| lengths[a].total_cmp(&lengths[b]))
            .unwrap();
        // Flat lawn needs few panels. Refine where the terrain bends, rather
        // than shadowing a dense uniform lattice across every cemetery.
        let mut q = [DVec3::ZERO; 3];
        for i in 0..3 {
            q[i] = self.point(p[i], 0.65)?;
        }
        let mut error = 0_f64;
        for i in 0..3 {
            let j = (i + 1) % 3;
            let at = self.point((p[i] + p[j]) * 0.5, 0.65)?;
            error = error.max((at - (q[i] + q[j]) * 0.5).dot(self.plan.up()).abs());
        }
        let at = self.point((p[0] + p[1] + p[2]) / 3., 0.65)?;
        error = error.max((at - (q[0] + q[1] + q[2]) / 3.).dot(self.plan.up()).abs());
        if lengths[k] > 64. * self.coarse || (lengths[k] > 8. * self.coarse && error > 0.5 * self.coarse) {
            let a = p[k];
            let b = p[(k + 1) % 3];
            let c = p[(k + 2) % 3];
            let m = (a + b) * 0.5;
            self.triangle([a, m, c], mat)?;
            self.triangle([m, b, c], mat)
        } else {
            self.patch([p[0], p[1], p[2], p[2]], 0.65, mat)
        }
    }
}
/// The levels' tolerances, m. The last is for a cemetery seen from so
/// far that a pixel is 32 m or more: the lawns alone, in panels eight
/// times the size, and the monuments; its trees, 9 m across, and its
/// avenues are under a pixel.
const TOLERANCES: [f64; 4] = [0.5, 2., 8., 32.];

/// The last level, of the lawns and the monuments alone.
const AFAR: usize = TOLERANCES.len() - 1;

fn main() -> Result<(), String> {
    let args = Args::parse();
    if args.out.len() != TOLERANCES.len() || args.path.len() != TOLERANCES.len() {
        return Err(format!("{} levels required", TOLERANCES.len()));
    }
    let map = Extract::from_json(&fs::read_to_string(&args.map).map_err(|e| e.to_string())?)?;
    let plan = Plan::at(geodesy::Geodetic::from_degrees(
        (map.bounds.south + map.bounds.north) / 2.,
        (map.bounds.west + map.bounds.east) / 2.,
        0.,
    ));
    let line = |ids: &[i64]| -> Result<Vec<[f64; 2]>, String> {
        ids.iter()
            .map(|&id| {
                let n = map.node(id).ok_or(format!("missing node {id}"))?;
                Ok(plan
                    .of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
                        n.lat, n.lon, 0.,
                    )))
                    .truncate()
                    .to_array())
            })
            .collect()
    };
    let is_cemetery = |tags: &std::collections::BTreeMap<String, String>| {
        tags.get("landuse").is_some_and(|s| s == "cemetery")
            || tags.get("amenity").is_some_and(|s| s == "grave_yard")
    };
    let mut areas = Vec::new();
    let mut members = std::collections::BTreeSet::new();
    for r in &map.relations {
        if !is_cemetery(&r.tags) {
            continue;
        }
        let mut rings = Vec::new();
        let mut holes = Vec::new();
        for role in ["outer", "inner"] {
            let mut chains: Vec<Vec<i64>> = r
                .members
                .iter()
                .filter(|m| m.role == role && m.kind == landmark_records::osm::Kind::Way)
                .map(|m| {
                    members.insert(m.id);
                    map.way(m.id)
                        .map(|w| w.nodes.clone())
                        .ok_or(format!("missing relation way {}", m.id))
                })
                .collect::<Result<_, _>>()?;
            while let Some(mut chain) = chains.pop() {
                while chain.first() != chain.last() {
                    let tail = *chain.last().unwrap();
                    let i = chains
                        .iter()
                        .position(|c| c.first() == Some(&tail) || c.last() == Some(&tail))
                        .ok_or("unclosed cemetery relation")?;
                    let mut next = chains.remove(i);
                    if next.last() == Some(&tail) {
                        next.reverse()
                    }
                    chain.extend_from_slice(&next[1..]);
                }
                if role == "outer" {
                    rings.push(line(&chain)?)
                } else {
                    holes.push(line(&chain)?)
                }
            }
        }
        for outer in rings {
            let mut rings = vec![outer];
            for hole in &holes {
                if inside(&rings[0], DVec2::from_array(hole[0])) {
                    rings.push(hole.clone())
                }
            }
            areas.push(Area {
                id: -r.id,
                name: r
                    .tags
                    .get("name")
                    .cloned()
                    .unwrap_or(format!("cemetery relation {}", r.id)),
                rings,
            });
        }
    }
    for w in &map.ways {
        if is_cemetery(&w.tags)
            && !members.contains(&w.id)
            && w.nodes.len() > 3
            && w.nodes.first() == w.nodes.last()
        {
            areas.push(Area {
                id: w.id,
                name: w
                    .tags
                    .get("name")
                    .cloned()
                    .unwrap_or(format!("cemetery way {}", w.id)),
                rings: vec![line(&w.nodes)?],
            });
        }
    }
    if areas.is_empty() {
        return Err("no cemetery boundaries".into());
    }
    let sites = if args.millionaires_row {
        tombs::ROW
            .iter()
            .map(|&tomb| {
                let way = map
                    .way(tomb.way)
                    .ok_or_else(|| format!("missing way for {}", tomb.name))?;
                let site = tombs::Site::new(tomb, plan);
                if !inside(&line(&way.nodes)?, site.centre)
                    || !areas.iter().any(|area| {
                        area.name == "Mountain View Cemetery"
                            && site.keepout().iter().all(|&p| contains(&area.rings, p))
                    })
                {
                    return Err(format!("invalid cemetery placement for {}", tomb.name));
                }
                Ok(site)
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        Vec::new()
    };
    let mut roads = Vec::new();
    let mut woods = Vec::new();
    let mut buildings = Vec::new();
    let mut water = Vec::new();
    for w in &map.ways {
        if w.tags.contains_key("highway") {
            let width = if matches!(
                w.tags.get("highway").map(String::as_str),
                Some("footway" | "path" | "steps")
            ) {
                1.5
            } else {
                3.5
            };
            roads.push((line(&w.nodes)?, width));
        }
        if w.nodes.len() > 3 && w.nodes.first() == w.nodes.last() {
            if w.tags.get("natural").is_some_and(|v| v == "water") {
                water.push(line(&w.nodes)?);
            }
            if w.tags.contains_key("building") {
                buildings.push(line(&w.nodes)?)
            }
            if w.tags
                .get("natural")
                .is_some_and(|s| s == "wood" || s == "scrub")
                || w.tags.get("landuse").is_some_and(|s| s == "forest")
            {
                woods.push(line(&w.nodes)?)
            }
        }
    }
    // Mapped ponds are holes in the lawn, so the existing water surface stays visible.
    let mut water_holes = 0;
    for area in &mut areas {
        for pond in &water {
            if pond
                .iter()
                .all(|p| contains(&area.rings, DVec2::from_array(*p)))
            {
                area.rings.push(pond.clone());
                water_holes += 1;
            }
        }
    }
    let ground = Ground::new(&args.terrain, 13)?;
    let origin = plan.on_ellipsoid(
        DVec2::ZERO,
        ground
            .height(
                (map.bounds.south + map.bounds.north) / 2.,
                (map.bounds.west + map.bounds.east) / 2.,
            )
            .ok_or("terrain missing")?,
    );
    let results = laps::parallel::map(&TOLERANCES, |level, &tolerance| -> Result<_, String> {
        let mut skin = Skin {
            model: Model {
                origin,
                tolerance: tolerance as f32,
                lines: vec![],
                templates: vec![],
                sweeps: vec![],
            },
            plan,
            ground: &ground,
            coarse: if level == AFAR { 8. } else { 1. },
        };
        let mut monuments = Vec::new();
        for site in &sites {
            let before = skin.model.sweeps.len();
            let (deck_height, ground_relief) = site.draw(&mut skin, level.min(2))?;
            let triangles: usize = skin.model.sweeps[before..]
                .iter()
                .map(|s| s.rings.iter().filter(|r| r.half != [0., 0.]).count())
                .sum();
            let tomb = site.tomb;
            monuments.push(serde_json::json!({
                "name": tomb.name, "osm_way": tomb.way,
                "lat": tomb.lat, "lon": tomb.lon, "heading": tomb.heading,
                "deck_height": deck_height, "ground_relief": ground_relief,
                "triangles": triangles,
            }));
        }
        let mut rows = 0;
        let mut trees = 0;
        for area in &areas {
            // Boundary-exact lawn, triangulated before sampling the sloping ground.
            let rings = area.rings.clone();
            // earcut accepts either winding; the resulting faces are made upward.
            for t in building::shape::triangulate(&rings)?.chunks_exact(3) {
                let all = rings.iter().flatten().collect::<Vec<_>>();
                let mut p = [t[0], t[1], t[2]].map(|i| DVec2::from_array(*all[i as usize]));
                if (p[1] - p[0]).perp_dot(p[2] - p[0]) < 0. {
                    p.swap(1, 2)
                }
                skin.triangle(p, 57)?;
            }
            let (mut lo, mut hi) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
            for p in rings.iter().flatten() {
                lo = lo.min(DVec2::from_array(*p));
                hi = hi.max(DVec2::from_array(*p));
            }
            let intersects = |r: &[[f64; 2]]| {
                let (low, high) = r.iter().fold(
                    (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
                    |(lo, hi), p| {
                        let p = DVec2::from_array(*p);
                        (lo.min(p), hi.max(p))
                    },
                );
                low.x <= hi.x + 10.
                    && high.x >= lo.x - 10.
                    && low.y <= hi.y + 10.
                    && high.y >= lo.y - 10.
            };
            let roads = roads
                .iter()
                .filter(|(r, _)| intersects(r))
                .collect::<Vec<_>>();
            let woods = woods.iter().filter(|r| intersects(r)).collect::<Vec<_>>();
            let buildings = buildings
                .iter()
                .filter(|r| intersects(r))
                .collect::<Vec<_>>();
            let step = 18.;
            let mut y = (lo.y / step).ceil() * step;
            while y < hi.y {
                let mut x = (lo.x / step).ceil() * step;
                while x < hi.x {
                    let p = DVec2::new(x, y);
                    let safe = |p: DVec2| {
                        contains(&rings, p)
                            && !buildings.iter().any(|r| inside(r, p))
                            && roads.iter().all(|(r, w)| distance(r, p) > w + 2.)
                    };
                    if safe(p) {
                        let wooded = woods.iter().any(|r| inside(r, p));
                        if wooded && level == AFAR {
                        } else if wooded {
                            let r = 4.5;
                            let base = skin.point(p, 0.8)?;
                            let top = skin.point(p, 9.)?;
                            for k in 0..4 {
                                let a = k as f64 * std::f64::consts::FRAC_PI_2;
                                let b = a + std::f64::consts::FRAC_PI_2;
                                let q = |v: f64| {
                                    base + plan.east() * v.cos() * r + plan.north() * v.sin() * r
                                };
                                skin.face([q(a), q(b), top, top], material::FOLIAGE);
                            }
                            trees += 1;
                        } else if level < 2 {
                            let axis = roads
                                .iter()
                                .min_by(|a, b| distance(&a.0, p).total_cmp(&distance(&b.0, p)))
                                .and_then(|(r, _)| {
                                    r.windows(2)
                                        .min_by(|a, b| distance(a, p).total_cmp(&distance(b, p)))
                                })
                                .map(|w| {
                                    (DVec2::from_array(w[1]) - DVec2::from_array(w[0])).normalize()
                                })
                                .unwrap_or(DVec2::X);
                            let across = DVec2::new(-axis.y, axis.x);
                            let corners = [
                                p - axis * 4. - across * 0.6,
                                p + axis * 4. - across * 0.6,
                                p + axis * 4. + across * 0.6,
                                p - axis * 4. + across * 0.6,
                            ];
                            if corners.iter().all(|&q| safe(q))
                                && !sites.iter().any(|site| overlaps(corners, site.keepout()))
                            {
                                skin.patch(corners, 0.85, material::PALE_MASONRY)?;
                                rows += 1;
                            }
                        }
                    }
                    x += step;
                }
                y += step;
            }
        }
        for node in map
            .nodes
            .iter()
            .filter(|n| n.tags.get("natural").is_some_and(|v| v == "tree"))
        {
            let p = plan
                .of(geodesy::to_ecef(geodesy::Geodetic::from_degrees(
                    node.lat, node.lon, 0.,
                )))
                .truncate();
            if level != AFAR && areas.iter().any(|a| contains(&a.rings, p)) && !woods.iter().any(|r| inside(r, p)) {
                let base = skin.point(p, 1.)?;
                let top = skin.point(p, 10.)?;
                for k in 0..4 {
                    let a = k as f64 * std::f64::consts::FRAC_PI_2;
                    let b = a + std::f64::consts::FRAC_PI_2;
                    let q =
                        |v: f64| base + plan.east() * v.cos() * 4. + plan.north() * v.sin() * 4.;
                    skin.face([q(a), q(b), top, top], material::FOLIAGE);
                }
                trees += 1;
            }
        }
        // Existing mapped avenues determine the block layout; render only their
        // portions completely inside cemetery grounds, preserving public streets.
        for (line, width) in roads.iter().filter(|_| level != AFAR) {
            for w in line.windows(2) {
                let a = DVec2::from_array(w[0]);
                let b = DVec2::from_array(w[1]);
                let n = ((b - a).length() / 8.).ceil().max(1.) as usize;
                let axis = (b - a).try_normalize().unwrap_or(DVec2::X);
                let side = DVec2::new(-axis.y, axis.x) * *width;
                for i in 0..n {
                    let a = a.lerp(b, i as f64 / n as f64);
                    let b = a + axis
                        * ((DVec2::from_array(w[1]) - DVec2::from_array(w[0])).length() / n as f64);
                    let c = [a - side, b - side, b + side, a + side];
                    if areas
                        .iter()
                        .any(|area| c.iter().all(|&p| contains(&area.rings, p)))
                    {
                        skin.patch(c, 0.95, material::ROAD)?;
                    }
                }
            }
        }
        let bytes = skin.model.encode();
        fs::write(&args.out[level], &bytes).map_err(|e| e.to_string())?;
        let mesh = skin.model.mesh();
        let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
        for v in &mesh.vertices {
            let p = plan.of(origin + v.position.as_dvec3());
            lo = lo.min(p);
            hi = hi.max(p);
        }
        Ok((
            Level {
                tolerance,
                path: args.path[level].clone(),
                bytes: bytes.len() as u64,
                inflated: skin.model.inflated_size() as u64,
                digest: index::digest(&bytes),
                triangles: mesh.indices.len() as u64 / 3,
                pavement: None,
            },
            lo,
            hi,
            rows,
            trees,
            monuments,
        ))
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    let lo = results
        .iter()
        .map(|v| v.1)
        .fold(DVec3::splat(f64::INFINITY), DVec3::min);
    let hi = results
        .iter()
        .map(|v| v.2)
        .fold(DVec3::splat(f64::NEG_INFINITY), DVec3::max);
    let half = (hi - lo) * 0.5;
    let centre = plan.position((lo + hi) * 0.5);
    let tile = index::owner(centre, half.length());
    let entry = Entry {
        name: args.name,
        attribution: vec![map.attribution.clone()],
        centre: centre.to_array(),
        half: [
            plan.east() * half.x,
            plan.north() * half.y,
            plan.up() * half.z,
        ]
        .map(|v| v.to_array()),
        radius: half.length(),
        thickness: half.z * 2.,
        tile: [tile.level as u32, tile.x, tile.y],
        levels: results.iter().map(|v| v.0.clone()).collect(),
        lights: None,
    };
    fs::write(args.entry, serde_json::to_vec_pretty(&entry).unwrap()).map_err(|e| e.to_string())?;
    let ownership = serde_json::json!({
        "osm_ways": sites.iter().map(|s| s.tomb.way).collect::<Vec<_>>(),
        "osm_relations": [],
    });
    fs::write(args.ownership, serde_json::to_vec(&ownership).unwrap())
        .map_err(|e| e.to_string())?;
    let report = serde_json::json!({
        "water_holes": water_holes, "snapshot": map.snapshot, "attribution": map.attribution,
        "cemeteries": areas.iter().map(|a| serde_json::json!({
            "osm_id": a.id, "name": a.name,
        })).collect::<Vec<_>>(),
        "levels": results.iter().map(|r| serde_json::json!({
            "triangles": r.0.triangles, "bytes": r.0.bytes, "plot_rows": r.3,
            "mapped_wood_trees": r.4, "monuments": r.5,
        })).collect::<Vec<_>>(),
    });
    fs::write(args.report, serde_json::to_vec_pretty(&report).unwrap()).map_err(|e| e.to_string())
}
