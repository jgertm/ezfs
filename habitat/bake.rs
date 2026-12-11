//! Scan-convert dated habitat polygons and pack near-detail candidates.
use clap::Parser;
use habitat::*;
use map_areas::Area;
use osmpbf::Element;
use road_design::{Jurisdiction, rules};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
};

type Point = (f64, f64); // latitude, longitude
// Central Bay Area, with the entire county survey inside the window.
const BOUNDS: [f64; 4] = [37.0, -123.0625, 38.125, -121.6875];
const SURVEY: u8 = 8;
const WOOD: u8 = 7;
const BLOCKED: u8 = 255;
const LAT_METRES: f64 = 111_000.;
const LON_METRES: f64 = 88_000.;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    map: PathBuf,
    #[arg(long)]
    survey: PathBuf,
    #[arg(long)]
    cover: PathBuf,
    #[arg(long)]
    roots: PathBuf,
    #[arg(long)]
    report: PathBuf,
}

fn polygon(class: u8, lines: Vec<Vec<Point>>) -> Area {
    let bounds = lines.iter().flatten().fold(
        [90f64, 180f64, -90f64, -180f64],
        |[s, w, n, e], &(lat, lon)| [s.min(lat), w.min(lon), n.max(lat), e.max(lon)],
    );
    Area {
        class,
        lines,
        bounds,
    }
}

fn in_window((lat, lon): Point, pad: f64) -> bool {
    let [s, w, n, e] = BOUNDS;
    (s - pad..n + pad).contains(&lat) && (w - pad..e + pad).contains(&lon)
}

fn survey(path: &Path) -> Result<Vec<Area>, String> {
    type Feature = (u32, u8, Vec<Vec<Vec<[f64; 2]>>>);
    let gzip = fs::read(path).map_err(|e| e.to_string())?;
    // The checked-in input is a single gzip member, without optional flags.
    let data = gzip
        .strip_prefix(&[0x1f, 0x8b, 8, 0])
        .filter(|b| b.len() >= 14)
        .ok_or("invalid habitat gzip")?;
    let json =
        miniz_oxide::inflate::decompress_to_vec_with_limit(&data[6..data.len() - 8], 128 << 20)
            .map_err(|e| format!("habitat gzip: {e:?}"))?;
    let features: Vec<Feature> = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
    Ok(features
        .into_iter()
        .flat_map(|(_, class, polygons)| {
            polygons.into_iter().map(move |rings| {
                polygon(
                    SURVEY + class,
                    rings
                        .into_iter()
                        .map(|ring| ring.into_iter().map(|[lon, lat]| (lat, lon)).collect())
                        .collect(),
                )
            })
        })
        .collect())
}

fn scan(cover: &mut Cover, area: &Area) {
    let [south, west, north, east] = BOUNDS;
    if !area.reaches(south, west, north, east) {
        return;
    }
    let first = |v: f64| (v * SCALE - 0.5).ceil() as i32;
    let r0 = first(area.bounds[0].max(south));
    let r1 = first(area.bounds[2].min(north));
    let mut rows = vec![Vec::new(); (r1 - r0) as usize];
    for edge in area.lines.iter().flat_map(|ring| ring.windows(2)) {
        let [(y0, x0), (y1, x1)] = [edge[0], edge[1]];
        for row in first(y0.min(y1)).max(r0)..first(y0.max(y1)).min(r1) {
            let x = x0 + (degrees(row) - y0) * (x1 - x0) / (y1 - y0);
            rows[(row - r0) as usize].push(x);
        }
    }
    for (offset, mut crossings) in rows.into_iter().enumerate() {
        crossings.sort_unstable_by(f64::total_cmp);
        for pair in crossings.chunks_exact(2) {
            cover.paint(
                r0 + offset as i32,
                first(pair[0].max(west)),
                first(pair[1].min(east)),
                area.class,
            );
        }
    }
}

