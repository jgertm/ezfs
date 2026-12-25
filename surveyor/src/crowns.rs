//! Measure the trees of an area from the vegetation returns of a survey.
//!
//! A grid holds the height of the highest vegetation above the ground. Each
//! crown is the part of that surface that falls away from one top. Two tops
//! are one crown if the surface hardly dips between them. The area's
//! table (`Area`) gives the ground to measure and the rules for kinds.
mod datum;
mod lidar;

use clap::Parser;
use geodesy::Geodetic;
use glam::{DVec2, DVec3};
use landmark::{
    osm::{Extract, Tags},
    plan::Plan,
};
use serde::Deserialize;
use std::{fs, path::PathBuf};
use surveyed_trees::{Basis, Kind, Mask, Shape, Tree, Trees};

#[derive(Parser)]
#[command(about = "Measure the trees of an area from lidar")]
struct Args {
    /// The area: its ground and its rules for kinds (`Area`).
    #[arg(long)]
    area: PathBuf,
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    attribution: String,
    #[arg(long)]
    geoid18: PathBuf,
    #[arg(long)]
    out: PathBuf,
    #[arg(required = true)]
    lidar: Vec<PathBuf>,
}

/// The table of an area, JSON.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Area {
    name: String,
    /// The ground where the measured trees replace the estimated ones.
    include: Vec<Place>,
    /// Ground inside it that stays as it is.
    #[serde(default)]
    exclude: Vec<Place>,
    /// Ground inside it that has no trees at all.
    #[serde(default)]
    bare: Vec<Place>,
    /// The least height of a tree, m.
    least: f64,
    /// The size of the plants against trees: it scales all lengths of the
    /// measurement (`CELL` to `AREA`). Small plants need a small grain.
    #[serde(default = "one")]
    grain: f64,
    /// The first rule that a crown agrees with gives its kind.
    kinds: Vec<Rule>,
}

fn one() -> f64 {
    1.
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Place {
    /// South, west, north and east, degrees.
    Box([f64; 4]),
    /// Latitudes and longitudes of the corners, degrees.
    Ring(Vec<[f64; 2]>),
    /// A closed way of the map.
    Way(i64),
    /// All within `within` metres of the roads with a name.
    Along { name: String, within: f64 },
}

/// Limits are a least and a greatest value. A limit that is absent holds
/// for all crowns.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    kind: Kind,
    basis: Basis,
    /// The height, m.
    height: Option<[f64; 2]>,
    /// The radius of the crown, m.
    radius: Option<[f64; 2]>,
    /// The part of the smallest circle about the crown that it fills: near
    /// 1 for a round crown that stands alone.
    round: Option<[f64; 2]>,
    /// The place.
    on: Option<Place>,
}

/// The side of a cell of the canopy surface, m.
const CELL: f64 = 0.5;
/// The side of a cell of the ground, m.
const GROUND: f64 = 4.;
/// The standard deviation of the smoothing of the surface, m. It removes
/// single branches and keeps the gap between two palms of a row.
const SMOOTH: f64 = 0.6;
/// Two tops are one crown if the lower one rises above the saddle by less
/// than this, m, or this part of its height.
const DIP: [f64; 2] = [0.8, 0.06];
/// Two tops are one crown if they are closer than this, m, and this part
/// of the height of the lower one.
const NEAR: [f64; 2] = [1.2, 0.10];
/// Two tops are never one crown if they are farther apart than this, m, and
/// this part of the height of the higher one.
const FAR: [f64; 2] = [2., 0.35];
/// The least area of a crown, m².
const AREA: f64 = 4.;
/// A mapped tree is a crown's own if it stands within this distance, m.
const MAPPED: f64 = 3.;

struct Grid {
    /// The side of a cell, m, and `Area::grain`.
    size: f64,
    grain: f64,
    width: usize,
    height: usize,
}

