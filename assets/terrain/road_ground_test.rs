//! The ground drawn under the main roads where a carve changed it
//! (landmark/src/embankment.rs, tiler/src/carve.rs): the carved set
//! `bay_area` against the tiles as cut, `bay_area_ground`, along the
//! middle of each motorway, trunk and primary road of the road tiles.
//!
//! A road on the ground is drawn on the terrain, so the terrain under
//! its middle is its profile. Two measures, every `STEP` m along it:
//!
//! | Name | What |
//! |---|---|
//! | kink | the change of grade between the pieces before and after a sample |
//! | bump | how far a sample is off the line between the samples `BASE` m before and after it |
//!
//! A sample on a walled ramp (`landmark::viaduct::ramps`) is left
//! out, as a deck's are: the ramp's roadway carries the road there,
//! and the ground under it is not the road's.
//!
//! The test reports both sets and holds the carve to `limits`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use landmark::viaduct::{Footprint, Summary};

use road::class::Class;
use terrain::{Surface, Tile, TileId, metres_per_degree};

const BLOCK_LEVEL: u8 = 8;
const LEAF: u8 = 13;
const FINE_ROOT: u8 = LEAF + 1;

/// Metres between samples along a road: about half a cell of the
/// leaves' lattice.
const STEP: f64 = 5.0;
/// Samples before and after a sample for its bump: 20 m.
const BASE: usize = 4;

mod limits {
    /// A kink: a change of grade of this much in `STEP`, a share.
    /// AASHTO's sag curves at 40 mi/h change the grade by under 0.5 %
    /// in 5 m; the lidar's ground under a road, a few times that.
    pub const KINK: f64 = 0.10;
    /// A bump, m.
    pub const BUMP: f64 = 0.5;
    /// The samples the carve makes kinked or bumped that were not, of
    /// about 930 000, held just above the 1 227 and 1 265 it makes:
    /// where a raised road or the side of its embankment and a road on
    /// the ground share a cell of the lattice, which cannot hold both
    /// (README.md, what is still simplified).
    pub const MADE_KINKS: usize = 1_260;
    pub const MADE_BUMPS: usize = 1_300;
    /// The largest bump the carve may make, m: just above the 5.71 m at
    /// the Officer George Butler Bridge, whose end meets a river bank
    /// that falls 12 m in 40 m. Next, 5.67 m where a ramp's deck ends a
    /// cell from Interstate 80 at Richards Boulevard, Davis.
    pub const WORST_BUMP: f64 = 5.8;
}

fn block_dir(set: &str, id: TileId) -> PathBuf {
    let up = id.level - BLOCK_LEVEL;
    PathBuf::from(format!("assets/terrain/{set}_{BLOCK_LEVEL}_{}_{}", id.x >> up, id.y >> up))
}

