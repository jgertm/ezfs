//! The towers and wires of an overhead power line, from the map's way,
//! the heights of the FAA's obstacle file and a measured tower shape
//! (README.md beside this file).
//!
//! The line is cut into groups of a few towers with the spans after
//! them. Each group is a landmark of its own, so that a line many
//! kilometres long is not drawn at its finest level all at once.
#[path = "../../surveyor/src/dof.rs"]
#[allow(dead_code)]
mod dof;

use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec3, Vec2};
use landmark_format::{
    index::{self, Entry, Level},
    mesh::{EMBED, Model, Ring, Sweep, Template, TemplateVertex, material},
    plan::Plan,
};
use landmark_ground::Ground;
use landmark_records::osm::Extract;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "Builds the towers and wires of an overhead power line from the map and the FAA's obstacle file")]
struct Args {
    /// The line and the shape of its towers (`Description`).
    #[arg(long)]
    description: PathBuf,
    /// The OpenStreetMap extract (`osm_extract`).
    #[arg(long)]
    map: PathBuf,
    /// The FAA's Digital Obstacle File for the state, `06-CA.Dat`.
    #[arg(long)]
    dof: PathBuf,
    #[arg(long)]
    terrain: Vec<PathBuf>,
    /// How many landmarks the line comes to, `GROUP` towers each: what
    /// the build expects.
    #[arg(long)]
    groups: usize,
    /// Where the meshes go, and where the site serves that directory.
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    path: String,
    /// The landmarks' entries, a JSON list.
    #[arg(long)]
    entries: PathBuf,
    /// The tops of the lit towers, for `surveyor obstacles --positions`.
    #[arg(long)]
    positions: PathBuf,
    /// What was built, and from what: for the tests.
    #[arg(long)]
    survey: PathBuf,
}

/// A line, and the shape all its towers share. Depths are below a
/// tower's top, m; a taller tower has more panels at its foot.
#[derive(Deserialize)]
struct Description {
    name: String,
    /// The mapped line, and its first and last towers drawn.
    way: i64,
    towers: [i64; 2],
    /// Half the body's width down to the waist, and what each metre
    /// below the waist adds.
    head_half: f64,
    waist: f64,
    taper: f64,
    /// The levels where bracing panels meet, down to `panels`' last;
    /// below it each panel is `panel` high.
    panels: Vec<f64>,
    panel: f64,
    /// The arms, their reach from the axis, and how far above its arm
    /// an arm's upper chord meets the body.
    arms: Vec<f64>,
    arm_reach: f64,
    arm_rise: f64,
    /// A strain tower's arms.
    strain_arms: Vec<f64>,
    /// From an arm down to its conductor.
    insulator: f64,
    leg_width: f64,
    brace_width: f64,
    insulator_width: f64,
    conductor_width: f64,
    /// The constant of the wires' catenary: tension over weight, m.
    catenary: f64,
    /// The concrete frame's top above the water, its depth, and the
    /// width of its beams and of the piers at its corners.
    footing: Footing,
    #[serde(rename = "sources")]
    _sources: Vec<String>,
}

#[derive(Deserialize)]
struct Footing {
    above_water: f64,
    depth: f64,
    beam: f64,
    pier: f64,
}

/// How far a mapped tower may be from an obstacle of the FAA's file to
/// be that obstacle, m: a choice, a twentieth of a span or less.
const SAME_TOWER: f64 = 30.0;
/// The FAA's kind of obstacle that is a tower of a power line.
const KIND: &str = "T-L TWR";
/// A tower on land stands on piers this high above the ground, m. A rule.
const ABOVE_GROUND: f64 = 0.5;

/// Where the line bends by more than this, degrees, its wires pull at
/// the tower's arms and do not hang from them. A rule: hung insulators
/// would swing toward the inside of the bend. The 2025 lidar has the
/// wires at arm level at the bend of 8 degrees on the Hayward shore.
const BEND: f64 = 5.0;

/// How many towers a group has, each with the span after it: a choice.
const GROUP: usize = 4;