impl Grid {
    fn cell(&self, p: DVec2) -> Option<usize> {
        let c = (p / self.size).floor();
        (c.x >= 0. && c.y >= 0. && c.x < self.width as f64 && c.y < self.height as f64).then(|| c.y as usize * self.width + c.x as usize)
    }

    fn about(&self, k: usize) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = ((k % self.width) as i64, (k / self.width) as i64);
        (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy))).filter_map(move |(u, v)| {
            ((u, v) != (x, y) && u >= 0 && v >= 0 && u < self.width as i64 && v < self.height as i64).then(|| v as usize * self.width + u as usize)
        })
    }

    /// The middle of a cell, m.
    fn at(&self, k: usize) -> DVec2 {
        DVec2::new((k % self.width) as f64 + 0.5, (k / self.width) as f64 + 0.5) * self.size
    }
}

/// Gives each empty cell the mean of the cells about it that have a value,
/// ring by ring from the edge of the gap.
fn fill(grid: &Grid, values: &mut [f32]) {
    let mut empty: Vec<usize> = (0..values.len()).filter(|&k| !values[k].is_finite()).collect();
    while !empty.is_empty() {
        let found: Vec<(usize, f32)> = empty
            .iter()
            .filter_map(|&k| {
                let known: Vec<f32> = grid.about(k).map(|n| values[n]).filter(|v| v.is_finite()).collect();
                (!known.is_empty()).then(|| (k, known.iter().sum::<f32>() / known.len() as f32))
            })
            .collect();
        if found.is_empty() {
            return;
        }
        for (k, v) in found {
            values[k] = v;
        }
        empty.retain(|&k| !values[k].is_finite());
    }
}

/// The surface smoothed by a normal curve, first along the rows and then
/// along the columns.
fn smooth(grid: &Grid, surface: &[f32]) -> Vec<f32> {
    let sigma = SMOOTH * grid.grain / grid.size;
    let reach = (3. * sigma).ceil() as i64;
    let weights: Vec<f32> = (-reach..=reach).map(|d| (-0.5 * (d as f64 / sigma).powi(2)).exp() as f32).collect();
    let total: f32 = weights.iter().sum();
    let pass = |from: &[f32], (dx, dy): (i64, i64)| -> Vec<f32> {
        let rows = laps::parallel::map_range(grid.height, |y| {
            (0..grid.width)
                .map(|x| {
                    weights
                        .iter()
                        .zip(-reach..)
                        .map(|(w, d)| {
                            let (u, v) = (x as i64 + d * dx, y as i64 + d * dy);
                            let inside = u >= 0 && v >= 0 && u < grid.width as i64 && v < grid.height as i64;
                            if inside { w * from[v as usize * grid.width + u as usize] } else { 0. }
                        })
                        .sum::<f32>()
                        / total
                })
                .collect::<Vec<f32>>()
        });
        rows.concat()
    };
    pass(&pass(surface, (1, 0)), (0, 1))
}

struct Crown {
    /// The highest cell.
    top: usize,
    height: f32,
    parent: usize,
}

fn root(crowns: &mut [Crown], mut c: usize) -> usize {
    while crowns[c].parent != c {
        crowns[c].parent = crowns[crowns[c].parent].parent;
        c = crowns[c].parent;
    }
    c
}

