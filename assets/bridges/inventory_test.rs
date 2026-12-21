//! Counts the faults of the decks as built, over the whole region: the
//! roadway's grade where it meets the ground, folds, steps at the
//! joints, decks that touch the terrain between their ends or leave
//! the lidar's deck, embankments drawn as fill, piers closer than a
//! span, a concrete roadway between asphalt roads, and the two
//! carriageways of one structure that begin apart. Beyond a deck's end
//! the road is on the walled ramp where one carries it, else on the
//! terrain. The grades and folds are counted again on the terrain as
//! it was before the carve (`as_cut`), and those the carve makes
//! (`made`). It reads only the built files, so that the same test
//! counts any build of them. It prints the counts and writes them as
//! `inventory.json` among the test's outputs. The limits are in
//! `limits`.

use std::collections::HashMap;
use std::fs;
use std::sync::{Arc, Mutex, OnceLock};

use geodesy::Geodetic;
use glam::DVec3;
use landmark::bridges::{Root, Tile};
use landmark::span::{End, Span, Spans};
use landmark::viaduct::Summary;
use road::Surface;
use terrain::Surface as _;
use terrain::TileId;

/// Spacing of the samples along a deck, m.
const STEP: f64 = 2.5;
/// How far onto the ground beyond a deck's end the road is followed, m.
const BEYOND: f64 = 30.0;
/// Over how long a piece a grade is taken, m.
const PIECE: f64 = 10.0;

/// What counts as a fault, chosen: each well past what the rules and
/// the lidar's accuracy allow.
mod limits {
    /// A grade where the road meets the ground steeper than any rule's.
    pub const END_GRADE: f64 = 0.10;
    /// A change of grade between two pieces of 10 m: a fold.
    pub const FOLD: f64 = 0.06;
    /// A step at a joint, m: the terrain is drawn `END_BELOW`, 0.15 m,
    /// under a deck's end (landmark/src/embankment.rs).
    pub const STEP: f64 = 0.30;
    /// Roadway less than this above the terrain inside a deck, m.
    pub const TOUCH: f64 = 1.0;
    /// Roadway further than this from the lidar's deck, m.
    pub const LIDAR: f64 = 2.0;
    /// Piers closer than this, m.
    pub const PIERS: f64 = 10.0;
    /// Ends of a structure's two carriageways further apart than this
    /// along the road, m.
    pub const STAGGER: f64 = 10.0;
    /// Embankment drawn as fill at least this long, m.
    pub const FILL: f64 = 20.0;
}

fn spans() -> &'static Spans {
    static SPANS: OnceLock<Spans> = OnceLock::new();
    SPANS.get_or_init(|| Spans::from_json(&fs::read_to_string("assets/bridges/bay_area.spans.json").unwrap()).unwrap())
}

fn summaries() -> &'static HashMap<i64, Summary> {
    static SUMMARIES: OnceLock<HashMap<i64, Summary>> = OnceLock::new();
    SUMMARIES.get_or_init(|| {
        let all: Vec<Summary> = serde_json::from_str(&fs::read_to_string("assets/bridges/bridges.summaries.json").unwrap()).unwrap();
        all.into_iter().map(|s| (s.id, s)).collect()
    })
}

fn root() -> &'static Root {
    static ROOT: OnceLock<Root> = OnceLock::new();
    ROOT.get_or_init(|| Root::from_json(&fs::read_to_string("assets/bridges/bridges.json").unwrap()).unwrap())
}

/// The up-facing roadway triangles of a leaf tile, by deck.
type Roadways = HashMap<i64, Vec<[DVec3; 3]>>;

fn roadways(id: TileId) -> Arc<Roadways> {
    static CACHE: OnceLock<Mutex<HashMap<TileId, Arc<Roadways>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(r) = cache.lock().unwrap().get(&id) {
        return r.clone();
    }
    let mut out: Roadways = HashMap::new();
    if let Ok(bytes) = fs::read(format!("{}/{}", root().dir, id.file("brg"))) {
        let tile = Tile::decode(&bytes).unwrap();
        let mesh = tile.model.mesh();
        let mut first = 0usize;
        for part in &tile.parts {
            let sweeps = &tile.model.sweeps[part.sweeps[0] as usize..(part.sweeps[0] + part.sweeps[1]) as usize];
            let count: usize = sweeps.iter().map(|s| tile.model.templates[s.template as usize].vertices.len() * s.rings.len()).sum();
            let range = first as u32..(first + count) as u32;
            let triangles = out.entry(part.id).or_default();
            for t in mesh.indices.chunks(3).filter(|t| range.contains(&t[0])) {
                let v = [0, 1, 2].map(|k| &mesh.vertices[t[k] as usize]);
                // The roadway and its paint: material 0, the concrete
                // roadway 60, and the markings.
                let road = |m: u8| m == 0 || m == 60 || (landmark::mesh::material::MARKING_WHITE..=landmark::mesh::material::MARKING_YELLOW).contains(&m);
                if !road(v[0].material) {
                    continue;
                }
                triangles.push(v.map(|v| mesh.origin + v.position.as_dvec3()));
            }
            first += count;
        }
    }
    let out = Arc::new(out);
    cache.lock().unwrap().insert(id, out.clone());
    out
}