/// The levels' tolerances, m. The second starts where the wires, which
/// are thinner than `index::left_out` of it, have faded out.
const TOLERANCES: [f64; 5] = [0.1, 0.5, 2.0, 4.0, 8.0];

#[derive(Clone, Serialize)]
struct Tower {
    node: i64,
    obstacle: Option<String>,
    lat: f64,
    lon: f64,
    /// The ground or water drawn there, above the ellipsoid, m.
    ground: f64,
    in_water: bool,
    height: f64,
    /// Whether the wires pull at its arms, their insulators in line with
    /// them, or hang below.
    strain: bool,
    #[serde(skip)]
    frame: Frame,
}

/// A tower's own axes: its foot, along the line, across it, and up.
#[derive(Clone, Copy, Default)]
struct Frame {
    foot: DVec3,
    along: DVec3,
    across: DVec3,
    up: DVec3,
}

impl Tower {
    /// A point `depth` below the top.
    fn at(&self, along: f64, across: f64, depth: f64) -> DVec3 {
        let f = self.frame;
        f.foot + f.along * along + f.across * across + f.up * (self.height - depth)
    }
}

fn earth(lat: f64, lon: f64, height: f64) -> DVec3 {
    geodesy::to_ecef(Geodetic::from_degrees(lat, lon, height))
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let read = |p: &PathBuf| fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let line: Description = serde_json::from_str(&read(&args.description)?).map_err(|e| e.to_string())?;
    if line.arms.len() != line.strain_arms.len() {
        return Err("a strain tower has as many arms as the others".into());
    }
    let map = Extract::from_json(&read(&args.map)?)?;
    let ground = Ground::new(&args.terrain, 13)?;
    let bytes = fs::read(&args.dof).map_err(|e| format!("{}: {e}", args.dof.display()))?;
    let text: String = bytes.iter().map(|&b| b as char).collect();
    let (towers, positions) = towers(&line, &map, &text, &ground)?;
    if towers.len().div_ceil(GROUP) != args.groups {
        return Err(format!("{} towers are {} groups, not {}", towers.len(), towers.len().div_ceil(GROUP), args.groups));
    }
    laps::lap("towers");

    fs::create_dir_all(&args.out).map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    for (n, first) in (0..towers.len()).step_by(GROUP).enumerate() {
        entries.push(group(&args, &line, &map.attribution, &towers, first, n)?);
    }
    laps::lap("meshes");
    write(&args.entries, &entries)?;
    write(&args.positions, &positions)?;
    write(&args.survey, &serde_json::json!({"snapshot": map.snapshot, "towers": towers}))
}

