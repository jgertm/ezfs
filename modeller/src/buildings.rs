//! A block's buildings filed into the tree the page draws them from
//! (`building::tile`), each level made as `building::lod` says; and the
//! root of the tree from the blocks' roots.

use std::collections::{BTreeMap, HashMap};

use building::lod::{self, LEAF_LEVEL, ROOT_LEVEL};
use building::shape::{self, Plane};
use building::tile::{LevelReport, Part, Root, Tile};
use building::{Building, mesh};
use glam::DVec3;
use landmark::bridges::Node;
use landmark::index;
use serde::Serialize;
use terrain::TileId;

/// What was made of a block.
#[derive(Serialize)]
pub struct Report {
    pub block: [u32; 3],
    pub buildings: usize,
    /// What a lit window's luminance is times its kind's in this block.
    pub window_scale: f32,
    pub levels: Vec<LevelReport>,
}

/// East, north and up at a point, as `building::mesh` has them.
fn enu(at: DVec3) -> [DVec3; 3] {
    mesh::axes(at)
}

/// A box about points along tile `id`'s axes (`building::tile::axes_of`,
/// which its parent's file keeps the box by), from `centre`: its middle,
/// and its three half extents as vectors.
fn boxed(id: TileId, centre: DVec3, points: &[DVec3]) -> (DVec3, [DVec3; 3]) {
    let axes = building::tile::axes_of(id);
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

/// The corners of a part's box: its outline's extremes, under its foot
/// and at its top.
fn corners(part: &Part, origin: DVec3) -> Vec<DVec3> {
    let anchor = origin + part.anchor.as_dvec3();
    let [east, north, up] = enu(anchor);
    let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for p in part.rings.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let mut out = Vec::new();
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            for z in [-mesh::SINK, part.height + part.rise] {
                out.push(anchor + east * x as f64 + north * y as f64 + up * z as f64);
            }
        }
    }
    out
}

