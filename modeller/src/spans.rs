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

pub fn run(spans_path: &Path, out_dir: &Path, root_path: &Path, summaries_path: &Path, dir: &str) -> Result<Report, String> {
    let spans = Spans::from_json(&fs::read_to_string(spans_path).map_err(|e| format!("{}: {e}", spans_path.display()))?)?;
    let jurisdiction = Jurisdiction::named(&spans.jurisdiction)?;
    // Planned in an order that has what a deck meets or passes over first.
    let mut planned: HashMap<i64, Planned> = HashMap::new();
    let mut refused = Vec::new();
    for n in viaduct::order(&spans) {
        let span = &spans.spans[n];
        match viaduct::plan(&spans, span, &planned) {
            Ok(p) => {
                planned.insert(span.id, p);
            }
            Err(e) => refused.push((span.id, e)),
        }
    }
    let mut decks: Vec<(i64, Planned)> = planned.into_iter().collect();
    decks.sort_by_key(|d| d.0);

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
    // ends at a pixel larger than the level's tolerance. In threads.
    // A queue the threads take pieces from one at a time: a few long
    // decks take as long as thousands of short ones.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let made: Vec<std::sync::Mutex<(Vec<DVec3>, BTreeMap<u8, Model>)>> = pieces.iter().map(|_| std::sync::Mutex::new((Vec::new(), BTreeMap::new()))).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let (decks, pieces, made, next) = (&decks, &pieces, &made, &next);
            scope.spawn(move || {
                loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(piece) = pieces.get(n) else { break };
                    let p = &decks[piece.deck].1;
                    let mut out = made[n].lock().expect("one thread a piece");
                    for level in bridges::ROOT_LEVEL..=bridges::LEAF_LEVEL {
                        let tolerance = bridges::tolerance(level);
                        if level != bridges::LEAF_LEVEL && (piece.fade[1] as f64) <= tolerance {
                            continue;
                        }
                        // How much of the sky each vertex sees past the deck,
                        // as the landmarks have it (`landmark::occlusion`).
                        let model = landmark::occlusion::bake_on(&girder::model_part(&p.bridge, &p.plan, tolerance, piece.window), 1).rounded();
                        if level == bridges::LEAF_LEVEL {
                            out.0 = corners(&model.mesh());
                        }
                        out.1.insert(level, model);
                    }
                }
            });
        }
    });
    for (piece, made) in pieces.iter_mut().zip(made) {
        let (corners, models) = made.into_inner().expect("no thread panicked");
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
    Ok(Report { decks: spans.spans.len(), planned: decks.len(), refused, pieces: pieces.len(), levels })
}