fn area_class<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Option<u8> {
    let tags: HashMap<_, _> = tags.collect();
    let tag = |key| tags.get(key).copied().unwrap_or("");
    match (tag("natural"), tag("landuse"), tag("wetland")) {
        ("wetland", _, "saltmarsh") => Some(SALT_MARSH),
        ("wetland", _, "marsh" | "reedbed" | "wet_meadow" | "fen") => Some(FRESH_MARSH),
        ("wetland", _, "swamp") => Some(RIPARIAN),
        ("scrub", _, _) => Some(SCRUB),
        ("grassland", _, _) | (_, "meadow", _) => Some(GRASS),
        (_, "grass", _) => Some(MANAGED),
        ("wood", _, _) | (_, "forest", _) => Some(WOOD),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Segment {
    a: Point,
    b: Point,
    half_width: f64,
}

impl Segment {
    fn delta(self) -> (f64, f64) {
        (
            (self.b.0 - self.a.0) * LAT_METRES,
            (self.b.1 - self.a.1) * LON_METRES,
        )
    }

    fn within(self, point: Point, margin: f64) -> bool {
        let (y, x) = (
            (point.0 - self.a.0) * LAT_METRES,
            (point.1 - self.a.1) * LON_METRES,
        );
        let (dy, dx) = self.delta();
        let t = ((y * dy + x * dx) / (dy * dy + dx * dx).max(1e-9)).clamp(0., 1.);
        (y - t * dy).hypot(x - t * dx) < self.half_width + margin
    }
}

const MASK_SCALE: f64 = 512.;
type MaskCell = (i32, i32);

fn mask_cell((lat, lon): Point) -> MaskCell {
    (
        (lat * MASK_SCALE).floor() as i32,
        (lon * MASK_SCALE).floor() as i32,
    )
}

#[derive(Default)]
struct Masks {
    roads: laps::ids::CellMap<Vec<Segment>>,
    paved: laps::ids::CellMap<Vec<usize>>,
    outlines: Vec<Area>,
}

impl Masks {
    fn road(&mut self, segment: Segment) {
        let pad = (segment.half_width + 3.) / LON_METRES;
        let (a, b) = (segment.a, segment.b);
        let (y0, x0) = mask_cell((a.0.min(b.0) - pad, a.1.min(b.1) - pad));
        let (y1, x1) = mask_cell((a.0.max(b.0) + pad, a.1.max(b.1) + pad));
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.roads.entry((y, x)).or_default().push(segment);
            }
        }
    }

    fn area(&mut self, area: Area) {
        let [s, w, n, e] = area.bounds;
        let (y0, x0) = mask_cell((s, w));
        let (y1, x1) = mask_cell((n, e));
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.paved
                    .entry((y, x))
                    .or_default()
                    .push(self.outlines.len());
            }
        }
        self.outlines.push(area);
    }

    fn blocked(&self, point: Point, margin: f64) -> bool {
        let cell = mask_cell(point);
        self.roads
            .get(&cell)
            .is_some_and(|roads| roads.iter().any(|s| s.within(point, margin)))
            || self.paved.get(&cell).is_some_and(|ids| {
                ids.iter()
                    .any(|&i| self.outlines[i].contains(point.0, point.1))
            })
    }
}

enum Way {
    Hedge,
    Road(f64),
    Paved,
}

// Build from the same road rules the renderer uses. A median needs its own
// mapped grass polygon or hedge, with clearance from both carriageways.
/// A node of the map with where it is, if `ways` needs it.
fn near(id: i64, point: Point) -> Option<(i64, Point)> {
    in_window(point, 0.025).then_some((id, point))
}