/// The line's towers in order, and the tops of the lit ones by the
/// FAA's number.
fn towers(line: &Description, map: &Extract, dof: &str, ground: &Ground) -> Result<(Vec<Tower>, BTreeMap<String, [f64; 3]>), String> {
    let way = map.way(line.way).ok_or(format!("no way {}", line.way))?;
    let place = |id: i64| way.nodes.iter().position(|&n| n == id).ok_or(format!("way {} has no node {id}", line.way));
    let (from, to) = (place(line.towers[0])?, place(line.towers[1])?);
    let nodes = way.nodes.get(from..=to).ok_or("the line's first tower is after its last")?;
    let mut towers = Vec::new();
    for &id in nodes {
        let node = map.node(id).ok_or(format!("node {id} is not in the extract"))?;
        if node.tags.get("power").is_none_or(|v| v != "tower") {
            continue;
        }
        let (height, water) = ground.height_and_water(node.lat, node.lon).ok_or(format!("tower {id} is outside the terrain"))?;
        towers.push(Tower { node: id, obstacle: None, lat: node.lat, lon: node.lon, ground: height, in_water: water > 0.5, height: 0.0, strain: false, frame: Frame::default() });
    }
    if towers.len() < 2 {
        return Err("a line has two towers or more".into());
    }
    let edge = |f: fn(f64, f64) -> f64, of: fn(&Tower) -> f64| towers.iter().map(of).reduce(f).unwrap_or_default();
    let bounds = [edge(f64::min, |t| t.lat) - 0.001, edge(f64::min, |t| t.lon) - 0.001, edge(f64::max, |t| t.lat) + 0.001, edge(f64::max, |t| t.lon) + 0.001];
    let mut positions = BTreeMap::new();
    for o in dof::within(dof, bounds)?.into_iter().filter(|o| o.kind == KIND) {
        let at = earth(o.lat, o.lon, 0.0);
        let Some(tower) = towers.iter_mut().find(|t| earth(t.lat, t.lon, 0.0).distance(at) < SAME_TOWER) else { continue };
        if let Some(other) = tower.obstacle.replace(o.number.clone()) {
            return Err(format!("tower {} is both {other} and {}", tower.node, o.number));
        }
        tower.height = o.agl;
        if !dof::lights(&o).is_empty() {
            positions.insert(o.number, earth(tower.lat, tower.lon, tower.ground + tower.height).to_array());
        }
    }
    // A tower the FAA does not list: between the listed ones beside it.
    let listed: Vec<usize> = (0..towers.len()).filter(|&i| towers[i].obstacle.is_some()).collect();
    for i in 0..towers.len() {
        if towers[i].obstacle.is_none() {
            let before = listed.iter().rev().find(|&&j| j < i).ok_or("the FAA does not list the line's first tower")?;
            let after = listed.iter().find(|&&j| j > i).ok_or("the FAA does not list the line's last tower")?;
            let share = (i - before) as f64 / (after - before) as f64;
            towers[i].height = towers[*before].height + (towers[*after].height - towers[*before].height) * share;
        }
    }
    // Each tower's arms are square to the line, or halve its angle: the
    // whole mapped line's, which goes on past the towers drawn.
    let mapped: Vec<_> = way.nodes.iter().filter_map(|&id| map.node(id)).filter(|n| n.tags.get("power").is_some_and(|v| v == "tower")).collect();
    for t in &mut towers {
        let i = mapped.iter().position(|n| n.id == t.node).ok_or(format!("tower {} is not mapped", t.node))?;
        let up = Plan::at(Geodetic::from_degrees(t.lat, t.lon, 0.0)).up();
        let foot = earth(t.lat, t.lon, t.ground);
        let toward = |j: Option<usize>| {
            j.and_then(|j| mapped.get(j)).map(|n| {
                let v = earth(n.lat, n.lon, t.ground) - foot;
                (v - up * v.dot(up)).normalize()
            })
        };
        let (before, after) = (toward(i.checked_sub(1)).map(|v| -v), toward(Some(i + 1)));
        let along = (before.unwrap_or_default() + after.unwrap_or_default()).normalize();
        t.strain = match (mapped[i].tags.get("line_attachment").map(String::as_str), before, after) {
            (Some("suspension"), ..) => false,
            (_, Some(a), Some(b)) => a.angle_between(b).to_degrees() > BEND,
            _ => true,
        };
        t.frame = Frame { foot, along, across: up.cross(along), up };
    }
    Ok((towers, positions))
}

/// The templates of every model, by number.
const STEEL: u16 = 0;
const WIRE: u16 = 1;
const WALL: u16 = 2;
const TOP: u16 = 3;

/// A regular polygon, its normals away from the axis.
fn polygon(sides: u16, material: u8) -> Template {
    let vertices = (0..sides)
        .map(|k| {
            let (v, u) = (std::f32::consts::TAU * f32::from(k) / f32::from(sides)).sin_cos();
            TemplateVertex { u, v, normal: [u, v, 0.0], material, light: 1.0, across: 0.0 }
        })
        .collect();
    Template { vertices, edges: (0..sides).map(|k| [(k + 1) % sides, k]).collect() }
}

