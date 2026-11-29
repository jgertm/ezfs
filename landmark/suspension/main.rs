//! Measure stepped tower sections from mapped building parts. The deck
//! and all cable endpoints share one ECEF tangent frame.
mod braced;
mod frame;
use frame::footprint_centre;
mod self_anchored;
use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{
    index::{self, Entry, Level, Lights},
    mesh::{Model, Ring, Sweep, Template, TemplateVertex, material},
    osm::Extract,
    plan::Plan,
};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

// Rows in the landmark surface table. Paint follows the structure, including its cables.
const DISTRICT_ORANGE: u8 = 52;
const SILVER_GREY: u8 = 53;
const STRUCTURAL_WHITE: u8 = 54;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    profile: PathBuf,
    #[arg(long)]
    data: PathBuf,
    #[arg(long)]
    entry: PathBuf,
    #[arg(long)]
    lights: PathBuf,
    #[arg(long)]
    lights_path: String,
    #[arg(long)]
    positions: PathBuf,
    #[arg(long)]
    ownership: PathBuf,
    #[arg(long)]
    summary: Option<PathBuf>,
    #[arg(long, value_delimiter = ',')]
    out: Vec<PathBuf>,
    #[arg(long, value_delimiter = ',')]
    path: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    tolerances: Vec<f64>,
}
#[derive(Deserialize)]
struct Dimensions {
    name: String,
    towers: Vec<i64>,
    obstacles: Vec<String>,
    attribution: Vec<String>,
    above_road: f64,
    cable_diameter: f64,
    hanger_diameter: f64,
    hanger_pitch: f64,
    main_sag: f64,
    side_span: [f64; 2],
    cable_spacing: f64,
    anchorage: [[f64; 4]; 2],
    anchorage_roof_drop: [f64; 2],
    tie_to_block: [f64; 2],
    tie_above_road: [f64; 2],
    roadway_lamps: usize,
    lamp_height: f64,
    lamp_offset: f64,
    lamp_fixture: lights::Fixture,
}
#[derive(Deserialize)]
struct Profile {
    profile: Vec<[f64; 3]>,
}
fn read(p: &Path) -> Result<String, String> {
    fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}
fn write(p: &Path, bytes: impl AsRef<[u8]>) -> Result<(), String> {
    fs::write(p, bytes).map_err(|e| e.to_string())
}
fn earth(lat: f64, lon: f64, h: f64) -> DVec3 {
    geodesy::to_ecef(Geodetic::from_degrees(lat, lon, h))
}
struct Member {
    a: DVec3,
    b: DVec3,
    width: f64,
    depth: f64,
    material: u8,
}
struct Bridge {
    plan: Plan,
    along: DVec2,
    right: DVec2,
    towers: Vec<f64>,
    tops: Vec<f64>,
    deck: Vec<[f64; 2]>,
    parts: Vec<Member>,
    osm_ways: std::collections::BTreeSet<i64>,
}
impl Bridge {
    fn write_ownership(&self, out: &Path) -> Result<(), String> {
        let ids = serde_json::json!({"osm_ways": self.osm_ways, "osm_relations": []});
        write(out, ids.to_string())
    }