/// `nodes` are what `near` gave for every node of the map.
fn ways(map: &mapfile::Map, mut nodes: Vec<(i64, Point)>, masks: &mut Masks) -> Result<Vec<Vec<Point>>, String> {
    // A sorted list, searched: a hash map of these millions of nodes is
    // filled on one core.
    if !nodes.is_sorted_by_key(|node| node.0) {
        laps::parallel::sort_by(&mut nodes, |a, b| a.0.cmp(&b.0));
    }
    let place = |id: i64| nodes.binary_search_by_key(&id, |node| node.0).ok().map(|n| nodes[n].1);
    let ways = map.gather(mapfile::WAYS, |element, out| {
        let Element::Way(way) = element else { return };
        if !way
            .refs()
            .any(|id| place(id).is_some_and(|p| in_window(p, 0.001)))
        {
            return;
        }
        let tag = |key: &str| way.tags().find(|&(k, _)| k == key).map(|(_, v)| v);
        let kind = if tag("barrier") == Some("hedge") {
            Way::Hedge
        } else if tag("building").is_some_and(|v| v != "no")
            || tag("amenity") == Some("parking")
            || matches!(tag("aeroway"), Some("apron" | "helipad"))
            || matches!(
                tag("landuse"),
                Some("industrial" | "commercial" | "retail" | "construction")
            )
            || tag("area") == Some("yes") && tag("highway").is_some()
        {
            Way::Paved
        } else if let Some(kind @ ("runway" | "taxiway")) = tag("aeroway") {
            let width = tag("width")
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| (1.0..150.).contains(v))
                .unwrap_or(if kind == "runway" { 46. } else { 18. });
            Way::Road(width * 0.5)
        } else if let Ok(Some(road)) = rules::describe(&tag, Jurisdiction::UsCa) {
            Way::Road(road.width * 0.5)
        } else {
            return;
        };
        // Preserve missing-node breaks at the outside of the padded window.
        out.push((
            kind,
            way.refs().map(place).collect::<Vec<_>>(),
        ));
    })?;
    laps::lap("habitats: ways");
    let mut hedges = Vec::new();
    for (kind, points) in ways {
        match kind {
            Way::Paved => {
                if points.len() >= 4
                    && points.first() == points.last()
                    && let Some(ring) = points.into_iter().collect::<Option<Vec<_>>>()
                {
                    masks.area(polygon(BLOCKED, vec![ring]));
                }
            }
            Way::Road(half_width) => {
                for pair in points.windows(2) {
                    if let [Some(a), Some(b)] = pair {
                        masks.road(Segment {
                            a: *a,
                            b: *b,
                            half_width,
                        });
                    }
                }
            }
            Way::Hedge => {
                hedges.extend(
                    points
                        .split(Option::is_none)
                        .filter(|line| line.len() > 1)
                        .map(|line| line.iter().flatten().copied().collect()),
                );
            }
        }
    }
    Ok(hedges)
}

type Root = (u8, f64, f64, f32);

fn scatter(key: (i32, i32), tile: &mut [u8], masks: &Masks) -> ([u64; 7], Vec<Root>) {
    let mut counts = [0; 7];
    let mut roots = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let row = y + key.0 * SIDE;
            let col = x + key.1 * SIDE;
            let slot = &mut tile[(y * SIDE + x) as usize];
            *slot = match *slot {
                WOOD => 0,
                class if class > SURVEY => class - SURVEY,
                class => class,
            };
            let class = *slot;
            if class == 0 {
                continue;
            }
            let point = (degrees(row), degrees(col));
            if masks.blocked(point, 0.) {
                *slot = 0;
                continue;
            }
            counts[class as usize] += 1;
            // One candidate per occupied lattice cell at most. Sparse
            // cohorts use a world-space hash, so drawing tiles never place
            // a second copy or reset a pattern along an edge.
            let seed = noise::xxh32(0x48c7c057, &[row as u32, col as u32]);
            let density = match class {
                SCRUB => 50,
                GRASS => 12,
                SALT_MARSH => 56,
                FRESH_MARSH => 38,
                RIPARIAN => 46,
                _ => 5,
            };
            if seed & 255 >= density {
                continue;
            }
            let lat = point.0 + (f64::from((seed >> 8) & 255) / 255. - 0.5) * 0.8 / SCALE;
            let lon = point.1 + (f64::from((seed >> 16) & 255) / 255. - 0.5) * 0.8 / SCALE;
            if !masks.blocked((lat, lon), 2.5) {
                roots.push((class, lat, lon, 0.));
            }
        }
    }
    (counts, roots)
}