/// A square with flat sides, or, `facing_up`, the flat top it closes to.
fn square(facing_up: bool) -> Template {
    let corners = [Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0)];
    let mut t = Template::default();
    for k in 0..4 {
        let (a, b) = (corners[k], corners[(k + 1) % 4]);
        let n = (a + b) / 2.0;
        // A ring's third axis, `up × right`, is against the sweep.
        let normal = if facing_up { [0.0, 0.0, -1.0] } else { [n.x, n.y, 0.0] };
        t.vertices.extend([a, b].map(|p| TemplateVertex { u: p.x, v: p.y, normal, material: material::CONCRETE, light: 1.0, across: p.x + p.y }));
        t.edges.push([2 * k as u16, 2 * k as u16 + 1]);
    }
    t
}

struct Maker<'a> {
    line: &'a Description,
    model: Model,
}

impl Maker<'_> {
    fn new(line: &Description, origin: DVec3, tolerance: f64) -> Maker<'_> {
        let templates = vec![polygon(4, material::GALVANIZED_STEEL), polygon(3, material::GALVANIZED_STEEL), square(false), square(true)];
        Maker { line, model: Model { origin, tolerance: tolerance as f32, lines: vec![], templates, sweeps: vec![] } }
    }

    fn tolerance(&self) -> f64 {
        f64::from(self.model.tolerance)
    }

    /// A round part along `points`, unless it has faded out at this level.
    fn part(&mut self, template: u16, points: &[DVec3], width: f64) {
        if width <= index::left_out(self.tolerance()) {
            return;
        }
        let right = (points[points.len() - 1] - points[0]).normalize().any_orthonormal_vector();
        let mut along = 0.0;
        let rings = (0..points.len())
            .map(|i| {
                let axis = (points[(i + 1).min(points.len() - 1)] - points[i.max(1) - 1]).normalize();
                let right = (right - axis * right.dot(axis)).normalize();
                along += if i > 0 { points[i].distance(points[i - 1]) } else { 0.0 };
                ring(points[i] - self.model.origin, right, right.cross(axis), [width / 2.0; 2], along)
            })
            .collect();
        self.model.sweeps.push(Sweep { template, reach: (along / 2.0) as f32, rings });
    }

    fn member(&mut self, a: DVec3, b: DVec3, width: f64) {
        self.part(STEEL, &[a, b], width);
    }

    /// A concrete block on a tower's axes: its middle, half its sizes
    /// along and across, and its bottom and top above the tower's foot.
    fn block(&mut self, f: Frame, middle: [f64; 2], half: [f64; 2], z: [f64; 2]) {
        // `right × up` points up the block, so its rings go up.
        let ring = |z: f64, half: [f64; 2]| ring(f.foot + f.along * middle[0] + f.across * middle[1] + f.up * z - self.model.origin, f.along, f.across, half, z);
        let wall = Sweep { template: WALL, reach: ((z[1] - z[0]) / 2.0) as f32, rings: vec![ring(z[0], half), ring(z[1], half)] };
        let top = Sweep { template: TOP, reach: half[0].max(half[1]) as f32, rings: vec![ring(z[1], half), ring(z[1], [0.0; 2])] };
        self.model.sweeps.extend([wall, top]);
    }

    fn half(&self, depth: f64) -> f64 {
        self.line.head_half + self.line.taper * (depth - self.line.waist).max(0.0)
    }

    fn tower(&mut self, t: &Tower) {
        let line = self.line;
        // The steel's foot: on the frame above the water, or on piers.
        let base = if t.in_water { line.footing.above_water } else { ABOVE_GROUND };
        let foot = t.height - base;
        let coarse = self.tolerance() >= 4.0;
        let spread = self.half(foot);
        let pier = line.footing.pier / 2.0;
        if coarse {
            let half = spread + if t.in_water { line.footing.beam / 2.0 } else { 0.0 };
            if t.in_water {
                self.block(t.frame, [0.0; 2], [half; 2], [-EMBED, base]);
            }
        } else {
            let top = if t.in_water { base - line.footing.depth } else { base };
            for (x, y) in CORNERS {
                self.block(t.frame, [x * spread, y * spread], [pier; 2], [-EMBED, top]);
            }
            if t.in_water {
                let beam = line.footing.beam / 2.0;
                for side in [-1.0, 1.0] {
                    self.block(t.frame, [side * spread, 0.0], [beam, spread + beam], [top, base]);
                    self.block(t.frame, [0.0, side * spread], [spread - beam, beam], [top, base]);
                }
            }
        }

        // Where a brace has faded out, one bar as wide as an arm's four
        // members stands for a pair of arms.
        let bars = line.brace_width <= index::left_out(self.tolerance());
        if bars {
            for &arm in arms(line, t) {
                self.member(t.at(0.0, -line.arm_reach, arm), t.at(0.0, line.arm_reach, arm), 4.0 * line.brace_width);
            }
        }

        // Far off, the four legs run together: two posts as wide as two
        // legs each, half way out, then one as wide as all four.
        if coarse {
            let posts: &[f64] = if self.tolerance() >= 8.0 { &[0.0] } else { &[-0.5, 0.5] };
            let width = 4.0 * line.leg_width / posts.len() as f64;
            for &p in posts {
                let at = |d: f64| t.at(0.0, p * self.half(d), d);
                let (a, b, c) = (at(0.0), at(line.waist), at(foot));
                self.member(a, b, width);
                self.member(b, c, width);
            }
            return;
        }

        let corner = |half: f64, d: f64| CORNERS.map(|(x, y)| t.at(x * half, y * half, d));
        let [head, waist, bottom] = [0.0, line.waist, foot].map(|d| corner(self.half(d), d));
        for k in 0..4 {
            self.member(head[k], waist[k], line.leg_width);
            self.member(waist[k], bottom[k], line.leg_width);
        }
        for (n, w) in panels(line, foot).windows(2).enumerate() {
            let [a, b] = [w[0], w[1]].map(|d| corner(self.half(d), d));
            for k in 0..4 {
                let j = (k + 1) % 4;
                self.member(a[k], b[j], line.brace_width);
                self.member(a[j], b[k], line.brace_width);
                if n > 0 || w[0] == 0.0 {
                    self.member(a[k], a[j], line.brace_width);
                }
            }
        }
        for (n, &arm) in arms(line, t).iter().enumerate() {
            for side in [-1.0, 1.0] {
                let tip = t.at(0.0, side * line.arm_reach, arm);
                let h = line.head_half;
                for x in [-h, h] {
                    // Left out where `bars` stand for them.
                    self.member(t.at(x, side * h, arm), tip, line.brace_width);
                    self.member(t.at(x, side * h, (arm - line.arm_rise).max(0.0)), tip, line.brace_width);
                }
                if !t.strain {
                    self.member(tip, wire(line, t, side, n), line.insulator_width);
                }
            }
        }
    }

    /// The six wires from a tower to the next. A parabola of the
    /// catenary's sag: 8 cm from the catenary at the most on a 600 m span.
    fn span(&mut self, a: &Tower, b: &Tower) {
        let line = self.line;
        let length = a.frame.foot.distance(b.frame.foot);
        // A chord `s` long is s² / 8c from the curve.
        let pieces = (length / (8.0 * line.catenary * self.tolerance()).sqrt()).ceil().max(1.0) as usize;
        let sag = length * length / (8.0 * line.catenary);
        for arm in 0..line.arms.len() {
            for side in [-1.0, 1.0] {
                let (p, q) = (wire(line, a, side, arm), wire(line, b, side, arm));
                let points: Vec<DVec3> = (0..=pieces)
                    .map(|k| {
                        let x = k as f64 / pieces as f64;
                        p.lerp(q, x) - a.frame.up * (4.0 * sag * x * (1.0 - x))
                    })
                    .collect();
                self.part(WIRE, &points, line.conductor_width);
                for (tower, end, next) in [(a, p, points[1]), (b, q, points[pieces - 1])] {
                    if tower.strain {
                        self.member(end, end + (next - end).normalize() * line.insulator, line.insulator_width);
                    }
                }
            }
        }
    }
}