/// The deck's roadway straight down through a point, above the
/// ellipsoid: the highest roadway triangle there.
fn roadway(id: i64, lat: f64, lon: f64) -> Option<f64> {
    let g = Geodetic::from_degrees(lat, lon, 0.0);
    let up = landmark::bridge::up(g);
    let foot = geodesy::to_ecef(g);
    let leaf = TileId::containing(landmark::bridges::LEAF_LEVEL, lat, lon);
    let mut best: Option<f64> = None;
    for dy in -1i64..=1 {
        for dx in -1i64..=1 {
            let tile = TileId { x: (leaf.x as i64 + dx) as u32, y: (leaf.y as i64 + dy) as u32, ..leaf };
            let all = roadways(tile);
            let Some(triangles) = all.get(&id) else { continue };
            for t in triangles {
                let [a, b, c] = t.map(|p| p - foot);
                if a.length_squared() > 2500.0 * 2500.0 {
                    continue;
                }
                let normal = (b - a).cross(c - a);
                let along = normal.dot(up);
                if along.abs() < 1e-9 || (along / normal.length()).abs() < 0.7 {
                    continue;
                }
                let h = normal.dot(a) / along;
                let p = up * h;
                let inside = |u: DVec3, v: DVec3| (v - u).cross(p - u).dot(normal) * along.signum() >= -1e-9;
                if inside(a, b) && inside(b, c) && inside(c, a) {
                    best = Some(best.map_or(h, |x: f64| x.max(h)));
                }
            }
        }
    }
    best
}

/// The terrain as built, above the ellipsoid.
fn terrain(lat: f64, lon: f64) -> f64 {
    static CACHE: OnceLock<Mutex<HashMap<TileId, Arc<terrain::Tile>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let index = built::index();
    let id = (0..=13u8).rev().map(|l| TileId::containing(l, lat, lon)).find(|&id| index.locate(id).is_some()).unwrap();
    let tile = {
        let hit = cache.lock().unwrap().get(&id).cloned();
        match hit {
            Some(t) => t,
            None => {
                let t = Arc::new(terrain::decode(&fs::read(index.locate(id).unwrap()).unwrap()).unwrap());
                cache.lock().unwrap().insert(id, t.clone());
                t
            }
        }
    };
    tile.height(lat, lon)
}

/// The terrain before the carve, above the ellipsoid: the set
/// `bay_area_ground` of //assets/terrain, by blocks of level 8.
fn as_cut(lat: f64, lon: f64) -> Option<f64> {
    static CACHE: OnceLock<Mutex<HashMap<TileId, Option<Arc<terrain::Tile>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    for level in (8..=13u8).rev() {
        let id = TileId::containing(level, lat, lon);
        let hit = cache.lock().unwrap().get(&id).cloned();
        let tile = match hit {
            Some(t) => t,
            None => {
                let block = id.ancestor(8);
                let path = std::path::PathBuf::from(format!("assets/terrain/bay_area_ground_8_{}_{}", block.x, block.y)).join(id.path());
                let t = fs::read(&path).ok().map(|b| Arc::new(terrain::decode(&b).unwrap()));
                cache.lock().unwrap().insert(id, t.clone());
                t
            }
        };
        if let Some(t) = tile {
            return Some(t.height(lat, lon));
        }
    }
    None
}

/// Latitude and longitude of a point of a span's axis, degrees.
fn on_axis(span: &Span, station: f64) -> (f64, f64) {
    let mut at = 0.0;
    let last = span.axis.len() - 2;
    for (n, pair) in span.axis.windows(2).enumerate() {
        let (a, b) = (Geodetic::from_degrees(pair[0][0], pair[0][1], 0.0), Geodetic::from_degrees(pair[1][0], pair[1][1], 0.0));
        let length = geodesy::to_ecef(a).distance(geodesy::to_ecef(b));
        if at + length >= station || n == last {
            let t = (station - at) / length.max(1e-9);
            return (pair[0][0] + (pair[1][0] - pair[0][0]) * t, pair[0][1] + (pair[1][1] - pair[0][1]) * t);
        }
        at += length;
    }
    (span.axis[0][0], span.axis[0][1])
}

