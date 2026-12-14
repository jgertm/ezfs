//! Every deck of the map planned, made at each level's tolerance and
//! filed into the tree the page draws them from: `landmark::bridges`
//! has the files and `landmark::viaduct` the rules.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use geodesy::Geodetic;
use glam::DVec3;
use landmark::bridges::{self, Node, Part, Root, Tile};
use landmark::mesh::Model;
use landmark::span::Spans;
use landmark::viaduct::{self, Planned, Summary};
use landmark::{girder, index};
use road::Jurisdiction;
use serde::Serialize;
use terrain::TileId;

/// A piece of a deck as it is filed.
struct Piece {
    deck: usize,
    window: [f64; 2],
    fade: [f32; 2],
    /// Its middle, degrees.
    lat: f64,
    lon: f64,
    /// The corners of a box about it at the finest level, ECEF.
    corners: Vec<DVec3>,
    /// Its model at each level from the root's to the leaf's, where the
    /// level holds it.
    models: BTreeMap<u8, Model>,
}

#[derive(Serialize)]
pub struct Report {
    pub decks: usize,
    pub planned: usize,
    /// Decks that could not be planned, and why.
    pub refused: Vec<(i64, String)>,
    pub pieces: usize,
    /// For each level: tiles, parts, triangles, bytes.
    pub levels: BTreeMap<u8, [u64; 4]>,
}

/// The east, north and up axes at a point.
fn enu(at: DVec3) -> [DVec3; 3] {
    let g = geodesy::from_ecef(at);
    let up = landmark::bridge::up(g);
    let east = DVec3::new(-g.lon.sin(), g.lon.cos(), 0.0);
    let north = up.cross(east);
    [east, north, up]
}

/// A box about points in the axes at `centre`: its middle and three
/// half-axes, a decimetre larger all round.
fn boxed(centre: DVec3, points: &[DVec3]) -> (DVec3, [DVec3; 3]) {
    let axes = enu(centre);
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for p in points {
        for n in 0..3 {
            let at = (*p - centre).dot(axes[n]);
            (low[n], high[n]) = (low[n].min(at), high[n].max(at));
        }
    }
    let middle = centre + (0..3).map(|n| axes[n] * (low[n] + high[n]) / 2.0).sum::<DVec3>();
    (middle, [0, 1, 2].map(|n| axes[n] * ((high[n] - low[n]) / 2.0 + 0.1)))
}

fn corners(mesh: &landmark::mesh::Mesh) -> Vec<DVec3> {
    if mesh.vertices.is_empty() {
        return vec![mesh.origin];
    }
    let points: Vec<DVec3> = mesh.vertices.iter().map(|v| mesh.origin + v.position.as_dvec3()).collect();
    let (middle, half) = boxed(mesh.origin, &points);
    let mut out = Vec::new();
    for a in [-1.0, 1.0] {
        for b in [-1.0, 1.0] {
            for c in [-1.0, 1.0] {
                out.push(middle + half[0] * a + half[1] * b + half[2] * c);
            }
        }
    }
    out
}

/// The side of a cell of `raised_cells`, m: chosen, half the terrain's
/// finest lattice.
const RAISED_CELL: f64 = 5.0;

/// The cell of `raised_cells` a place is in.
fn cell_of(lat: f64, lon: f64) -> (i64, i64) {
    let [east, north] = road::dimensions::metres_per_degree(lat);
    ((lat * north / RAISED_CELL).floor() as i64, (lon * east / RAISED_CELL).floor() as i64)
}