    fn road(&self, s: f64) -> f64 {
        let i = self
            .deck
            .partition_point(|p| p[0] < s)
            .clamp(1, self.deck.len() - 1);
        let [a, b] = [self.deck[i - 1], self.deck[i]];
        a[1] + (b[1] - a[1]) * ((s - a[0]) / (b[0] - a[0])).clamp(0., 1.)
    }
    fn point(&self, s: f64, x: f64, z: f64) -> DVec3 {
        self.plan
            .position((self.along * s + self.right * x).extend(z))
    }
}
fn survey(map: &Extract, profile: Profile, d: &Dimensions) -> Result<Bridge, String> {
    let line = |id| {
        map.way(id)
            .and_then(|w| map.line(w))
            .ok_or_else(|| format!("missing outline {id}"))
    };
    let mut centres = vec![];
    for &id in &d.towers {
        let mut l = line(id)?;
        l.pop();
        centres.push(l.iter().map(|&(a, b)| earth(a, b, 0.)).sum::<DVec3>() / l.len() as f64);
    }
    if centres.len() < 2 {
        return Err("need two or more tower centres".into());
    }
    let plan = Plan::at(geodesy::from_ecef(centres[0]));
    let along = plan.of(*centres.last().unwrap()).truncate().normalize();
    let right = DVec2::new(along.y, -along.x);
    let mut deck: Vec<_> = profile
        .profile
        .into_iter()
        .map(|[a, b, h]| {
            let p = plan.of(earth(a, b, h));
            [p.truncate().dot(along), p.z]
        })
        .collect();
    deck.sort_by(|a, b| a[0].total_cmp(&b[0]));
    if deck.len() < 2 {
        return Err("missing deck surface".into());
    }
    let mut bridge = Bridge {
        plan,
        along,
        right,
        towers: vec![],
        tops: vec![],
        deck,
        parts: vec![],
        osm_ways: d.towers.iter().copied().collect(),
    };
    for (i, &id) in d.towers.iter().enumerate() {
        let centre = plan.of(centres[i]).truncate();
        let s = centre.dot(along);
        let top = bridge.road(s) + d.above_road;
        let outline = line(id)?;
        let radius = outline
            .iter()
            .map(|&(a, b)| plan.of(earth(a, b, 0.)).truncate().distance(centre))
            .fold(0., f64::max);
        let footprint: Vec<_> = outline
            .iter()
            .map(|&(lat, lon)| plan.of(earth(lat, lon, 0.)).truncate().to_array())
            .collect();
        let mut parts = vec![];
        for w in &map.ways {
            if w.tags.contains_key("building:part")
                && w.nodes.len() > 3
                && w.nodes.first() == w.nodes.last()
            {
                let p = line(w.id)?;
                let vertices = &p[..p.len() - 1];
                let centre = vertices
                    .iter()
                    .map(|&(lat, lon)| plan.of(earth(lat, lon, 0.)).truncate())
                    .sum::<DVec2>()
                    / vertices.len() as f64;
                if landmark::airport::inside(&footprint, centre) {
                    bridge.osm_ways.insert(w.id);
                }
            }
            if !w.tags.contains_key("bridge:support") || !w.tags.contains_key("height") {
                continue;
            }
            let polygon = line(w.id)?;
            let mut low = DVec2::splat(f64::INFINITY);
            let mut high = -low;
            for (a, b) in polygon {
                let p = plan.of(earth(a, b, 0.)).truncate();
                let xy = DVec2::new(p.dot(along), p.dot(right));
                low = low.min(xy);
                high = high.max(xy);
            }
            let mid = (low + high) * 0.5;
            if mid.distance(DVec2::new(s, centre.dot(right))) > radius {
                continue;
            }
            let height = |v: &str| {
                v.parse::<f64>()
                    .map_err(|_| format!("invalid height on {}", w.id))
            };
            bridge.osm_ways.insert(w.id);
            parts.push((
                mid,
                high - low,
                height(&w.tags["height"])?,
                height(w.tags.get("min_height").map_or("0", String::as_str))?,
                w.id == id,
            ));
        }
        let highest = parts.iter().map(|p| p.2).fold(0., f64::max);
        for (mid, size, h, b, base) in parts {
            bridge.parts.push(Member {
                a: bridge.point(mid.x, mid.y, top - highest + b),
                b: bridge.point(mid.x, mid.y, top - highest + h),
                width: size.y,
                depth: size.x,
                material: if base {
                    material::CONCRETE
                } else {
                    DISTRICT_ORANGE
                },
            });
        }
        bridge.towers.push(s);
        bridge.tops.push(top);
    }
    Ok(bridge)
}
fn section(mat: u8) -> Template {
    let mut t = Template::default();
    for (a, b, n) in [
        ([-1., -1.], [1., -1.], [0., -1., 0.]),
        ([1., -1.], [1., 1.], [1., 0., 0.]),
        ([1., 1.], [-1., 1.], [0., 1., 0.]),
        ([-1., 1.], [-1., -1.], [-1., 0., 0.]),
    ] {
        let i = t.vertices.len() as u16;
        for [u, v] in [a, b] {
            t.vertices.push(TemplateVertex {
                u,
                v,
                normal: n,
                material: mat,
                light: 1.,
                across: u,
            });
        }
        t.edges.push([i + 1, i]);
    }
    t
}
fn empty(b: &Bridge, steel: u8, t: f64) -> Model {
    Model {
        origin: b.plan.origin(),
        tolerance: t as f32,
        lines: vec![],
        templates: vec![section(steel), section(material::CONCRETE)],
        sweeps: vec![],
    }
}
fn member(
    m: &mut Model,
    right: DVec3,
    a: DVec3,
    z: DVec3,
    w: f64,
    h: f64,
    concrete: bool,
    cap: bool,
) {
    let axis = (z - a).normalize();
    let u = (right - axis * right.dot(axis)).normalize();
    let v = u.cross(axis).normalize();
    let ring = |p: DVec3, half: [f32; 2]| Ring {
        anchor: (p - m.origin).as_vec3(),
        right: u.as_vec3(),
        up: v.as_vec3(),
        half,
        along: (p - a).length() as f32,
        light: 1.,
        shape: vec![],
        sky: vec![],
    };
    let wh = [(w / 2.) as f32, (h / 2.) as f32];
    let mut rings = vec![ring(a, wh), ring(z, wh)];
    if cap {
        rings.insert(0, ring(a, [0., 0.]));
        rings.push(ring(z, [0., 0.]));
    }
    m.sweeps.push(Sweep {
        template: concrete as u16,
        reach: (a.distance(z) / 2.) as f32,
        rings,
    });
}
fn mesh(b: &Bridge, d: &Dimensions, t: f64) -> Model {
    let mut m = empty(b, DISTRICT_ORANGE, t);
    let right = b.plan.east() * b.right.x + b.plan.north() * b.right.y;
    let mut beam = |a, z, w, h, concrete, cap| member(&mut m, right, a, z, w, h, concrete, cap);
    if t < d.cable_spacing / 2. {
        for p in &b.parts {
            beam(
                p.a,
                p.b,
                p.width,
                p.depth,
                p.material == material::CONCRETE,
                true,
            );
        }
    } else {
        // Once the space between the tower legs is approximately a
        // pixel, merge their stepped sections, preserving the portal.
        for &station in &b.towers {
            for side in [-1., 1.] {
                let mut lo = f64::INFINITY;
                let mut hi = f64::NEG_INFINITY;
                let mut centre = 0.;
                let mut width = 0f64;
                let mut depth = 0f64;
                for part in &b.parts {
                    let p = b.plan.of(part.a);
                    let offset = p.truncate().dot(b.right);
                    if (p.truncate().dot(b.along) - station).abs() > d.cable_spacing
                        || offset * side < d.cable_spacing / 4.
                    {
                        continue;
                    }
                    lo = lo.min(p.z);
                    hi = hi.max(b.plan.of(part.b).z);
                    centre = offset;
                    width = width.max(part.width);
                    depth = depth.max(part.depth);
                }
                if lo < hi {
                    beam(
                        b.point(station, centre, lo),
                        b.point(station, centre, hi),
                        width,
                        depth,
                        false,
                        true,
                    );
                }
            }
            // The highest mapped transverse strut closes the portal.
            if let Some(p) = b
                .parts
                .iter()
                .filter(|p| {
                    p.width > d.cable_spacing * 0.5
                        && (b.plan.of(p.a).truncate().dot(b.along) - station).abs()
                            < d.cable_spacing
                        && p.material != material::CONCRETE
                })
                .max_by(|p, q| b.plan.of(p.b).z.total_cmp(&b.plan.of(q.b).z))
            {
                beam(p.a, p.b, p.width, p.depth, false, true);
            }
        }
    }
    let end = b.towers.len() - 1;
    let s0 = b.towers[0] - d.side_span[0];
    let s1 = b.towers[end] + d.side_span[1];
    let mut stations = vec![s0];
    stations.extend_from_slice(&b.towers);
    stations.push(s1);
    let mut heights = vec![b.road(s0) + d.tie_above_road[0]];
    // The published height is the outside of the steelwork. A cable
    // whose centre reached that height would protrude above its saddle.
    heights.extend(b.tops.iter().map(|top| top - d.cable_diameter / 2.));
    heights.push(b.road(s1) + d.tie_above_road[1]);
    for (i, p) in stations.windows(2).enumerate() {
        let length = p[1] - p[0];
        let sag = if i == 0 || i == stations.len() - 2 {
            (heights[i + 1] - heights[i]).abs() / 4.
        } else {
            d.main_sag
        };
        let z = |f: f64| heights[i] * (1. - f) + heights[i + 1] * f - 4. * sag * f * (1. - f);
        let n = (sag / t).sqrt().ceil().max(2.) as usize;
        for x in [-d.cable_spacing / 2., d.cable_spacing / 2.] {
            for j in 0..n {
                let pos = |k: usize| {
                    let f = k as f64 / n as f64;
                    b.point(p[0] + length * f, x, z(f))
                };
                beam(
                    pos(j),
                    pos(j + 1),
                    d.cable_diameter,
                    d.cable_diameter,
                    false,
                    false,
                );
            }
            // Keep individually spaced hangers while consecutive panels
            // can be distinguished. The shader attenuates subpixel steel.
            if 2. * t < d.hanger_pitch {
                let count = (length / d.hanger_pitch).round() as usize;
                for j in 1..count {
                    let f = j as f64 / count as f64;
                    let s = p[0] + f * length;
                    if z(f) > b.road(s) {
                        beam(
                            b.point(s, x, b.road(s)),
                            b.point(s, x, z(f)),
                            d.hanger_diameter,
                            d.hanger_diameter,
                            false,
                            false,
                        );
                    }
                }
            }
        }
    }
    for (i, s) in [s0, s1].into_iter().enumerate() {
        let [offset, length, width, depth] = d.anchorage[i];
        let sign = if i == 0 { -1. } else { 1. };
        let start = s + sign * offset;
        let end = start + sign * length;
        let roof = |station| b.road(station) - d.anchorage_roof_drop[i];
        let tie = s + sign * d.tie_to_block[i];
        for x in [-d.cable_spacing / 2., d.cable_spacing / 2.] {
            beam(
                b.point(s, x, b.road(s) + d.tie_above_road[i]),
                b.point(tie, x, roof(tie)),
                d.cable_diameter,
                d.cable_diameter,
                false,
                false,
            );
        }
        beam(
            b.point(start, 0., roof(start) - depth / 2.),
            b.point(end, 0., roof(end) - depth / 2.),
            width,
            depth,
            true,
            true,
        );
    }
    m
}
fn main() -> Result<(), String> {
    let args = Args::parse();
    let map = Extract::from_json(&read(&args.map)?)?;
    #[derive(Deserialize)]
    #[serde(tag = "tower_form")]
    enum Design {
        #[serde(rename = "stepped")]
        Stepped(Dimensions),
        #[serde(rename = "cross_braced")]
        Braced(braced::Design),
        #[serde(rename = "self_anchored")]
        SelfAnchored(self_anchored::Design),
    }
    let design: Design = serde_json::from_str(&read(&args.data)?).map_err(|e| e.to_string())?;
    match design {
        Design::SelfAnchored(d) => self_anchored::build(args, map, d),
        Design::Braced(d) => braced::build(args, map, d),
        Design::Stepped(d) => stepped(args, map, d),
    }
}
fn stepped(args: Args, map: Extract, d: Dimensions) -> Result<(), String> {
    let profile: Profile =
        serde_json::from_str(&read(&args.profile)?).map_err(|e| e.to_string())?;
    let b = survey(&map, profile, &d)?;
    b.write_ownership(&args.ownership)?;
    let mut attribution = vec![map.attribution];
    attribution.extend(d.attribution.iter().cloned());
    if d.obstacles.len() != b.towers.len() {
        return Err("each tower needs its obstacle identifier".into());
    }
    let mut positions = std::collections::BTreeMap::new();
    for (i, id) in d.obstacles.iter().enumerate() {
        let station = b.towers[i];
        let top = b.point(station, 0., b.tops[i]);
        positions.insert(id, top.to_array());
    }
    write(
        &args.positions,
        serde_json::to_vec(&positions).map_err(|e| e.to_string())?,
    )?;
    let mut lamps = vec![];
    for i in 0..d.roadway_lamps / 2 {
        let f = (i as f64 + 0.5) / (d.roadway_lamps / 2) as f64;
        let s = b.deck[0][0] * (1. - f) + b.deck.last().unwrap()[0] * f;
        for x in [-d.lamp_offset, d.lamp_offset] {
            lamps.push(lights::Light {
                what: "roadway".into(),
                at: b.point(s, x, b.road(s) + d.lamp_height).to_array(),
                ground: false,
                mount: 0.,
                facing: 0.,
                phase: 0.,
                fixture: d.lamp_fixture,
            });
        }
    }
    let set = lights::Set {
        format: lights::FORMAT,
        name: d.name.clone(),
        attribution: attribution.clone(),
        sources: vec!["Roadway fixture count from the bridge description, uniformly spaced along the surveyed deck. The regional FAA obstacle set supplies the tower fixtures.".into()],
        lights: lamps,
    };
    finish(args, b.plan, set, |t| mesh(&b, &d, t))
}
fn finish(
    args: Args,
    plan: Plan,
    set: lights::Set,
    make: impl Fn(f64) -> Model + Sync,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(&set).map_err(|e| e.to_string())?;
    write(&args.lights, &bytes)?;
    let lights = Some(Lights::of(
        &set,
        std::str::from_utf8(&bytes).map_err(|e| e.to_string())?,
        args.lights_path,
    ));
    if args.path.len() != args.tolerances.len() || args.out.len() != args.path.len() {
        return Err("inconsistent outputs".into());
    }
    let results = laps::parallel::map(&args.tolerances, |i, &t| -> Result<_, String> {
        let model = landmark::occlusion::bake(&make(t));
        let bytes = model.encode();
        write(&args.out[i], &bytes)?;
        let tris = model.mesh();
        let level = Level {
            path: args.path[i].clone(),
            tolerance: t,
            bytes: bytes.len() as u64,
            inflated: model.inflated_size() as u64,
            digest: index::digest(&bytes),
            triangles: tris.indices.len() as u64 / 3,
            pavement: None,
        };
        Ok((level, tris))
    })
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    laps::lap("bake suspension bridge levels");
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = -low;
    for (_, mesh) in &results {
        for v in &mesh.vertices {
            let p = plan.of(mesh.origin + v.position.as_dvec3());
            low = low.min(p);
            high = high.max(p);
        }
    }
    let extent = (high - low) / 2.;
    let centre = plan.position((high + low) / 2.);
    let radius = extent.length();
    let tile = index::owner(centre, radius);
    let entry = Entry {
        name: set.name,
        attribution: set.attribution,
        centre: centre.to_array(),
        half: [
            plan.east() * extent.x,
            plan.north() * extent.y,
            plan.up() * extent.z,
        ]
        .map(|v| v.to_array()),
        radius,
        thickness: 2. * extent.z,
        tile: [tile.level as u32, tile.x, tile.y],
        levels: results.into_iter().map(|p| p.0).collect(),
        lights,
    };
    write(
        &args.entry,
        serde_json::to_vec_pretty(&entry).map_err(|e| e.to_string())?,
    )
}