#[derive(Default, Debug, serde::Serialize, Clone)]
struct Deck {
    id: i64,
    end_grade: f64,
    fold: f64,
    /// The same, with the ground beyond the deck as it was before the
    /// carve: what the ground itself has.
    end_grade_as_cut: f64,
    fold_as_cut: f64,
    /// Where the worst fold is: m inside the deck from its nearer end,
    /// less than 0 on the road beyond it.
    fold_at: f64,
    ground_step: f64,
    touches: bool,
    /// The least height of the roadway over the terrain more than
    /// `PIECE` inside the deck, m, and how far from the nearer end.
    least: f64,
    least_from_end: f64,
    lidar_off: f64,
    fill: f64,
    closest_piers: f64,
    concrete_between_asphalt: bool,
    tagged_concrete_between_asphalt: bool,
    /// At each ground end, 0.6 m onto the deck: the roadway's height and
    /// what the road meets, m: a walled ramp 0.6 m past the end, else the
    /// terrain.
    end_heights: [Option<[f64; 2]>; 2],
}

fn measure(span: &Span, summary: &Summary) -> Deck {
    let [s0, s1] = summary.deck;
    let mut deck = Deck { id: span.id, closest_piers: f64::INFINITY, least: f64::INFINITY, ..Default::default() };
    let ground_end = |n: usize| matches!(span.ends[n], End::Ground { .. }) || summary.deck[n] != span.mapped[n];
    // The road's profile: the deck's roadway on it, and beyond a ground
    // end the walled ramp's roadway where one carries the road on, else
    // the terrain.
    let from = if ground_end(0) { (s0 - BEYOND).max(0.0) } else { s0 };
    let to = if ground_end(1) { (s1 + BEYOND).min(span.length) } else { s1 };
    let count = ((to - from) / STEP).ceil().max(1.0) as usize;
    let mut profile: Vec<(f64, Option<f64>)> = Vec::new();
    let mut before: Vec<(f64, Option<f64>)> = Vec::new();
    for k in 0..=count {
        let s = from + (to - from) * k as f64 / count as f64;
        let (lat, lon) = on_axis(span, s);
        let on = (s0 + 0.5..=s1 - 0.5).contains(&s);
        let ramped = (summary.ramps[0] > 0.0 && (s0 - summary.ramps[0]..=s0 + 0.5).contains(&s)) || (summary.ramps[1] > 0.0 && (s1 - 0.5..=s1 + summary.ramps[1]).contains(&s));
        let h = if on {
            roadway(span.id, lat, lon)
        } else if ramped {
            Some(roadway(span.id, lat, lon).unwrap_or_else(|| terrain(lat, lon)))
        } else {
            Some(terrain(lat, lon))
        };
        profile.push((s, h));
        before.push((s, if on || ramped { h } else { as_cut(lat, lon) }));
        if on {
            if let Some(h) = h {
                if s > s0 + PIECE && s < s1 - PIECE {
                    let above = h - terrain(lat, lon);
                    if above < deck.least {
                        deck.least = above;
                        deck.least_from_end = (s - s0).min(s1 - s);
                    }
                    if above < limits::TOUCH {
                        deck.touches = true;
                    }
                }
            }
        }
    }
    let n = (PIECE / ((to - from) / count as f64)).round().max(1.0) as usize;
    // The steepest grade near a ground end, and the worst fold and where.
    let worst = |profile: &[(f64, Option<f64>)]| -> (f64, f64, f64) {
        let grade_at = |a: usize, b: usize| -> Option<f64> {
            let (pa, pb) = (profile.get(a)?, profile.get(b)?);
            Some((pb.1? - pa.1?) / (pb.0 - pa.0))
        };
        let (mut end_grade, mut fold, mut fold_at) = (0.0f64, 0.0, 0.0);
        for i in 0..profile.len() {
            let near_end = (0..2).any(|e| ground_end(e) && (profile[i].0 - summary.deck[e]).abs() <= PIECE);
            if near_end {
                if let Some(g) = grade_at(i, i + n) {
                    end_grade = end_grade.max(g.abs());
                }
            }
            if let (Some(before), Some(after)) = (if i >= n { grade_at(i - n, i) } else { None }, grade_at(i, i + n)) {
                if (after - before).abs() > fold {
                    fold = (after - before).abs();
                    fold_at = (profile[i].0 - s0).min(s1 - profile[i].0);
                }
            }
        }
        (end_grade, fold, fold_at)
    };
    (deck.end_grade, deck.fold, deck.fold_at) = worst(&profile);
    (deck.end_grade_as_cut, deck.fold_as_cut, _) = worst(&before);
    for e in 0..2 {
        if ground_end(e) {
            let inward = if e == 0 { s0 + 0.6 } else { s1 - 0.6 };
            let (lat, lon) = on_axis(span, inward);
            // What the road meets past the end: a walled ramp's roadway,
            // else the terrain.
            let outward = on_axis(span, if e == 0 { s0 - 0.6 } else { s1 + 0.6 });
            if let Some(h) = roadway(span.id, lat, lon) {
                let t = if summary.ramps[e] > 0.0 { roadway(span.id, outward.0, outward.1) } else { None }.unwrap_or_else(|| terrain(lat, lon));
                deck.ground_step = deck.ground_step.max((h - t).abs());
                deck.end_heights[e] = Some([h, t]);
            }
        }
    }
    for p in span.surveyed.iter().filter(|p| p[0] > s0 + PIECE && p[0] < s1 - PIECE) {
        let (lat, lon) = on_axis(span, p[0]);
        if let Some(h) = roadway(span.id, lat, lon) {
            deck.lidar_off = deck.lidar_off.max((h - p[1]).abs());
        }
    }
    deck.fill = summary.fills.iter().map(|f| f[1] - f[0]).fold(0.0, f64::max);
    let mut cuts = vec![0.0];
    cuts.extend(&summary.piers);
    cuts.push(s1 - s0);
    deck.closest_piers = cuts.windows(2).map(|w| w[1] - w[0]).fold(f64::INFINITY, f64::min);
    // A concrete roadway where the road on the ground beyond either end
    // is not concrete. Where the map tags the deck concrete and its ends
    // say nothing, the deck's tag stands (`viaduct::concrete_road`): a
    // bare concrete deck, counted apart.
    let concrete_deck = {
        let (lat, lon) = on_axis(span, (s0 + s1) / 2.0);
        deck_concrete(span.id, lat, lon)
    };
    if concrete_deck {
        let beyond: Vec<Surface> = (0..2)
            .filter(|&e| ground_end(e))
            .filter_map(|e| {
                let s = if e == 0 { s0 - 5.0 } else { s1 + 5.0 };
                if s < 0.0 || s > span.length {
                    return None;
                }
                let (lat, lon) = on_axis(span, s);
                let tile = roads_built::at(13, lat, lon)?;
                tile.at(lat, lon).into_iter().map(|(l, _)| l.surface).next()
            })
            .collect();
        let between = !beyond.is_empty() && beyond.iter().all(|&s| s == Surface::Asphalt);
        let tagged = span.ways.iter().any(|w| w.tags.get("surface").is_some_and(|v| v.starts_with("concrete")));
        deck.concrete_between_asphalt = between && !tagged;
        deck.tagged_concrete_between_asphalt = between && tagged;
    }
    deck
}