const CORNERS: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];

fn ring(anchor: DVec3, right: DVec3, up: DVec3, half: [f64; 2], along: f64) -> Ring {
    Ring { anchor: anchor.as_vec3(), right: right.as_vec3(), up: up.as_vec3(), half: half.map(|h| h as f32), along: along as f32, light: 1.0, shape: vec![], sky: vec![] }
}

/// Where a wire hangs from a tower.
fn wire(line: &Description, t: &Tower, side: f64, arm: usize) -> DVec3 {
    t.at(0.0, side * line.arm_reach, arms(line, t)[arm] + if t.strain { 0.0 } else { line.insulator })
}

/// The depths of a tower's arms, from the top one.
fn arms<'a>(line: &'a Description, t: &Tower) -> &'a [f64] {
    if t.strain { &line.strain_arms } else { &line.arms }
}

/// The depths where a tower's panels meet, from its top to its foot.
fn panels(line: &Description, foot: f64) -> Vec<f64> {
    let last = line.panels.last().copied().unwrap_or(0.0);
    let mut out: Vec<f64> = line.panels.iter().copied().chain((1..).map(|k| last + line.panel * k as f64)).take_while(|&d| d < foot - line.panel / 2.0).collect();
    out.push(foot);
    out
}

/// Fails unless every triangle faces where its vertices' normals do.
fn outward(model: &Model) -> Result<(), String> {
    let mesh = model.mesh();
    for t in mesh.indices.chunks(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| &mesh.vertices[i as usize]);
        let n = (b.position - a.position).cross(c.position - a.position);
        if n.length() > 1e-3 && n.dot(a.normal + b.normal + c.normal) <= 0.0 {
            return Err(format!("a triangle faces away from its normals: {n:?} {:?}", a.normal));
        }
    }
    Ok(())
}