/// The cells of each crown. Cells join from the highest to the lowest: a
/// cell belongs to the nearest top of the crowns it touches.
fn crowns(grid: &Grid, surface: &[f32], least: f64) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..surface.len()).filter(|&k| f64::from(surface[k]) >= least).collect();
    laps::parallel::sort_by(&mut order, |&a, &b| surface[b].total_cmp(&surface[a]).then(a.cmp(&b)));
    let mut of = vec![usize::MAX; surface.len()];
    let mut all: Vec<Crown> = Vec::new();
    for &k in &order {
        let mut touched: Vec<usize> = Vec::new();
        for n in grid.about(k) {
            if of[n] != usize::MAX {
                let c = root(&mut all, of[n]);
                if !touched.contains(&c) {
                    touched.push(c);
                }
            }
        }
        if touched.is_empty() {
            of[k] = all.len();
            all.push(Crown { top: k, height: surface[k], parent: all.len() });
            continue;
        }
        // The first crown is the highest: crowns are numbered by their tops.
        touched.sort_unstable();
        let place = |c: usize| grid.at(all[c].top);
        of[k] = *touched.iter().min_by(|&&a, &&b| place(a).distance_squared(grid.at(k)).total_cmp(&place(b).distance_squared(grid.at(k)))).unwrap();
        let first = touched[0];
        for &c in &touched[1..] {
            let (high, low) = (f64::from(all[first].height), f64::from(all[c].height));
            let apart = place(first).distance(place(c));
            let same = low - f64::from(surface[k]) < (DIP[0] * grid.grain).max(DIP[1] * low) || apart < NEAR[0] * grid.grain + NEAR[1] * low;
            if same && apart < FAR[0] * grid.grain + FAR[1] * high {
                all[c].parent = first;
                break;
            }
        }
    }
    let mut cells = vec![Vec::new(); all.len()];
    for k in 0..surface.len() {
        if of[k] != usize::MAX {
            cells[root(&mut all, of[k])].push(k);
        }
    }
    cells.retain(|c| c.len() as f64 * grid.size * grid.size >= AREA * grid.grain * grid.grain);
    cells
}

/// The kind that the map gives a tree.
fn mapped(tags: &Tags) -> Option<Kind> {
    let name = ["species", "genus", "taxon"].iter().find_map(|k| tags.get(*k)).map(String::as_str).unwrap_or("");
    let has = |names: &[&str]| names.iter().any(|n| name.contains(n));
    if has(&["Phoenix", "Washingtonia", "Palm"]) || tags.get("leaf_type").is_some_and(|v| v == "palm") {
        Some(Kind::Palm)
    } else if has(&["Sequoia", "Sequoiadendron"]) {
        Some(Kind::Redwood)
    } else if has(&["Eucalyptus", "Corymbia"]) {
        Some(Kind::Eucalyptus)
    } else if has(&["Pinus", "Cupressus", "Hesperocyparis", "Cedrus"]) || tags.get("leaf_type").is_some_and(|v| v == "needleleaved") {
        Some(Kind::Conifer)
    } else if has(&["Quercus"]) {
        Some(Kind::LiveOak)
    } else if !name.is_empty() || tags.get("leaf_type").is_some_and(|v| v == "broadleaved") {
        Some(Kind::Broadleaf)
    } else {
        None
    }
}

fn shapes(map: &Extract, place: &Place) -> Result<Vec<Shape>, String> {
    let points = |line: Vec<(f64, f64)>| line.into_iter().map(|(lat, lon)| [lat, lon]).collect::<Vec<_>>();
    Ok(match place {
        &Place::Box([s, w, n, e]) => vec![Shape::Ring(vec![[s, w], [s, e], [n, e], [n, w]])],
        Place::Ring(ring) => vec![Shape::Ring(ring.clone())],
        &Place::Way(id) => vec![Shape::Ring(points(map.outline(id)?))],
        Place::Along { name, within } => {
            // Not the ways of the same name that only serve a building.
            let lines: Vec<_> = map
                .ways
                .iter()
                .filter(|w| w.tags.get("name") == Some(name) && w.tags.get("highway").is_some_and(|v| v != "service"))
                .filter_map(|w| map.line(w))
                .map(|line| Shape::Strip { line: points(line), half: *within })
                .collect();
            if lines.is_empty() {
                return Err(format!("the map has no road named {name}"));
            }
            lines
        }
    })
}