fn hedge_roots(lines: &[Vec<Point>], masks: &Masks) -> Vec<Root> {
    let mut roots = Vec::new();
    for line in lines {
        let mut remaining = 0.65;
        for edge in line.windows(2) {
            let (a, b) = (edge[0], edge[1]);
            let (dy, dx) = Segment {
                a,
                b,
                half_width: 0.,
            }
            .delta();
            let length = dy.hypot(dx);
            while remaining < length {
                let t = remaining / length;
                let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                if in_window(p, 0.) && !masks.blocked(p, 0.65) {
                    roots.push((HEDGE, p.0, p.1, dy.atan2(dx) as f32));
                }
                remaining += 1.3;
            }
            remaining -= length;
        }
    }
    roots
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let mut cover = Cover::default();
    let map = mapfile::Map::open(&args.map)?;
    let outlines = map_areas::outlines(&map, |tags| [area_class(tags)])?;
    // One pass over the map's nodes, which are most of it: for the
    // outlines' nodes and for those of the hedges, roads and paved ground.
    let (corners, nodes) = map.fold(
        mapfile::NODES,
        || (Vec::new(), Vec::new()),
        |element, (corners, nodes)| {
            let (id, point) = match element {
                Element::Node(n) => (n.id(), (n.lat(), n.lon())),
                Element::DenseNode(n) => (n.id(), (n.lat(), n.lon())),
                _ => return,
            };
            corners.extend(outlines.node(id, point.0, point.1));
            nodes.extend(near(id, point));
        },
        |mut all, mut block| {
            all.0.append(&mut block.0);
            all.1.append(&mut block.1);
            all
        },
    )?;
    laps::lap("habitats: the map's nodes");
    let [osm] = outlines.areas(corners);
    let survey = survey(&args.survey)?;
    laps::lap("habitats: the survey");
    for area in osm.iter().chain(&survey) {
        scan(&mut cover, area);
    }
    laps::lap("habitats: areas drawn into the cover");
    let mut masks = Masks::default();
    let hedges = ways(&map, nodes, &mut masks)?;
    laps::lap("habitats: hedges, roads and paved ground");
    let mut counts = [0; 7];
    let tiles = std::mem::take(cover.tiles_mut())
        .into_iter()
        .collect::<Vec<_>>();
    let results = laps::parallel::map(&tiles, |_, (key, source)| {
        let mut tile = source.clone();
        let (counts, roots) = scatter(*key, &mut tile, &masks);
        (*key, tile, counts, roots)
    });
    laps::lap("habitats: plants scattered");
    let mut roots = hedge_roots(&hedges, &masks);
    for (key, tile, sums, mut candidates) in results {
        cover.tiles_mut().insert(key, tile);
        for (count, sum) in counts.iter_mut().zip(sums) {
            *count += sum;
        }
        roots.append(&mut candidates);
    }
    roots.sort_unstable_by(|a, b| {
        a.1.total_cmp(&b.1)
            .then(a.2.total_cmp(&b.2))
            .then(a.0.cmp(&b.0))
            .then(a.3.total_cmp(&b.3))
    });
    roots.dedup_by_key(|r| (r.0, (r.1 * 1e7).round() as i32, (r.2 * 1e7).round() as i32));
    let mut candidates = BTreeMap::<u8, u64>::new();
    for &(class, ..) in &roots {
        *candidates.entry(class).or_default() += 1;
    }
    let report = serde_json::json!({
        "bounds": BOUNDS, "cells_per_degree": SCALE, "occupied_cells": counts,
        "survey_polygons": survey.len(), "osm_areas_read": osm.len(),
        "osm_hedge_ways": hedges.len(), "candidates": candidates,
    });
    laps::lap("habitats: roots in order");
    cover.write(&args.cover)?;
    fs::write(args.roots, serde_json::to_vec(&roots).unwrap()).map_err(|e| e.to_string())?;
    fs::write(args.report, format!("{report:#}\n")).map_err(|e| e.to_string())?;
    laps::lap("habitats: written");
    Ok(())
}