/// The cells under each deck's raised roads beyond its ends, with the
/// deck's id and whether the road is its own approach, not one that
/// joins it.
fn raised_cells(planned: &HashMap<i64, Planned>) -> HashMap<(i64, i64), Vec<(i64, bool)>> {
    let mut out: HashMap<(i64, i64), Vec<(i64, bool)>> = HashMap::new();
    for (&id, p) in planned {
        for c in p.grading.iter().filter(|c| !c.ground) {
            let reach = (c.edges[0].abs().max(c.edges[1].abs()) / RAISED_CELL).ceil() as i64;
            for q in &c.points {
                let (y, x) = cell_of(q[0], q[1]);
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        let ids = out.entry((y + dy, x + dx)).or_default();
                        if !ids.contains(&(id, c.at_deck)) {
                            ids.push((id, c.at_deck));
                        }
                    }
                }
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn run(spans_path: &Path, out_dir: &Path, root_path: &Path, summaries_path: &Path, dir: &str, ground: &landmark_ground::Ground, leaf_level: u8, carve_path: &Path, clear_path: &Path) -> Result<Report, String> {
    let terrain = |lat: f64, lon: f64| ground.height(lat, lon);
    let spans = Spans::from_json(&fs::read_to_string(spans_path).map_err(|e| format!("{}: {e}", spans_path.display()))?)?;
    let jurisdiction = Jurisdiction::named(&spans.jurisdiction)?;
    // Planned in waves that have what a deck meets or passes over
    // first, each wave on every core.
    let mut planned: HashMap<i64, Planned> = HashMap::new();
    let mut refused = Vec::new();
    for wave in viaduct::waves(&spans) {
        let made = laps::parallel::map(&wave, |_, &n| viaduct::plan(&spans, &spans.spans[n], &planned, &terrain));
        for (&n, made) in wave.iter().zip(made) {
            match made {
                Ok(p) => {
                    planned.insert(spans.spans[n].id, p);
                }
                Err(e) => refused.push((spans.spans[n].id, e)),
            }
        }
    }
    laps::lap("the decks planned");
    // A walled ramp where the terrain cannot hold a raised approach
    // (`viaduct::ramps`): the deck planned again with it, from the
    // decks as first planned.
    let raised = raised_cells(&planned);
    let ids: Vec<i64> = planned.keys().copied().collect();
    let ramped = laps::parallel::map(&ids, |_, &id| {
        let span = spans.get(id).expect("planned from the file");
        let p = &planned[&id];
        let kept = |lat: f64, lon: f64| raised.get(&cell_of(lat, lon)).is_none_or(|o| o.iter().all(|&(d, approach)| d == id && approach));
        let ramps = viaduct::ramps(span, p, &terrain, &kept);
        (ramps != [0.0, 0.0]).then(|| viaduct::ramped(&spans, span, &planned, &terrain, ramps))
    });
    for (id, again) in ids.iter().zip(ramped) {
        match again {
            Some(Ok(p)) => {
                planned.insert(*id, p);
            }
            Some(Err(e)) => return Err(format!("deck {id}: with walled ramps: {e}")),
            None => {}
        }
    }
    let mut decks: Vec<(i64, Planned)> = planned.into_iter().collect();
    decks.sort_by_key(|d| d.0);
    laps::lap("the walled ramps");
    // The terrain shaped to the decks, and each deck's ends set on it.
    let with_water = |lat: f64, lon: f64| ground.height_and_water(lat, lon);
    let nodes = write_carve(&decks, &with_water, leaf_level, carve_path, &spans.attribution)?;
    let carved: HashMap<(i64, i64), f64> = nodes.iter().map(|&(x, y, h)| ((x, y), (h * 1000.0).round() / 1000.0)).collect();
    let drawn = |lat: f64, lon: f64| landmark::embankment::drawn(&carved, &terrain, leaf_level, lat, lon);
    for (_, p) in &mut decks {
        landmark::embankment::settle(p, &drawn);
    }
    laps::lap("the approaches carved");

    // Pieces, and what fades each with the road it carries.
    let mut pieces: Vec<Piece> = Vec::new();
    for (n, (id, p)) in decks.iter().enumerate() {
        let span = spans.get(*id).expect("planned from the file");
        let tags = &span.ways[0].tags;
        let described = road::rules::describe(&|k| tags.get(k).map(|v| v.as_str()), jurisdiction).ok().flatten().ok_or(format!("deck {id}: its way is not drawn"))?;
        let [start, gone] = road::rules::fade(described.min_level);
        let length = p.bridge.length;
        let count = (length / bridges::PIECE).ceil().max(1.0) as usize;
        for k in 0..count {
            let window = [length * k as f64 / count as f64, length * (k + 1) as f64 / count as f64];
            let g = geodesy::from_ecef(p.bridge.frame((window[0] + window[1]) / 2.0).position);
            pieces.push(Piece {
                deck: n,
                window,
                fade: [start as f32, gone as f32],
                lat: g.lat.to_degrees(),
                lon: g.lon.to_degrees(),
                corners: Vec::new(),
                models: BTreeMap::new(),
            });
        }
    }

    // Each piece at each level that holds it: those where its fading
    // ends at a pixel larger than the level's tolerance. One piece at a
    // time to a thread: a few long decks take as long as thousands of
    // short ones.
    let made: Vec<(Vec<DVec3>, BTreeMap<u8, Model>)> = laps::parallel::map_singly(&pieces, |_, piece| {
        let p = &decks[piece.deck].1;
        let mut out = (Vec::new(), BTreeMap::new());
        for level in bridges::ROOT_LEVEL..=bridges::LEAF_LEVEL {
            let tolerance = bridges::tolerance(level);
            if level != bridges::LEAF_LEVEL && (piece.fade[1] as f64) <= tolerance {
                continue;
            }
            // How much of the sky each vertex sees past the deck,
            // as the landmarks have it (`landmark::occlusion`).
            let model = landmark::occlusion::bake(&girder::model_part(&p.bridge, &p.plan, tolerance, piece.window)).rounded();
            if level == bridges::LEAF_LEVEL {
                out.0 = corners(&model.mesh());
            }
            out.1.insert(level, model);
        }
        out
    });
    for (piece, (corners, models)) in pieces.iter_mut().zip(made) {
        piece.corners = corners;
        piece.models = models;
    }

    // The tree, from the leaves up.
    let file_of = |id: TileId| out_dir.join(id.file("brg"));
    let mut nodes: HashMap<TileId, Node> = HashMap::new();
    let mut levels: BTreeMap<u8, [u64; 4]> = BTreeMap::new();
    for level in (bridges::ROOT_LEVEL..=bridges::LEAF_LEVEL).rev() {
        let mut filed: BTreeMap<TileId, Vec<usize>> = BTreeMap::new();
        for (n, piece) in pieces.iter().enumerate() {
            filed.entry(TileId::containing(level, piece.lat, piece.lon)).or_default().push(n);
        }
        let tolerance = bridges::tolerance(level);
        let mut made: Vec<(TileId, Node)> = Vec::new();
        for (id, under) in &filed {
            let children: Vec<Node> = if level == bridges::LEAF_LEVEL {
                Vec::new()
            } else {
                id.descendants(level + 1).filter_map(|c| nodes.get(&c).cloned()).collect()
            };
            let (south, west, size) = (id.south(), id.west(), id.size());
            let heights: Vec<f64> = under.iter().map(|&n| geodesy::from_ecef(pieces[n].corners[0]).height).collect();
            let height = heights.iter().sum::<f64>() / heights.len() as f64;
            let origin = geodesy::to_ecef(Geodetic::from_degrees(south + size / 2.0, west + size / 2.0, height));
            let held: Vec<(i64, [f32; 2], [f32; 2], &Model)> = under
                .iter()
                .filter_map(|&n| {
                    let piece = &pieces[n];
                    let model = piece.models.get(&level)?;
                    Some((decks[piece.deck].0, piece.fade, [piece.window[0] as f32, piece.window[1] as f32], model))
                })
                .collect();
            let (model, parts): (Model, Vec<Part>) = bridges::assemble(origin, tolerance as f32, &held);
            let triangles = model.mesh().indices.len() as u64 / 3;
            let tile = Tile { id: *id, children, parts, model };
            let bytes = tile.encode();
            let path = file_of(*id);
            fs::create_dir_all(path.parent().expect("a tile's file is in a directory")).map_err(|e| e.to_string())?;
            fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let points: Vec<DVec3> = under.iter().flat_map(|&n| pieces[n].corners.iter().copied()).collect();
            let (centre, half) = boxed(origin, &points);
            let fade = under.iter().map(|&n| pieces[n].fade[1] as f64).fold(0.0, f64::max);
            let entry = levels.entry(level).or_default();
            entry[0] += 1;
            entry[1] += tile.parts.len() as u64;
            entry[2] += triangles;
            entry[3] += bytes.len() as u64;
            made.push((
                *id,
                Node {
                    tile: [level as u32, id.x, id.y],
                    centre: centre.to_array(),
                    half: half.map(|h| h.to_array()),
                    fade,
                    digest: index::digest(&bytes),
                    bytes: bytes.len() as u64,
                    triangles,
                },
            ));
        }
        nodes.extend(made);
    }
    let mut roots: Vec<Node> = nodes.values().filter(|n| n.tile[0] as u8 == bridges::ROOT_LEVEL).cloned().collect();
    roots.sort_by_key(|n| (n.tile[1], n.tile[2]));
    let root = Root { format: bridges::FORMAT, attribution: spans.attribution.clone(), dir: dir.to_string(), root_level: bridges::ROOT_LEVEL, leaf_level: bridges::LEAF_LEVEL, roots };
    crate::write(root_path, &root)?;
    let summaries: Vec<&Summary> = decks.iter().map(|(_, p)| &p.summary).collect();
    crate::write(summaries_path, &summaries)?;
    laps::lap("the decks made and filed");
    write_clear(&decks, clear_path)?;
    Ok(Report { decks: spans.spans.len(), planned: decks.len(), refused, pieces: pieces.len(), levels })
}

/// The terrain shaped to every deck's approaches and kept under its
/// soffit, as one carve that every block of the set reads.
fn write_carve(decks: &[(i64, Planned)], terrain: &(dyn Fn(f64, f64) -> Option<(f64, f64)> + Sync), level: u8, path: &Path, attribution: &[String]) -> Result<Vec<(i64, i64, f64)>, String> {
    let all: Vec<&Planned> = decks.iter().map(|(_, p)| p).collect();
    let nodes = landmark::embankment::carve(&all, terrain, level);
    let carve = terrain::Carve {
        format: terrain::CARVE_FORMAT,
        name: "bridge approaches".to_string(),
        source: attribution.join("; "),
        level,
        areas: vec![terrain::CarveArea { outlines: Vec::new(), shoulder: 0.0, surface: landmark::embankment::surface(&nodes, level) }],
    };
    crate::write(path, &carve)?;
    Ok(nodes)
}

/// Where no tree stands, as landmark/vegetation/clear.rs reads it: each
/// deck under its soffit, and each road on an embankment beside it on
/// its roadway.
fn write_clear(decks: &[(i64, Planned)], path: &Path) -> Result<(), String> {
    let mut lines = Vec::new();
    for (_, p) in decks {
        let bridge = girder::eased(&p.bridge, &p.plan);
        let depth = p.plan.units.iter().map(|u| u.depth.value).fold(0.0, f64::max);
        let points: Vec<[f64; 3]> = bridge
            .deck()
            .map(|s| {
                let g = geodesy::from_ecef(s.position());
                [g.lat.to_degrees(), g.lon.to_degrees(), g.height - depth]
            })
            .collect();
        let half = p.summary.edges[0].abs().max(p.summary.edges[1].abs());
        if points.len() >= 2 {
            lines.push(serde_json::json!({"points": points, "half": half}));
        }
        for c in p.grading.iter().filter(|c| c.points.len() >= 2 && !c.ground) {
            lines.push(serde_json::json!({"points": c.points, "half": c.edges[0].abs().max(c.edges[1].abs())}));
        }
    }
    crate::write(path, &serde_json::json!({"format": 1, "lines": lines}))
}