/// Half the width of a carriageway where no trunk stands, m: one lane and
/// its share of the kerb. A crown over a road has its middle outside it.
fn carriageway(tags: &Tags) -> Option<f64> {
    let lanes = |least: f64| tags.get("lanes").and_then(|v| v.parse::<f64>().ok()).map_or(least, |n| 1.6 * n);
    match tags.get("highway")?.as_str() {
        "motorway" | "trunk" | "primary" | "secondary" | "tertiary" | "residential" | "unclassified" => Some(lanes(3.)),
        "service" => Some(1.5),
        _ => None,
    }
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let map = Extract::read(&args.map)?;
    let area: Area = serde_json::from_slice(&fs::read(&args.area).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", args.area.display()))?;
    let all = |places: &[Place]| places.iter().map(|p| shapes(&map, p)).collect::<Result<Vec<_>, _>>().map(|s| s.concat());
    let mask = Mask { include: all(&area.include)?, exclude: all(&area.exclude)? };
    let bare = all(&area.bare)?;
    let rules: Vec<_> = area.kinds.iter().map(|r| Ok((r, r.on.as_ref().map(|p| shapes(&map, p)).transpose()?))).collect::<Result<Vec<_>, String>>()?;

    // The rectangle about the ground and enough more for whole crowns.
    let corners: Vec<([f64; 2], f64)> = mask
        .include
        .iter()
        .flat_map(|s| match s {
            Shape::Ring(ring) => ring.iter().map(|&p| (p, 0.)).collect::<Vec<_>>(),
            Shape::Strip { line, half } => line.iter().map(|&p| (p, *half)).collect(),
        })
        .collect();
    let middle = corners.iter().map(|c| DVec2::from_array(c.0)).sum::<DVec2>() / corners.len() as f64;
    let plan = Plan::at(Geodetic::from_degrees(middle.x, middle.y, 0.));
    let place = |lat: f64, lon: f64| plan.of(geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.))).truncate();
    let lo = corners.iter().map(|&(p, r)| place(p[0], p[1]) - r).reduce(DVec2::min).ok_or("no ground to measure")? - 20.;
    let hi = corners.iter().map(|&(p, r)| place(p[0], p[1]) + r).reduce(DVec2::max).ok_or("no ground to measure")? + 20.;
    let grain = area.grain;
    let cells = |size: f64| Grid { size, grain, width: ((hi.x - lo.x) / size).ceil() as usize, height: ((hi.y - lo.y) / size).ceil() as usize };
    let (grid, coarse) = (cells(CELL * grain), cells(GROUND));

    // Low, medium and high vegetation (classes 3 to 5) and the ground.
    let survey = lidar::covering(&args.lidar, &plan, [lo.x, lo.y, hi.x, hi.y], &args.geoid18, &|r| {
        if !matches!(r.class, 2..=5) {
            return None;
        }
        let p = plan.of_geodetic(r.geodetic()).truncate() - lo;
        let ground = r.class == 2;
        let cell = if ground { coarse.cell(p) } else { grid.cell(p) }?;
        Some((cell as u32, r.height as f32, ground))
    })?;
    if survey.adjustment != datum::Nad83::Adjustment2011 {
        return Err(format!("unsupported survey datum {}", survey.crs));
    }
    laps::lap("read the survey");
    let mut floor = vec![f32::INFINITY; coarse.width * coarse.height];
    let mut surface = vec![f32::NEG_INFINITY; grid.width * grid.height];
    for (cell, height, ground) in survey.returns {
        let cell = cell as usize;
        if ground { floor[cell] = floor[cell].min(height) } else { surface[cell] = surface[cell].max(height) }
    }
    fill(&coarse, &mut floor);
    let ground = |p: DVec2| -> f32 {
        let q = p / GROUND - 0.5;
        let (c, f) = (q.floor(), q - q.floor());
        let at = |dx: f64, dy: f64| {
            let x = (c.x + dx).clamp(0., coarse.width as f64 - 1.) as usize;
            let y = (c.y + dy).clamp(0., coarse.height as f64 - 1.) as usize;
            f64::from(floor[y * coarse.width + x])
        };
        ((at(0., 0.) * (1. - f.x) + at(1., 0.) * f.x) * (1. - f.y) + (at(0., 1.) * (1. - f.x) + at(1., 1.) * f.x) * f.y) as f32
    };
    for (k, h) in surface.iter_mut().enumerate() {
        *h = if h.is_finite() { (*h - ground(grid.at(k))).max(0.) } else { 0. };
    }
    // A pulse can pass through a crown: a cell takes the median of the
    // cells about it if most of them are higher.
    let closed: Vec<f32> = laps::parallel::map_range(grid.height, |y| {
        (0..grid.width)
            .map(|x| {
                let k = y * grid.width + x;
                let mut about: Vec<f32> = grid.about(k).map(|n| surface[n]).collect();
                about.sort_unstable_by(f32::total_cmp);
                surface[k].max(about[about.len() / 2 - 1])
            })
            .collect::<Vec<_>>()
    })
    .concat();
    let found = crowns(&grid, &smooth(&grid, &closed), area.least);
    laps::lap("find the crowns");

    let named: Vec<(DVec2, Kind)> = map.nodes.iter().filter(|n| n.tags.get("natural").is_some_and(|v| v == "tree")).filter_map(|n| Some((place(n.lat, n.lon), mapped(&n.tags)?))).collect();
    // Where no trunk can stand, with the least and greatest corner of each.
    let mut blocked: Vec<Shape> = map.ways.iter().filter(|w| w.nodes.first() == w.nodes.last() && (w.tags.contains_key("building") || w.tags.get("natural").is_some_and(|v| v == "water"))).filter_map(|w| map.line(w)).map(|l| Shape::Ring(l.into_iter().map(|(a, b)| [a, b]).collect())).collect();
    blocked.extend(map.ways.iter().filter_map(|w| Some(Shape::Strip { half: carriageway(&w.tags)?, line: map.line(w)?.into_iter().map(|(a, b)| [a, b]).collect() })));
    blocked.extend(bare);

    let trees = laps::parallel::map(&found, |_, cells| -> Option<Tree> {
        let middle = cells.iter().map(|&k| grid.at(k)).sum::<DVec2>() / cells.len() as f64;
        let at = middle + lo;
        let there = geodesy::from_ecef(plan.position(DVec3::new(at.x, at.y, 0.)));
        let (lat, lon) = (there.lat.to_degrees(), there.lon.to_degrees());
        if !mask.contains(lat, lon) || blocked.iter().any(|s| s.contains(lat, lon)) {
            return None;
        }
        let height = f64::from(cells.iter().map(|&k| closed[k]).fold(0., f32::max));
        let radius = (cells.len() as f64 * grid.size * grid.size / std::f64::consts::PI).sqrt();
        let reach = cells.iter().map(|&k| grid.at(k).distance(middle)).fold(0., f64::max) + grid.size / 2.;
        let round = (radius / reach).powi(2);
        let within = |limits: Option<[f64; 2]>, v: f64| limits.is_none_or(|[a, b]| (a..=b).contains(&v));
        let own = named.iter().map(|&(p, kind)| (p.distance(at), kind)).filter(|n| n.0 < MAPPED * grain).min_by(|a, b| a.0.total_cmp(&b.0));
        let (kind, basis) = match own {
            Some((_, kind)) => (kind, Basis::Mapped),
            None => {
                let (rule, _) = rules.iter().find(|(r, on)| {
                    within(r.height, height) && within(r.radius, radius) && within(r.round, round) && on.as_ref().is_none_or(|s| s.iter().any(|s| s.contains(lat, lon)))
                })?;
                (rule.kind, rule.basis)
            }
        };
        let digits = |v: f64, n: f64| (v * n).round() / n;
        Some(Tree { lat: digits(lat, 1e7), lon: digits(lon, 1e7), height: digits(height, 100.), radius: digits(radius, 100.), kind, basis })
    });
    let trees: Vec<Tree> = trees.into_iter().flatten().collect();
    laps::lap("name the kinds");
    if trees.is_empty() {
        return Err("the survey shows no trees".into());
    }
    let out = Trees { name: area.name, attribution: vec![map.attribution, args.attribution], mask, trees };
    fs::write(args.out, serde_json::to_vec(&out).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
