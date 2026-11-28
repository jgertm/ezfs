//! A block's buildings filed into the tree the page draws them from
//! (`building::tile`), each level made as `building::lod` says; and the
//! root of the tree from the blocks' roots.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use building::lod::{self, LEAF_LEVEL, ROOT_LEVEL};
use building::shape::{self, Plane};
use building::tile::{LevelReport, Part, Root, Tile};
use building::{Building, mesh};
use geodesy::Geodetic;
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
    pub levels: Vec<LevelReport>,
}

/// East, north and up at a point, as `building::mesh` has them.
fn enu(at: DVec3) -> [DVec3; 3] {
    mesh::axes(at)
}

/// A box about points in the axes at `centre`: its middle, and its
/// three half extents as vectors.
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

/// Files a block's buildings and writes its tiles under `out`, each at
/// `<level>/<x>/<y>.bld`; returns the nodes of its root level's tiles.
pub fn run(block: TileId, buildings: &[Building], out: &Path, light: &(dyn Fn(&Building) -> f32 + Sync)) -> Result<(Vec<Node>, Report), String> {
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
    let mut nodes: HashMap<TileId, Node> = HashMap::new();
    // The blocks each tile of the level below made, for this level's.
    let mut items: HashMap<TileId, Vec<lod::Item>> = HashMap::new();
    let mut levels = Vec::new();
    for level in (ROOT_LEVEL..=LEAF_LEVEL).rev() {
        let mut filed: BTreeMap<TileId, Vec<&Building>> = BTreeMap::new();
        for (b, leaf) in buildings.iter().zip(&leaves) {
            filed.entry(leaf.ancestor(level)).or_default().push(b);
        }
        let filed: Vec<(TileId, Vec<&Building>)> = filed.into_iter().collect();
        // Blocks, from the buildings at the finest level of blocks and
        // from the level below's blocks above it.
        let blocks: Vec<Vec<lod::Item>> = if level > lod::BLOCKS {
            Vec::new()
        } else {
            laps::parallel::map(&filed, |_, (id, under)| {
                let from: Vec<lod::Item> = if level == lod::BLOCKS {
                    under.iter().map(|b| lod::Item::of(b, light(b))).collect()
                } else {
                    id.children().iter().filter_map(|c| items.get(c)).flatten().cloned().collect()
                };
                lod::blocks(&from, lod::tolerance(level))
            })
        };
        let made: Vec<Result<Option<(TileId, Node, u64, usize)>, String>> = laps::parallel::map(&filed, |n, (id, under)| {
            let base = under.iter().map(|b| b.base).sum::<f64>() / under.len() as f64;
            let origin = geodesy::to_ecef(Geodetic::from_degrees(id.south() + id.size() / 2.0, id.west() + id.size() / 2.0, base));
            let parts = if level > lod::BLOCKS { lod::individuals(level, under, origin, light) } else { lod::parts(level, &blocks[n], origin) };
            let children: Vec<Node> = if level == LEAF_LEVEL { Vec::new() } else { id.children().iter().filter_map(|c| nodes.get(c).cloned()).collect() };
            if parts.is_empty() && children.is_empty() {
                return Ok(None);
            }
            let quantum = (lod::tolerance(level) / 8.0) as f32;
            let tile = Tile { id: *id, children, origin, quantum, parts };
            let bytes = tile.encode();
            // What the page will draw: the tile as it reads it.
            let tile = Tile::decode(&bytes)?;
            let triangles: u64 = tile.parts.iter().map(|p| mesh::mesh(p, origin).indices.len() as u64 / 3).sum();
            let points: Vec<DVec3> = tile.parts.iter().flat_map(|p| corners(p, origin)).chain(tile.children.iter().flat_map(|c| {
                let centre = c.centre();
                let h = c.half.map(DVec3::from_array);
                [-1.0, 1.0].into_iter().flat_map(move |a| [-1.0, 1.0].into_iter().flat_map(move |b| [-1.0, 1.0].into_iter().map(move |d| centre + h[0] * a + h[1] * b + h[2] * d)))
            })).collect();
            let fade = tile.parts.iter().map(|p| p.fade[1] as f64).chain(tile.children.iter().map(|c| c.fade)).fold(0.0, f64::max);
            let count = tile.parts.len();
            let path = out.join(id.file("bld"));
            fs::create_dir_all(path.parent().expect("a tile's file is in a directory")).map_err(|e| e.to_string())?;
            fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            let (centre, half) = boxed(origin, &points);
            let node = Node { tile: [level as u32, id.x, id.y], centre: centre.to_array(), half: half.map(|h| h.to_array()), fade, digest: index::digest(&bytes), bytes: bytes.len() as u64, triangles };
            Ok(Some((*id, node, triangles, count)))
        });
        if level <= lod::BLOCKS {
            items = filed.iter().map(|(id, _)| *id).zip(blocks).collect();
        }
        let mut report = LevelReport { level, tolerance: lod::tolerance(level), ..Default::default() };
        for m in made {
            let Some((id, node, triangles, count)) = m? else { continue };
            report.tiles += 1;
            report.parts += count;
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
    Ok((roots, Report { block: [block.level as u32, block.x, block.y], buildings: buildings.len(), levels }))
}

/// The root of the tree from every block's roots.
pub fn root(blocks: Vec<Vec<Node>>, dir: &str, block_level: u8, attribution: Vec<String>) -> Root {
    let mut roots: Vec<Node> = blocks.into_iter().flatten().collect();
    roots.sort_by_key(|n| (n.tile[1], n.tile[2]));
    Root { format: building::tile::FORMAT, attribution, dir: dir.to_string(), block_level, root_level: ROOT_LEVEL, leaf_level: LEAF_LEVEL, roots }
}