/// Whether a deck's roadway is concrete in the middle.
fn deck_concrete(id: i64, lat: f64, lon: f64) -> bool {
    static CACHE: OnceLock<Mutex<HashMap<TileId, Arc<HashMap<i64, bool>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let leaf = TileId::containing(landmark::bridges::LEAF_LEVEL, lat, lon);
    let hit = cache.lock().unwrap().get(&leaf).cloned();
    let map = match hit {
        Some(m) => m,
        None => {
            let mut m = HashMap::new();
            if let Ok(bytes) = fs::read(format!("{}/{}", root().dir, leaf.file("brg"))) {
                let tile = Tile::decode(&bytes).unwrap();
                let mesh = tile.model.mesh();
                let mut first = 0usize;
                for part in &tile.parts {
                    let sweeps = &tile.model.sweeps[part.sweeps[0] as usize..(part.sweeps[0] + part.sweeps[1]) as usize];
                    let count: usize = sweeps.iter().map(|s| tile.model.templates[s.template as usize].vertices.len() * s.rings.len()).sum();
                    let any = mesh.vertices[first..first + count].iter().any(|v| v.material == 60);
                    *m.entry(part.id).or_insert(false) |= any;
                    first += count;
                }
            }
            let m = Arc::new(m);
            cache.lock().unwrap().insert(leaf, m.clone());
            m
        }
    };
    map.get(&id).copied().unwrap_or(false)
}