fn tile(set: &str, id: TileId) -> Option<Tile> {
    let path = block_dir(set, id).join(id.path());
    fs::read(&path).ok().map(|bytes| terrain::decode(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

/// A tile of the finer ground, level 14 or finer, if there is one.
fn fine_tile(id: TileId) -> Option<Tile> {
    let (block, root) = (id.ancestor(BLOCK_LEVEL), id.ancestor(FINE_ROOT));
    let path = PathBuf::from(format!("assets/terrain/bay_area_fine_{}_{}", block.x, block.y))
        .join(format!("bay_area_fine_{}_{}_{FINE_ROOT}_{}_{}", block.x, block.y, root.x, root.y))
        .join(id.path());
    fs::read(&path).ok().map(|bytes| terrain::decode(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

/// The ground drawn at full detail: for the carved set, its finer
/// ground where there is any.
struct Ground {
    set: &'static str,
    tiles: HashMap<TileId, Option<Tile>>,
}

impl Ground {
    /// None outside the region.
    fn at(&mut self, lat: f64, lon: f64) -> Option<f64> {
        if self.set == "bay_area" {
            for level in (FINE_ROOT..=15).rev() {
                let id = TileId::containing(level, lat, lon);
                if let Some(t) = self.tiles.entry(id).or_insert_with(|| fine_tile(id)) {
                    return Some(t.height(lat, lon));
                }
            }
        }
        // A leaf, or where the set has none, the finest tile over it.
        let set = self.set;
        for level in (BLOCK_LEVEL..=LEAF).rev() {
            let id = TileId::containing(level, lat, lon);
            if let Some(t) = self.tiles.entry(id).or_insert_with(|| tile(set, id)) {
                return Some(t.height(lat, lon));
            }
        }
        None
    }
}

fn digests(set: &str, block: TileId) -> HashMap<TileId, terrain::Digest> {
    let path = block_dir(set, block).join(block.page_path());
    let page = terrain::Page::decode(&fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap();
    page.tiles().collect()
}

/// The leaves a carve changed, or whose finer ground it changed.
fn carved() -> Vec<TileId> {
    let mut out = HashSet::new();
    for y in 180..=182 {
        for x in 81..=83 {
            let block = TileId { level: BLOCK_LEVEL, x, y };
            let (before, after) = (digests("bay_area_ground", block), digests("bay_area", block));
            out.extend(before.iter().filter(|(id, d)| id.level == LEAF && after.get(*id) != Some(*d)).map(|(id, _)| *id));
        }
    }
    let mut out: Vec<TileId> = out.into_iter().collect();
    out.sort();
    out
}

/// The walled ramps in plan, each with the box of its deck's axis
/// grown by `RAMP_REACH`: south, west, north, east, degrees.
fn walled() -> &'static Vec<([f64; 4], Footprint)> {
    /// How far past the axis's ends a ramp may reach, degrees: more
    /// than `landmark::viaduct`'s 120 m.
    const RAMP_REACH: f64 = 0.002;
    static WALLED: OnceLock<Vec<([f64; 4], Footprint)>> = OnceLock::new();
    WALLED.get_or_init(|| {
        let spans = landmark::span::Spans::from_json(&fs::read_to_string("assets/bridges/bay_area.spans.json").unwrap()).unwrap();
        let summaries: Vec<Summary> = serde_json::from_str(&fs::read_to_string("assets/bridges/bridges.summaries.json").unwrap()).unwrap();
        let by_id: HashMap<i64, &landmark::span::Span> = spans.spans.iter().map(|s| (s.id, s)).collect();
        summaries
            .iter()
            .filter(|s| s.ramps.iter().any(|&r| r > 0.0))
            .filter_map(|s| by_id.get(&s.id).map(|span| (span, s)))
            .flat_map(|(span, s)| {
                let fold = |f: fn(f64, f64) -> f64, k: usize, start: f64| span.axis.iter().map(|p| p[k]).fold(start, f);
                let bounds = [fold(f64::min, 0, 90.0) - RAMP_REACH, fold(f64::min, 1, 180.0) - RAMP_REACH, fold(f64::max, 0, -90.0) + RAMP_REACH, fold(f64::max, 1, -180.0) + RAMP_REACH];
                Footprint::walled(span, s).into_iter().map(move |f| (bounds, f))
            })
            .collect()
    })
}

/// A sample the carve made rough: the measure, where, what, and the
/// ground there as cut and carved.
type Made = (f64, f64, f64, &'static str, f64, f64);

#[derive(Default, Clone, Copy)]
struct Count {
    samples: usize,
    changed: usize,
    kinks: [usize; 2],
    bumps: [usize; 2],
    made_kinks: usize,
    made_bumps: usize,
    worst_kink: [f64; 2],
    worst_bump: [f64; 2],
}

impl Count {
    fn add(&mut self, o: &Count) {
        self.samples += o.samples;
        self.changed += o.changed;
        self.made_kinks += o.made_kinks;
        self.made_bumps += o.made_bumps;
        for n in 0..2 {
            self.kinks[n] += o.kinks[n];
            self.bumps[n] += o.bumps[n];
            self.worst_kink[n] = self.worst_kink[n].max(o.worst_kink[n]);
            self.worst_bump[n] = self.worst_bump[n].max(o.worst_bump[n]);
        }
    }
}

/// Points every `STEP` m along a line, as latitude and longitude.
fn resampled(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = vec![points[0]];
    let mut carry = 0.0;
    for w in points.windows(2) {
        let ((a0, a1), (b0, b1)) = (w[0], w[1]);
        let per = metres_per_degree(a0);
        let length = ((b0 - a0) * per.0).hypot((b1 - a1) * per.1);
        let mut d = STEP - carry;
        while d <= length {
            let t = d / length;
            out.push((a0 + (b0 - a0) * t, a1 + (b1 - a1) * t));
            d += STEP;
        }
        carry = (carry + length) % STEP;
    }
    out
}

/// The measures of one leaf's main roads: the lines of the road tile of
/// the leaf, within it.
fn measure(id: TileId, worst: &mut Vec<Made>) -> Count {
    let mut count = Count::default();
    let Some(roads) = roads_built::tile(id) else { return count };
    let mut grounds = [Ground { set: "bay_area_ground", tiles: HashMap::new() }, Ground { set: "bay_area", tiles: HashMap::new() }];
    let inside = |lat: f64, lon: f64| TileId::containing(LEAF, lat, lon) == id;
    let size = TileId::size_at(LEAF);
    let ramps: Vec<&Footprint> = walled().iter().filter(|([s, w, n, e], _)| *n >= id.south() && *s <= id.south() + size && *e >= id.west() && *w <= id.west() + size).map(|(_, f)| f).collect();
    for line in roads.lines.iter().filter(|l| matches!(l.class, Class::Motorway | Class::Trunk | Class::Primary)) {
        if line.points.len() < 2 {
            continue;
        }
        let points: Vec<(f64, f64)> = line.points.iter().map(|&p| roads.position(p)).collect();
        let samples = resampled(&points);
        if samples.len() < 2 * BASE + 1 {
            continue;
        }
        // None on a walled ramp: a window with one is left out.
        let ramped: Vec<bool> = samples.iter().map(|&(lat, lon)| ramps.iter().any(|f| f.contains(lat, lon, 1.0))).collect();
        let h: [Vec<f64>; 2] = [0, 1].map(|n| samples.iter().zip(&ramped).map(|(&(lat, lon), &on)| if on { f64::NAN } else { grounds[n].at(lat, lon).unwrap_or(f64::NAN) }).collect());
        for i in BASE..samples.len() - BASE {
            let (lat, lon) = samples[i];
            if !inside(lat, lon) {
                continue;
            }
            if h.iter().any(|v| v[i - BASE..=i + BASE].iter().any(|x| x.is_nan())) {
                continue;
            }
            count.samples += 1;
            if (h[0][i - BASE..=i + BASE].iter().zip(&h[1][i - BASE..=i + BASE])).all(|(a, b)| (a - b).abs() < 0.005) {
                continue;
            }
            count.changed += 1;
            let kink = |v: &[f64]| (v[i + 1] - 2.0 * v[i] + v[i - 1]).abs() / STEP;
            let bump = |v: &[f64]| (v[i] - 0.5 * (v[i - BASE] + v[i + BASE])).abs();
            let k = [kink(&h[0]), kink(&h[1])];
            let b = [bump(&h[0]), bump(&h[1])];
            for n in 0..2 {
                count.kinks[n] += (k[n] > limits::KINK) as usize;
                count.bumps[n] += (b[n] > limits::BUMP) as usize;
                count.worst_kink[n] = count.worst_kink[n].max(k[n]);
                count.worst_bump[n] = count.worst_bump[n].max(b[n]);
            }
            if k[1] > limits::KINK && k[1] > k[0] + limits::KINK / 2.0 {
                count.made_kinks += 1;
                worst.push((k[1], lat, lon, "kink", h[0][i], h[1][i]));
            }
            if b[1] > limits::BUMP && b[1] > b[0] + limits::BUMP / 2.0 {
                count.made_bumps += 1;
                worst.push((b[1], lat, lon, "bump", h[0][i], h[1][i]));
            }
        }
    }
    count
}

#[test]
fn the_carve_keeps_the_main_roads_smooth() {
    let leaves = carved();
    let each = laps::parallel::map(&leaves, |_, &id| {
        let mut worst = Vec::new();
        let c = measure(id, &mut worst);
        (c, worst)
    });
    let mut total = Count::default();
    let mut worst = Vec::new();
    for (c, w) in &each {
        total.add(c);
        worst.extend(w.iter().copied());
    }
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    let places: Vec<String> = worst.iter().take(40).map(|(v, lat, lon, what, _, _)| format!("{what} {v:.3} at {lat:.5},{lon:.5}")).collect();
    let report = serde_json::json!({
        "leaves": leaves.len(),
        "samples": total.samples,
        "changed": total.changed,
        "limits": {"kink": limits::KINK, "bump": limits::BUMP},
        "kinks": {"as_cut": total.kinks[0], "carved": total.kinks[1], "made": total.made_kinks, "worst": total.worst_kink},
        "bumps": {"as_cut": total.bumps[0], "carved": total.bumps[1], "made": total.made_bumps, "worst": total.worst_bump},
        "made": places,
        "all": worst.iter().map(|(v, lat, lon, what, before, after)| serde_json::json!([what, (v * 1000.0).round() / 1000.0, lat, lon, (before * 100.0).round() / 100.0, (after * 100.0).round() / 100.0])).collect::<Vec<_>>(),
    });
    let text = serde_json::to_string_pretty(&report).unwrap();
    println!("{text}");
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        fs::write(PathBuf::from(dir).join("road_ground.json"), &text).unwrap();
    }
    assert!(total.samples > 0, "no samples");
    assert!(total.made_kinks <= limits::MADE_KINKS, "{} samples kinked by the carve: {:?}", total.made_kinks, &places[..places.len().min(10)]);
    assert!(total.made_bumps <= limits::MADE_BUMPS, "{} samples bumped by the carve: {:?}", total.made_bumps, &places[..places.len().min(10)]);
    assert!(total.worst_bump[1] <= limits::WORST_BUMP, "a bump of {:.2} m: {:?}", total.worst_bump[1], &places[..places.len().min(10)]);
}