/// Files a block's buildings and makes its tiles, each with its path in
/// the block's directory, `<level>/<x>/<y>.bld`, in the order of the
/// paths; returns them and the nodes of its root level's tiles.
/// `window_scale` is the block's (`building::tile::Tile::window_scale`).
///
/// Three passes: what each tile holds, level by level from the leaves up
/// (a level's blocks are made from the level below's); then each tile as
/// the page will read it, from the root down, a building that is the
/// same as in the parent tile written as the parent's; then the files,
/// from the leaves up, each naming its children's digests.
pub fn run(block: TileId, buildings: &[Building], window_scale: f32) -> Result<(Vec<(String, Vec<u8>)>, Vec<Node>, Report), String> {
    if block.level > ROOT_LEVEL {
        return Err(format!("a block of level {}: blocks are at level {ROOT_LEVEL} or coarser", block.level));
    }
    // Each building's leaf tile, by the middle of its outline.
    let leaves: Vec<TileId> = laps::parallel::map(buildings, |_, b| {
        let plane = Plane::new(b.rings[0][0]);
        let flat: Vec<Vec<[f64; 2]>> = b.rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect();
        let m = plane.from_plane(shape::centroid(&flat));
        TileId::containing(LEAF_LEVEL, m[0], m[1])
    });
    for (b, leaf) in buildings.iter().zip(&leaves) {
        if leaf.ancestor(block.level) != block {
            return Err(format!("building {:?} is not in block {block:?}", b.source));
        }
    }
    laps::lap("buildings: filed");

    // What each tile holds: its origin, its parts, and for a level of
    // buildings, each part's building and whether it is that building
    // as it is.
    struct Held {
        origin: DVec3,
        parts: Vec<building::tile::Part>,
        owners: Vec<Option<(usize, bool)>>,
    }
    let mut held: BTreeMap<TileId, Held> = BTreeMap::new();
    let mut items: HashMap<TileId, Vec<lod::Item>> = HashMap::new();
    for level in (ROOT_LEVEL..=LEAF_LEVEL).rev() {
        let mut filed: BTreeMap<TileId, Vec<usize>> = BTreeMap::new();
        for (n, leaf) in leaves.iter().enumerate() {
            filed.entry(leaf.ancestor(level)).or_default().push(n);
        }
        let filed: Vec<(TileId, Vec<usize>)> = filed.into_iter().collect();
        let made: Vec<(Held, Vec<lod::Item>)> = laps::parallel::map(&filed, |_, (id, under)| {
            let refs: Vec<&Building> = under.iter().map(|&n| &buildings[n]).collect();
            let base = refs.iter().map(|b| b.base).sum::<f64>() / refs.len() as f64;
            let origin = building::tile::origin_of(*id, base as f32);
            if level > lod::BLOCKS {
                let (parts, own): (Vec<_>, Vec<_>) = lod::individuals(level, &refs, origin).into_iter().unzip();
                let owners = under.iter().zip(own).map(|(&n, o)| Some((n, o))).collect();
                (Held { origin, parts, owners }, Vec::new())
            } else {
                let from: Vec<lod::Item> = if level == lod::BLOCKS {
                    refs.iter().map(|b| lod::Item::of(b)).collect()
                } else {
                    id.children().iter().filter_map(|c| items.get(c)).flatten().cloned().collect()
                };
                let blocks = lod::blocks(&from, lod::tolerance(level));
                let parts = lod::parts(level, &blocks, origin);
                let owners = vec![None; parts.len()];
                (Held { origin, parts, owners }, blocks)
            }
        });
        let mut next = HashMap::new();
        for ((id, _), (h, blocks)) in filed.iter().zip(made) {
            if level <= lod::BLOCKS {
                next.insert(*id, blocks);
            }
            held.insert(*id, h);
        }
        items = next;
        laps::lap(&format!("buildings: shapes of level {level}"));
    }

    // Each tile as read, from the root down.
    let mut read: HashMap<TileId, Tile> = HashMap::new();
    for level in ROOT_LEVEL..=LEAF_LEVEL {
        let ids: Vec<TileId> = held.keys().filter(|id| id.level == level).copied().collect();
        let made: Vec<Result<Tile, String>> = laps::parallel::map(&ids, |_, id| {
            let h = &held[id];
            let parent = (level > ROOT_LEVEL).then(|| id.ancestor(level - 1)).and_then(|p| read.get(&p).map(|t| (p, t)));
            // Which of the parent's parts is which building's, where it
            // is that building as it is.
            let mine: HashMap<usize, usize> = parent
                .map(|(p, _)| held[&p].owners.iter().enumerate().filter_map(|(k, o)| o.filter(|o| o.1).map(|o| (o.0, k))).collect())
                .unwrap_or_default();
            let inherited: Vec<Option<u32>> = h.owners.iter().map(|o| o.filter(|o| o.1).and_then(|o| mine.get(&o.0).map(|&k| k as u32))).collect();
            let tolerance = lod::tolerance(level) as f32;
            let parts: Vec<building::tile::Part> = h
                .parts
                .iter()
                .zip(&inherited)
                .map(|(p, i)| match (i, parent) {
                    (Some(k), Some((_, t))) => building::tile::inherit(&t.parts[*k as usize], t.origin, h.origin, tolerance),
                    _ => p.clone(),
                })
                .collect();
            let tile = Tile { id: *id, children: Vec::new(), origin: h.origin, tolerance, window_scale, parts, inherited };
            tile.as_read(parent.map(|(_, t)| t))
        });
        for (id, t) in ids.into_iter().zip(made) {
            read.insert(id, t?);
        }
    }
    laps::lap("buildings: as read");

    // The files, from the leaves up.
    let mut nodes: HashMap<TileId, Node> = HashMap::new();
    let mut levels = Vec::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for level in (ROOT_LEVEL..=LEAF_LEVEL).rev() {
        let ids: Vec<TileId> = held.keys().filter(|id| id.level == level).copied().collect();
        let made: Vec<Result<(TileId, Node, u64, usize, usize, Vec<u8>), String>> = laps::parallel::map(&ids, |_, id| {
            let mut tile = read[id].clone();
            tile.children = if level == LEAF_LEVEL { Vec::new() } else { id.children().iter().filter_map(|c| nodes.get(c).cloned()).collect() };
            let bytes = tile.encode();
            let origin = tile.origin;
            let triangles: u64 = tile.parts.iter().map(|p| mesh::mesh(p, origin).indices.len() as u64 / 3).sum();
            let points: Vec<DVec3> = tile.parts.iter().flat_map(|p| corners(p, origin)).chain(tile.children.iter().flat_map(|c| {
                let centre = c.centre();
                let h = c.half.map(DVec3::from_array);
                [-1.0, 1.0].into_iter().flat_map(move |a| [-1.0, 1.0].into_iter().flat_map(move |b| [-1.0, 1.0].into_iter().map(move |d| centre + h[0] * a + h[1] * b + h[2] * d)))
            })).collect();
            let fade = tile.parts.iter().map(|p| p.fade[1] as f64).chain(tile.children.iter().map(|c| c.fade)).fold(0.0, f64::max);
            let (centre, half) = boxed(*id, origin, &points);
            let node = Node { tile: [level as u32, id.x, id.y], centre: centre.to_array(), half: half.map(|h| h.to_array()), fade, digest: index::digest(&bytes), bytes: bytes.len() as u64, triangles };
            Ok((*id, node, triangles, tile.parts.len(), tile.inherited.iter().filter(|i| i.is_some()).count(), bytes))
        });
        let mut report = LevelReport { level, tolerance: lod::tolerance(level), ..Default::default() };
        for m in made {
            let (id, node, triangles, count, inherited, bytes) = m?;
            files.push((id.file("bld"), bytes));
            report.tiles += 1;
            report.parts += count;
            report.inherited += inherited;
            report.triangles += triangles;
            report.bytes += node.bytes;
            report.largest = report.largest.max(node.bytes);
            nodes.insert(id, node);
        }
        levels.push(report);
        laps::lap(&format!("buildings: level {level}"));
    }
    let mut roots: Vec<Node> = nodes.into_values().filter(|n| n.tile[0] as u8 == ROOT_LEVEL).collect();
    roots.sort_by_key(|n| (n.tile[1], n.tile[2]));
    levels.reverse();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((files, roots, Report { block: [block.level as u32, block.x, block.y], buildings: buildings.len(), window_scale, levels }))
}

/// The root of the tree from every block's roots.
pub fn root(blocks: Vec<Vec<Node>>, dir: &str, block_level: u8, attribution: Vec<String>) -> Root {
    let mut roots: Vec<Node> = blocks.into_iter().flatten().collect();
    roots.sort_by_key(|n| (n.tile[1], n.tile[2]));
    Root { format: building::tile::FORMAT, attribution, dir: dir.to_string(), block_level, root_level: ROOT_LEVEL, leaf_level: LEAF_LEVEL, roots }
}