/// Pairs of carriageways of one structure, and how far apart their
/// ends are along the road, m.
fn staggers() -> Vec<(i64, i64, f64)> {
    let mut by: HashMap<String, Vec<&Span>> = HashMap::new();
    for s in &spans().spans {
        if let Some(m) = &s.inventory {
            let n = m.record.structure_number.trim().to_string();
            if !n.is_empty() && summaries().contains_key(&s.id) {
                by.entry(n).or_default().push(s);
            }
        }
    }
    let point = |s: &Span, station: f64| {
        let (lat, lon) = on_axis(s, station);
        geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0))
    };
    let mut out = Vec::new();
    for group in by.values().filter(|g| g.len() == 2) {
        let (a, b) = (group[0], group[1]);
        let (da, db) = (summaries()[&a.id].deck, summaries()[&b.id].deck);
        let mut worst = 0.0f64;
        let mut paired = false;
        for e in 0..2 {
            let p = point(a, da[e]);
            let along = (point(a, da[e] + 1.0) - point(a, da[e] - 1.0)).normalize();
            let nearest = db.iter().map(|&s| point(b, s)).min_by(|x, y| x.distance(p).total_cmp(&y.distance(p))).unwrap();
            if nearest.distance(p) > 120.0 {
                continue;
            }
            let lateral = (nearest - p) - along * (nearest - p).dot(along);
            if lateral.length() > 60.0 {
                continue;
            }
            paired = true;
            worst = worst.max((nearest - p).dot(along).abs());
        }
        if paired {
            out.push((a.id, b.id, worst));
        }
    }
    out
}

#[test]
fn inventory() {
    let all: Vec<(&Span, &Summary)> = spans().spans.iter().filter_map(|s| Some((s, summaries().get(&s.id)?))).collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = all.len().div_ceil(threads);
    let decks: Vec<Deck> = std::thread::scope(|scope| {
        let handles: Vec<_> = all.chunks(chunk).map(|part| scope.spawn(move || part.iter().map(|(s, m)| measure(s, m)).collect::<Vec<_>>())).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let count = |f: &dyn Fn(&Deck) -> bool| decks.iter().filter(|d| f(d)).count();
    let worst = |f: &dyn Fn(&Deck) -> f64| decks.iter().map(|d| (f(d), d.id)).filter(|p| p.0.is_finite()).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, 0));
    let stagger = staggers();
    let report = serde_json::json!({
        "decks": decks.len(),
        "drops": {"limit": limits::END_GRADE, "count": count(&|d| d.end_grade > limits::END_GRADE), "as_cut": count(&|d| d.end_grade_as_cut > limits::END_GRADE), "made": count(&|d| d.end_grade > limits::END_GRADE && d.end_grade_as_cut <= limits::END_GRADE), "worst": worst(&|d| d.end_grade)},
        "folds": {"limit": limits::FOLD, "count": count(&|d| d.fold > limits::FOLD), "as_cut": count(&|d| d.fold_as_cut > limits::FOLD), "made": count(&|d| d.fold > limits::FOLD && d.fold_as_cut <= limits::FOLD), "worst": worst(&|d| d.fold)},
        "ground_steps": {"limit": limits::STEP, "count": count(&|d| d.ground_step > limits::STEP), "worst": worst(&|d| d.ground_step)},
        "touch_terrain": {"limit": limits::TOUCH, "count": count(&|d| d.touches)},
        "off_lidar": {"limit": limits::LIDAR, "count": count(&|d| d.lidar_off > limits::LIDAR), "worst": worst(&|d| d.lidar_off)},
        "fills": {"limit": limits::FILL, "count": count(&|d| d.fill >= limits::FILL), "any": count(&|d| d.fill > 0.0)},
        "pier_fences": {"limit": limits::PIERS, "count": count(&|d| d.closest_piers < limits::PIERS)},
        "concrete_between_asphalt": {"count": count(&|d| d.concrete_between_asphalt), "tagged": count(&|d| d.tagged_concrete_between_asphalt)},
        "staggered_pairs": {"limit": limits::STAGGER, "pairs": stagger.len(), "count": stagger.iter().filter(|p| p.2 > limits::STAGGER).count()},
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        fs::write(format!("{dir}/inventory.json"), serde_json::to_string_pretty(&report).unwrap()).unwrap();
        fs::write(format!("{dir}/decks.json"), serde_json::to_string(&decks).unwrap()).unwrap();
        fs::write(format!("{dir}/staggers.json"), serde_json::to_string(&stagger).unwrap()).unwrap();
    }
}