/// Writes the levels of the group of towers from `first`, and gives
/// their entry.
fn group(args: &Args, line: &Description, attribution: &str, towers: &[Tower], first: usize, n: usize) -> Result<Entry, String> {
    let own = &towers[first..(first + GROUP).min(towers.len())];
    let middle = own.iter().map(|t| t.frame.foot).sum::<DVec3>() / own.len() as f64;
    let plan = Plan::at(geodesy::from_ecef(middle));
    let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
    let mut levels = Vec::new();
    for (k, tolerance) in TOLERANCES.into_iter().enumerate() {
        let mut maker = Maker::new(line, middle, tolerance);
        for (i, t) in own.iter().enumerate() {
            maker.tower(t);
            if let Some(next) = towers.get(first + i + 1) {
                maker.span(t, next);
            }
        }
        outward(&maker.model)?;
        let bytes = maker.model.encode();
        let file = format!("{n}.{k}.lmk");
        fs::write(args.out.join(&file), &bytes).map_err(|e| e.to_string())?;
        let mesh = maker.model.mesh();
        for v in &mesh.vertices {
            let p = plan.of(middle + v.position.as_dvec3());
            lo = lo.min(p);
            hi = hi.max(p);
        }
        levels.push(Level {
            tolerance,
            path: format!("{}/{file}", args.path),
            bytes: bytes.len() as u64,
            inflated: maker.model.inflated_size() as u64,
            digest: index::digest(&bytes),
            triangles: mesh.indices.len() as u64 / 3,
            pavement: None,
        });
    }
    let half = (hi - lo) / 2.0;
    let centre = plan.position((lo + hi) / 2.0);
    let tile = index::owner(centre, half.length());
    Ok(Entry {
        name: format!("{} {}", line.name, n + 1),
        attribution: vec![attribution.to_string()],
        centre: centre.to_array(),
        half: [plan.east() * half.x, plan.north() * half.y, plan.up() * half.z].map(|v| v.to_array()),
        radius: half.length(),
        // The far level's one post.
        thickness: 4.0 * line.leg_width,
        tile: [u32::from(tile.level), tile.x, tile.y],
        levels,
        lights: None,
    })
}

fn write(path: &PathBuf, value: &impl Serialize) -> Result<(), String> {
    let mut json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    json.push('\n');
    fs::write(path, json).map_err(|e| format!("{}: {e}", path.display()))
}
