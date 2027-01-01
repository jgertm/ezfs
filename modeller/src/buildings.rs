//! A block's buildings filed into the tree the page draws them from
//! (`building::tile`), each level made as `building::lod` says; and the
//! root of the tree from the blocks' roots.

use std::collections::{BTreeMap, HashMap};

use building::lod::{self, LEAF_LEVEL, ROOT_LEVEL};
use building::shape::{self, Plane};
use building::tile::{LevelReport, LookFrom, Part, Root, Tile};
use building::{Building, mesh};
use glam::DVec3;
use landmark::bridges::Node;
use landmark_format::index;
use serde::Serialize;
use terrain::TileId;

/// What was made of a block.
#[derive(Serialize, serde::Deserialize)]
pub struct Report {
    pub block: [u32; 3],
    pub buildings: usize,
    /// What a lit window's luminance is times its kind's in this block.
    pub window_scale: f32,
    /// The land's light for the block's buildings, lm, and what their
    /// windows send out at their kinds' luminances, which the scale is
    /// the one over the other of (`window_scale`).
    pub land_light_lm: f64,
    pub windows_lm: f64,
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

/// A building's leaf tile, by the middle of its outline.
pub fn leaf(b: &Building) -> TileId {
    let plane = Plane::new(b.rings[0][0]);
    let flat: Vec<Vec<[f64; 2]>> = b.rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect();
    let m = plane.from_plane(shape::centroid(&flat));
    TileId::containing(LEAF_LEVEL, m[0], m[1])
}

/// What is made of a tile's buildings: its tiles and their files, each
/// with its path in the block's directory, `<level>/<x>/<y>.bld`, in the
/// order of the paths; the node of the top tile; what blocks its level
/// holds, for the level above to be made from (`top`); and the report.
pub struct Made {
    pub files: Vec<(String, Vec<u8>)>,
    pub roots: Vec<Node>,
    pub items: Items,
    pub report: Report,
}

/// What a tile's level of blocks holds, for the level above: its
/// blocks, and the blocks of its far casters (`lod::far`).
#[derive(Clone, Default, Serialize, serde::Deserialize)]
pub struct Items {
    pub blocks: Vec<lod::Item>,
    pub far: Vec<lod::Item>,
}

/// What each tile holds: its origin, its parts, and for a level of
/// buildings, each part's building and whether it is that building
/// as it is.
struct Held {
    origin: DVec3,
    parts: Vec<building::tile::Part>,
    owners: Vec<Option<(usize, bool)>>,
    /// For each part, the parent tile's block it is in: which of the
    /// parent's parts, and whether it is that block alone.
    within: Vec<Option<(u32, bool)>>,
    /// What the buildings filed under it send out of their windows.
    lumens: f64,
    /// Its far casters (`Tile::far`).
    far: Vec<building::tile::Part>,
}

/// Puts a tile's parts in the order of the parent's parts that they are
/// in, so that naming those takes few bytes, and what is near is written
/// after what is near.
fn in_parents_order(held: &mut BTreeMap<TileId, Held>, id: TileId) {
    let of: HashMap<usize, u32> = held[&id.ancestor(id.level - 1)].owners.iter().enumerate().filter_map(|(k, o)| o.map(|o| (o.0, k as u32))).collect();
    let tile = held.get_mut(&id).expect("a tile held");
    let key = |n: usize| tile.within.get(n).copied().flatten().map(|w| w.0).or_else(|| tile.owners[n].and_then(|o| of.get(&o.0).copied()));
    let mut order: Vec<usize> = (0..tile.parts.len()).collect();
    order.sort_by_key(|&n| key(n));
    fn put<T: Clone>(list: &mut Vec<T>, order: &[usize]) {
        if !list.is_empty() {
            *list = order.iter().map(|&n| list[n].clone()).collect();
        }
    }
    put(&mut tile.parts, &order);
    put(&mut tile.owners, &order);
    put(&mut tile.within, &order);
    // Its children name its parts by their places.
    let mut place = vec![0u32; order.len()];
    order.iter().enumerate().for_each(|(new, &old)| place[old] = new as u32);
    for child in id.children() {
        if let Some(c) = held.get_mut(&child) {
            c.within.iter_mut().flatten().for_each(|w| w.0 = place[w.0 as usize]);
        }
    }
}

/// Files the buildings under tile `top`, a block or a quarter of one,
/// and makes the tiles from it down. `window_scale` is the block's
/// (`building::tile::Tile::window_scale`).
///
/// Three passes: what each tile holds, level by level from the leaves up
/// (a level's blocks are made from the level below's); then each tile as
/// the page will read it, from the root down, a building that is the
/// same as in the parent tile written as the parent's; then the files,
/// from the leaves up, each naming its children's digests.
pub fn run(block: TileId, buildings: &[Building], window_scale: f32) -> Result<Made, String> {
    if block.level < ROOT_LEVEL || block.level > lod::BLOCKS {
        return Err(format!("a tile of level {}: the tree is made from tiles of levels {ROOT_LEVEL} to {}", block.level, lod::BLOCKS));
    }
    let leaves: Vec<TileId> = laps::parallel::map(buildings, |_, b| leaf(b));
    let lumens: Vec<f64> = laps::parallel::map(buildings, |_, b| building::rules::building_window_lumens(b));
    for (b, leaf) in buildings.iter().zip(&leaves) {
        if leaf.ancestor(block.level) != block {
            return Err(format!("building {:?} is not in block {block:?}", b.source));
        }
    }
    laps::lap("buildings: filed");

    let mut held: BTreeMap<TileId, Held> = BTreeMap::new();
    let mut items: HashMap<TileId, Vec<lod::Item>> = HashMap::new();
    // Where each part of a level of blocks is among its tile's items.
    let mut places: HashMap<TileId, Vec<Option<u32>>> = HashMap::new();
    // The blocks of the buildings thicker than a house (`lod::far`).
    let mut far_items: HashMap<TileId, Vec<lod::Item>> = HashMap::new();
    for level in (block.level..=LEAF_LEVEL).rev() {
        let mut filed: BTreeMap<TileId, Vec<usize>> = BTreeMap::new();
        for (n, leaf) in leaves.iter().enumerate() {
            filed.entry(leaf.ancestor(level)).or_default().push(n);
        }
        let filed: Vec<(TileId, Vec<usize>)> = filed.into_iter().collect();
        let made: Vec<(Held, Vec<(lod::Item, Vec<usize>)>, Vec<lod::Item>)> = laps::parallel::map(&filed, |_, (id, under)| {
            let refs: Vec<&Building> = under.iter().map(|&n| &buildings[n]).collect();
            let lumens: f64 = under.iter().map(|&n| lumens[n]).sum();
            let base = refs.iter().map(|b| b.base).sum::<f64>() / refs.len() as f64;
            let origin = building::tile::origin_of(*id, base as f32);
            if level > lod::BLOCKS {
                let (parts, own): (Vec<_>, Vec<_>) = lod::individuals(level, &refs, origin).into_iter().unzip();
                let owners = under.iter().zip(own).map(|(&n, o)| Some((n, o))).collect();
                (Held { origin, parts, owners, within: Vec::new(), lumens, far: Vec::new() }, Vec::new(), Vec::new())
            } else {
                let (from, far_from): (Vec<lod::Item>, Vec<lod::Item>) = if level == lod::BLOCKS {
                    let from: Vec<lod::Item> = refs.iter().map(|b| lod::Item::of(b)).collect();
                    let far = lod::far(&from);
                    (from, far)
                } else {
                    let under = |map: &HashMap<TileId, Vec<lod::Item>>| id.children().iter().filter_map(|c| map.get(c)).flatten().cloned().collect();
                    (under(&items), under(&far_items))
                };
                let blocks = lod::grouped(&from, lod::tolerance(level));
                let parts = lod::parts(level, &blocks.iter().map(|b| b.0.clone()).collect::<Vec<_>>(), origin);
                let owners = vec![None; parts.len()];
                let far_blocks = lod::blocks(&far_from, lod::tolerance(level));
                let far = lod::far_parts(level, &far_blocks, origin);
                (Held { origin, parts, owners, within: Vec::new(), lumens, far }, blocks, far_blocks)
            }
        });
        let (mut next, mut next_far, mut next_places) = (HashMap::new(), HashMap::new(), HashMap::new());
        for ((id, under), (h, blocks, far_blocks)) in filed.iter().zip(made) {
            if level <= lod::BLOCKS {
                let (blocks, members): (Vec<lod::Item>, Vec<Vec<usize>>) = blocks.into_iter().unzip();
                let here = lod::places(level, &blocks);
                // Which block each item it was made of is in.
                let mut within = vec![None; members.iter().map(Vec::len).sum()];
                for (block, members) in here.iter().zip(&members) {
                    for &m in members {
                        within[m] = block.map(|k| (k, members.len() == 1));
                    }
                }
                if level == lod::BLOCKS {
                    // Of the buildings filed under it: its children's parts.
                    let of: HashMap<usize, Option<(u32, bool)>> = under.iter().copied().zip(within).collect();
                    for child in id.children() {
                        if let Some(c) = held.get_mut(&child) {
                            c.within = c.owners.iter().map(|o| o.and_then(|(n, _)| of[&n])).collect();
                        }
                    }
                } else {
                    let mut rest = within.into_iter();
                    for child in id.children() {
                        let Some(there) = places.get(&child) else { continue };
                        let theirs: Vec<_> = there.iter().zip(rest.by_ref().take(there.len())).filter_map(|(place, w)| place.map(|_| w)).collect();
                        held.get_mut(&child).expect("a tile with items").within = theirs;
                    }
                }
                next_places.insert(*id, here);
                next.insert(*id, blocks);
                next_far.insert(*id, far_blocks);
            }
            held.insert(*id, h);
        }
        (items, places) = (next, next_places);
        far_items = next_far;
        laps::lap(&format!("buildings: shapes of level {level}"));
    }

    // Each tile as read, from the root down.
    let mut read: HashMap<TileId, Tile> = HashMap::new();
    for level in block.level..=LEAF_LEVEL {
        let ids: Vec<TileId> = held.keys().filter(|id| id.level == level).copied().collect();
        if level > block.level {
            ids.iter().for_each(|id| in_parents_order(&mut held, *id));
        }
        let made: Vec<Result<Tile, String>> = laps::parallel::map(&ids, |_, id| {
            let h = &held[id];
            let parent = (level > block.level).then(|| id.ancestor(level - 1)).and_then(|p| read.get(&p).map(|t| (p, t)));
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
            // Where each part's walls and roof come from (`LookFrom`): the
            // parent's part of it, where it stands alone there too; else a
            // block's held, and a building's the rule's, worked out where
            // the tile is read, or held where the map says what it is made
            // of. One merged in a block of the parent's names it.
            let same: HashMap<usize, usize> = parent
                .filter(|_| level > lod::BLOCKS + 1)
                .map(|(p, _)| held[&p].owners.iter().enumerate().filter_map(|(k, o)| o.map(|o| (o.0, k))).collect())
                .unwrap_or_default();
            let look_from: Vec<LookFrom> = h
                .owners
                .iter()
                .zip(&inherited)
                .enumerate()
                .map(|(at, (o, i))| {
                    let within = h.within.get(at).copied().flatten();
                    let same = o.and_then(|(n, _)| same.get(&n)).map(|&k| k as u32);
                    match (i.or(same), within, o) {
                        (Some(k), _, _) | (_, Some((k, true)), _) => LookFrom::Parent(k),
                        (_, w, Some((n, _))) if !building::look::given(&buildings[*n].style) => LookFrom::Rule(w.map(|w| w.0)),
                        (_, w, _) => LookFrom::Held(w.map(|w| w.0)),
                    }
                })
                .collect();
            let tile = Tile { id: *id, children: Vec::new(), origin: h.origin, tolerance, window_scale, parts, inherited, look_from, far: h.far.clone() };
            let mut read = tile.as_read(parent.map(|(_, t)| t))?;
            read.window_scale = scale_for(&read, h.lumens, window_scale);
            Ok(read)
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
    for level in (block.level..=LEAF_LEVEL).rev() {
        let ids: Vec<TileId> = held.keys().filter(|id| id.level == level).copied().collect();
        let made: Vec<Result<(TileId, Node, u64, usize, usize, Vec<u8>), String>> = laps::parallel::map(&ids, |_, id| {
            let children = if level == LEAF_LEVEL { Vec::new() } else { id.children().iter().filter_map(|c| nodes.get(c).cloned()).collect() };
            Ok(file(read[id].clone(), children))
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
    let mut roots: Vec<Node> = nodes.into_values().filter(|n| n.tile[0] as u8 == block.level).collect();
    roots.sort_by_key(|n| (n.tile[1], n.tile[2]));
    levels.reverse();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let items = Items { blocks: items.remove(&block).unwrap_or_default(), far: far_items.remove(&block).unwrap_or_default() };
    Ok(Made { files, roots, items, report: Report { block: [block.level as u32, block.x, block.y], buildings: buildings.len(), window_scale, land_light_lm: 0.0, windows_lm: 0.0, levels } })
}

/// A tile's window scale (`Tile::window_scale`): the block's, times
/// what the buildings filed under it send out of their windows over what
/// its parts, as drawn, do, so that the light of its lit windows is the
/// same at every level, whatever a coarser level merges, lowers, leaves
/// out or draws without walls (README, "Buildings", "At night"). The
/// block's where its parts have no windows to carry it: that light is
/// lost, and `buildings_test` bounds how much.
fn scale_for(tile: &Tile, buildings: f64, block: f32) -> f32 {
    let drawn: f64 = tile.parts.iter().map(building::rules::part_window_lumens).sum();
    if drawn > 0.0 { (block as f64 * buildings / drawn) as f32 } else { block }
}

/// A tile's file and node, its children's nodes given: its triangles,
/// how many parts and how many of its parent's, and its bytes.
fn file(mut tile: Tile, children: Vec<Node>) -> (TileId, Node, u64, usize, usize, Vec<u8>) {
    let (id, level) = (tile.id, tile.id.level);
    tile.children = children;
    let bytes = tile.encode();
    let origin = tile.origin;
    let triangles: u64 = tile.parts.iter().map(|p| mesh::mesh(p, origin).indices.len() as u64 / 3).sum();
    let points: Vec<DVec3> = tile.parts.iter().flat_map(|p| corners(p, origin)).chain(tile.children.iter().flat_map(|c| {
        let centre = c.centre();
        let h = c.half.map(DVec3::from_array);
        [-1.0, 1.0].into_iter().flat_map(move |a| [-1.0, 1.0].into_iter().flat_map(move |b| [-1.0, 1.0].into_iter().map(move |d| centre + h[0] * a + h[1] * b + h[2] * d)))
    })).collect();
    let fade = tile.parts.iter().map(|p| p.fade[1] as f64).chain(tile.children.iter().map(|c| c.fade)).fold(0.0, f64::max);
    let (centre, half) = boxed(id, origin, &points);
    let node = Node { tile: [level as u32, id.x, id.y], centre: centre.to_array(), half: half.map(|h| h.to_array()), fade, digest: index::digest(&bytes), bytes: bytes.len() as u64, triangles };
    (id, node, triangles, tile.parts.len(), tile.inherited.iter().filter(|i| i.is_some()).count(), bytes)
}

/// A block's own tile, of `ROOT_LEVEL`, made from its quarters' (`run`
/// of each): their blocks of buildings, `items`, and their tiles'
/// nodes, by quarter. The same as `run` of the whole block makes of
/// it: its origin over the mean foot of every building of the block,
/// its blocks made from its children's in their order.
/// None for a block with no buildings, which has no tile.
pub fn top(block: TileId, buildings: &[Building], items: &HashMap<TileId, Items>, nodes: &HashMap<TileId, Node>, window_scale: f32) -> Result<Option<(Vec<(String, Vec<u8>)>, Node, LevelReport)>, String> {
    if block.level != ROOT_LEVEL {
        return Err(format!("a block of level {}, not {ROOT_LEVEL}", block.level));
    }
    if buildings.is_empty() {
        return Ok(None);
    }
    let base = buildings.iter().map(|b| b.base).sum::<f64>() / buildings.len() as f64;
    let origin = building::tile::origin_of(block, base as f32);
    let from: Vec<lod::Item> = block.children().iter().filter_map(|c| items.get(c)).flat_map(|i| i.blocks.iter()).cloned().collect();
    let blocks = lod::blocks(&from, lod::tolerance(ROOT_LEVEL));
    let parts = lod::parts(ROOT_LEVEL, &blocks, origin);
    let far_from: Vec<lod::Item> = block.children().iter().filter_map(|c| items.get(c)).flat_map(|i| i.far.iter()).cloned().collect();
    let far = lod::far_parts(ROOT_LEVEL, &lod::blocks(&far_from, lod::tolerance(ROOT_LEVEL)), origin);
    let tolerance = lod::tolerance(ROOT_LEVEL) as f32;
    let inherited = vec![None; parts.len()];
    let look_from = vec![LookFrom::Held(None); parts.len()];
    let mut read = Tile { id: block, children: Vec::new(), origin, tolerance, window_scale, parts, inherited, look_from, far }.as_read(None)?;
    read.window_scale = scale_for(&read, buildings.iter().map(building::rules::building_window_lumens).sum(), window_scale);
    let children = block.children().iter().filter_map(|c| nodes.get(c).cloned()).collect();
    let (id, node, triangles, count, _, bytes) = file(read, children);
    let report = LevelReport { level: ROOT_LEVEL, tolerance: lod::tolerance(ROOT_LEVEL), tiles: 1, parts: count, inherited: 0, triangles, bytes: node.bytes, largest: node.bytes };
    Ok(Some((vec![(id.file("bld"), bytes)], node, report)))
}

/// The root of the tree from every block's roots.
pub fn root(blocks: Vec<Vec<Node>>, dir: &str, block_level: u8, attribution: Vec<String>, window_scales: Vec<([u32; 3], f32)>) -> Root {
    let mut roots: Vec<Node> = blocks.into_iter().flatten().collect();
    roots.sort_by_key(|n| (n.tile[1], n.tile[2]));
    Root { format: building::tile::FORMAT, attribution, dir: dir.to_string(), block_level, root_level: ROOT_LEVEL, leaf_level: LEAF_LEVEL, roots, window_scales }
}
