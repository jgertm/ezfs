//! What each level of the tree holds: every building near, blocks of
//! them further out, then nothing.
//!
//! A tile of level `L` is drawn where its tolerance, `tolerance(L)`, is
//! no more than a pixel at its nearest point (as the bridges' are,
//! `landmark::bridges`), and holds what is filed under it, by the middle
//! of its outline, made to that tolerance:
//!
//! | Level | Tile | Tolerance | What a building is |
//! |---|---|---|---|
//! | 16 | 300 m | 0.4 m | itself, its outline simplified to 0.4 m, its roof as the map says |
//! | 15 | 600 m | 0.8 m | itself, simplified to 0.8 m |
//! | 14 to 11 | 1.2 to 9.8 km | 1.6 to 12.8 m | a block: neighbours merged (`blocks`), a pitched roof flat; or a large hipped roof, itself |
//! | 10 | 20 km | 25.6 m | a block, if it stands at least a quarter of the tolerance high; otherwise nothing |
//!
//! **Blocks.** Two buildings of a tile are merged where they are no
//! further apart than twice the tolerance (so that what fills the gap
//! is within the tolerance of one of them) and every top of the block
//! that makes is within the tolerance of its own, the mean of its
//! members' weighted by their areas: so a tower
//! stands alone above the houses round it until it is too far to be
//! seen, and the skyline keeps its outline. A block's outline is its
//! members' filled onto cells of an eighth of the tolerance, gaps up to
//! twice the tolerance closed and the edges traced and simplified
//! (`shape::merge`): within a tolerance and a quarter of its members'
//! outlines. Members that touch only at a corner can stay apart when the
//! gaps are closed: each outline that stays is a block of its own
//! (`outlined`), so that no building is left out. A block's foot is its
//! lowest member's.
//!
//! A hipped roof that rises more than the tolerance is not within it
//! when it is flat, and a district of them would change shape in one
//! picture. Such a building stands alone and keeps its roof (`Item::rise`);
//! a house is too low for this.
//!
//! **Gone.** A building or block is gone where it is less than a
//! sixteenth of a pixel thick (`scene::GONE`), its thickness being the
//! lesser of its height and the side of a square of its area; from half
//! that it fades (`Part::fade`).

use std::collections::HashMap;

use glam::DVec3;

use crate::shape::{self, Plane};
use crate::tile::Part;
use crate::{Building, Kind, Roof};

pub const ROOT_LEVEL: u8 = 10;
pub const LEAF_LEVEL: u8 = 16;
/// The finest level at which buildings are merged into blocks.
pub const BLOCKS: u8 = 14;
/// The coarsest level that draws every pitched roof: coarser, a pitched
/// roof is flat, but for a large hipped one (`Item::rise`).
pub const ROOFS: u8 = 15;

/// How far a tile's shapes may be from the buildings', m: 0.4 m at the
/// leaves, twice that each level up, as a tile's side doubles. A tile is
/// then about 700 times its tolerance across, as many pixels as the
/// picture is high where it is first drawn: little of what it holds is
/// finer than the picture needs (a terrain tile is 256 samples).
pub fn tolerance(level: u8) -> f64 {
    let buildings = 0.4 * 2f64.powi((LEAF_LEVEL - level.min(LEAF_LEVEL)) as i32);
    if level < BLOCKS { BLOCK_SPACING * buildings } else { buildings }
}

/// How much coarser the levels of blocks under level 14 are than the
/// halving would make them: a block level is drawn from further out, so
/// that fewer blocks of finer outline stand between the buildings near
/// and the city far (README, "Buildings", "Levels of detail").
pub const BLOCK_SPACING: f64 = 1.5;

/// Whether a building this high, m, is drawn with walls in a tile of
/// `tolerance`: where its walls are at least a quarter of the tolerance,
/// about a third of a pixel where the page draws the tile nearest. From low
/// over the ground a building is its walls: a flat roof is seen from its
/// edge, and a district of roofs alone is not seen at all.
pub fn walled(height: f32, tolerance: f32) -> bool {
    4.0 * height > tolerance
}

/// The pixel sizes, m, where a thing of this thickness begins to fade
/// and where it is gone: the module's notes.
pub fn fade(thickness: f64) -> [f32; 2] {
    let gone = thickness / (1.0 / 16.0);
    [(gone / 2.0) as f32, gone as f32]
}

/// From 0 to 1, by `noise` of where a building's foot is
/// (`noise::BUILDING_LOOK`), in cells of a metre: two buildings' are as
/// good as unrelated.
pub fn look(foot: DVec3) -> f32 {
    noise::value(noise::BUILDING_LOOK.key(), noise::Point::new(noise::volume(foot, 1.0))) as f32
}

/// How far outlines are simplified, as a share of the tolerance: what
/// rounding to the file's quantum, a quarter of the tolerance, can add
/// (half its diagonal) taken off, so that a corner is within the
/// tolerance of where it was.
pub const SIMPLIFY: f64 = 1.0 - std::f64::consts::SQRT_2 / 8.0;

/// A shape as a tile's part of `level`, about `origin`.
#[allow(clippy::too_many_arguments)]
pub fn part(origin: DVec3, kind: Kind, roof: Roof, rings: &[Vec<[f64; 2]>], base: f64, height: f64, rise: f64, level: u8, look: (u8, u8)) -> Part {
    let first = Plane::new(rings[0][0]);
    let flat: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|&p| first.to_plane(p)).collect()).collect();
    let middle = first.from_plane(shape::centroid(&flat));
    let plane = Plane::new(middle);
    let local: Vec<Vec<[f32; 2]>> = rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).map(|p| [p[0] as f32, p[1] as f32]).collect()).collect();
    let foot = geodesy::to_ecef(geodesy::Geodetic::from_degrees(middle[0], middle[1], base));
    crate::tile::part(kind, roof, (foot - origin).as_vec3(), height as f32, rise as f32, local, origin, tolerance(level) as f32, look)
}

/// A ring simplified to `tolerance` in its building's plane: its
/// rectangle where that is within the tolerance, else its corners
/// within it of the lines between those kept (`shape::simplify`), or as
/// it was where that would leave nothing; and whether it is as it was.
fn simplified(rings: &[Vec<[f64; 2]>], tolerance: f64) -> (Vec<Vec<[f64; 2]>>, bool) {
    let plane = Plane::new(rings[0][0]);
    let mut out = Vec::new();
    let mut whole = true;
    // A building of one ring that its rectangle is within the tolerance
    // of is that rectangle.
    if rings.len() == 1 {
        let flat: Vec<[f64; 2]> = rings[0].iter().map(|&p| plane.to_plane(p)).collect();
        if let Some(rect) = shape::rectangle(&flat, tolerance) {
            return (vec![rect.into_iter().map(|p| plane.from_plane(p)).collect()], false);
        }
    }
    for (n, ring) in rings.iter().enumerate() {
        let flat: Vec<[f64; 2]> = ring.iter().map(|&p| plane.to_plane(p)).collect();
        match shape::simplify(&flat, tolerance) {
            Some(s) => {
                whole &= s.len() == ring.len();
                out.push(s.into_iter().map(|p| plane.from_plane(p)).collect())
            }
            None if n == 0 => out.push(ring.clone()),
            None => whole = false,
        }
    }
    (out, whole)
}

/// What a tile of a level above `BLOCKS` holds of the buildings filed
/// under it, about `origin`; and for each whether it is the building as
/// it is, nothing simplified away and its roof its own: so that it is
/// the same at every level from there down (`modeller`, "inherited").
pub fn individuals(level: u8, buildings: &[&Building], origin: DVec3) -> Vec<(Part, bool)> {
    let t = tolerance(level);
    buildings
        .iter()
        .map(|b| {
            let (rings, whole) = simplified(&b.rings, SIMPLIFY * t);
            let (roof, height, rise) = if level >= ROOFS || b.roof == Roof::Flat { (b.roof, b.height, b.rise) } else { (Roof::Flat, b.height + b.rise / 2.0, 0.0) };
            let own = whole && (level >= ROOFS || b.roof == Roof::Flat);
            let mut part = part(origin, b.kind, roof, &rings, b.base, height, rise, level, crate::look::of(b, shape_area(b)));
            part.commercial = b.commercial;
            (part, own)
        })
        .collect()
}

/// A building, or a block of them, as the blocks of the next level up
/// are made from it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Item {
    /// `[lat, lon]`, degrees, as `Building::rings`.
    pub rings: Vec<Vec<[f64; 2]>>,
    /// The lowest foot, above the ellipsoid, m.
    pub base: f64,
    /// Its area, and the sum of its buildings' tops above the ellipsoid
    /// times their areas, m² and m³.
    pub area: f64,
    pub weighted: f64,
    /// Its buildings' lowest and highest tops above the ellipsoid, m.
    pub low: f64,
    pub high: f64,
    /// The rise of its hipped roof, m, while it is one building that keeps
    /// it: 0 for a house, another roof, or a block.
    pub rise: f64,
    /// The ground each kind covers, m², by `Kind::code`.
    pub kinds: [f64; 7],
    /// What its buildings are made of, over their ground (`look::Mix`).
    pub mix: crate::look::Mix,
    /// Its walls and roof while it is one building: that building's.
    pub one: Option<(u8, u8)>,
}

impl Item {
    pub fn of(b: &Building) -> Item {
        let area = shape_area(b).max(1.0);
        let top = b.base + b.top();
        let mut kinds = [0.0; 7];
        kinds[b.kind.code() as usize] = area;
        let (wall, roof) = crate::look::of(b, area);
        let mix = crate::look::Mix::of(wall, roof, area);
        let rise = if b.roof == Roof::Hipped && b.kind != Kind::House { b.rise } else { 0.0 };
        Item { rings: b.rings.clone(), base: b.base, area, weighted: area * top, low: top, high: top, rise, kinds, mix, one: Some((wall, roof)) }
    }

    /// Its top: the mean of its buildings' weighted by their areas.
    pub fn top(&self) -> f64 {
        self.weighted / self.area
    }

    /// The lesser of its height and the side of a square of its area,
    /// m: as `Part::fade` measures a part.
    pub fn thickness(&self) -> f64 {
        (self.top() - self.base).min(self.area.sqrt())
    }

    /// The kind that covers most of its ground.
    pub fn kind(&self) -> Kind {
        let n = (0..7).max_by(|&a, &b| self.kinds[a].total_cmp(&self.kinds[b]).then(b.cmp(&a))).unwrap_or(6);
        Kind::from_code(n as u8).unwrap_or(Kind::Other)
    }
}

/// The thickest a house is, m (`Item::thickness`): the renderer's
/// `HOUSE_THICKNESS`. A building no thicker casts no far shadow (`far`).
pub const HOUSE_THICKNESS: f64 = 8.0;

/// Of a tile's buildings, those that cast into the coarse shadow maps:
/// each thicker than a house. Their blocks (`blocks`, `parts`) are the
/// tile's far casters (`tile::Tile::far`). A coarse level's blocks merge
/// houses with their gardens and the streets between them: their shadow
/// would be a dark patch where the houses' own are a few dark texels
/// apart.
pub fn far(items: &[Item]) -> Vec<Item> {
    items.iter().filter(|i| i.thickness() > HOUSE_THICKNESS).cloned().collect()
}

/// The finest level whose blocks no taller than its tolerance are left
/// out: a block that low is within the tolerance of the ground. Level 10 is drawn
/// where a pixel is 25.6 m or more, 11 km off on a Deck's picture, where
/// the haze hides most of a district; a finer level's low blocks are
/// kept, so that a district does not end where it is still seen.
pub const LOW_LEFT_OUT: u8 = 10;

/// What a tile of a level of blocks holds: its items as parts, about
/// `origin`; at `LOW_LEFT_OUT` and coarser, those no taller than the
/// tolerance left out.
pub fn parts(level: u8, items: &[Item], origin: DVec3) -> Vec<Part> {
    parts_from(LOW_LEFT_OUT, level, items, origin)
}

/// The finest level whose far casters no taller than its tolerance are
/// left out: they cast only into the coarsest map, whose texel is wider
/// than such a block is high.
pub const LOW_FAR_LEFT_OUT: u8 = 12;

/// A tile's far casters (`far`) as parts.
pub fn far_parts(level: u8, items: &[Item], origin: DVec3) -> Vec<Part> {
    parts_from(LOW_FAR_LEFT_OUT, level, items, origin)
}

/// Whether an item is one of its tile's parts.
fn kept(left_out: u8, level: u8, item: &Item) -> bool {
    level > left_out || item.top() - item.base > tolerance(level)
}

/// Which of a tile's parts (`parts`) each of its items is.
pub fn places(level: u8, items: &[Item]) -> Vec<Option<u32>> {
    let mut next = 0;
    items
        .iter()
        .map(|i| {
            let here = kept(LOW_LEFT_OUT, level, i).then_some(next);
            next += u32::from(here.is_some());
            here
        })
        .collect()
}

fn parts_from(left_out: u8, level: u8, items: &[Item], origin: DVec3) -> Vec<Part> {
    items
        .iter()
        .filter(|i| kept(left_out, level, i))
        .map(|i| {
            let roof = if i.rise > 0.0 { Roof::Hipped } else { Roof::Flat };
            part(origin, i.kind(), roof, &i.rings, i.base, i.top() - i.base - i.rise, i.rise, level, i.one.unwrap_or_else(|| i.mix.choice()))
        })
        .collect()
}

fn shape_area(b: &Building) -> f64 {
    let plane = Plane::new(b.rings[0][0]);
    shape::area(&b.rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect::<Vec<_>>())
}

/// The blocks `items` make at tolerance `t`: the module's notes. Each
/// block is an item of its own, for the next level up.
pub fn blocks(items: &[Item], t: f64) -> Vec<Item> {
    grouped(items, t).into_iter().map(|(block, _)| block).collect()
}

/// The blocks, and which of `items` each is made of.
pub fn grouped(items: &[Item], t: f64) -> Vec<(Item, Vec<usize>)> {
    if items.is_empty() {
        return Vec::new();
    }
    // Everything in one plane at the middle of the first: for finding
    // neighbours, which are metres apart, where the plane is exact
    // enough; each block's outline is made in a plane of its own.
    let plane = Plane::new(items[0].rings[0][0]);
    let flat: Vec<Vec<Vec<[f64; 2]>>> = items.iter().map(|b| b.rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect()).collect();
    let boxes: Vec<[f64; 4]> = flat
        .iter()
        .map(|r| {
            let xs = r[0].iter().map(|p| p[0]);
            let ys = r[0].iter().map(|p| p[1]);
            [xs.clone().fold(f64::INFINITY, f64::min), ys.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max), ys.fold(f64::NEG_INFINITY, f64::max)]
        })
        .collect();
    // Neighbours: boxes in cells, then the outlines' own distance.
    let cell = (2.0 * t).max(50.0);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (n, b) in boxes.iter().enumerate() {
        for x in ((b[0] - 2.0 * t) / cell).floor() as i64..=((b[2] + 2.0 * t) / cell).floor() as i64 {
            for y in ((b[1] - 2.0 * t) / cell).floor() as i64..=((b[3] + 2.0 * t) / cell).floor() as i64 {
                grid.entry((x, y)).or_default().push(n);
            }
        }
    }
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut keys: Vec<&(i64, i64)> = grid.keys().collect();
    keys.sort_unstable();
    for key in keys {
        let near = &grid[key];
        for (i, &a) in near.iter().enumerate() {
            for &b in &near[i + 1..] {
                let (a, b) = (a.min(b), a.max(b));
                if a == b || !seen.insert((a, b)) {
                    continue;
                }
                let (p, q) = (boxes[a], boxes[b]);
                if p[0] - 2.0 * t > q[2] || q[0] - 2.0 * t > p[2] || p[1] - 2.0 * t > q[3] || q[1] - 2.0 * t > p[3] {
                    continue;
                }
                // A roof that keeps its shape stands alone.
                if items[a].rise.max(items[b].rise) > t {
                    continue;
                }
                // Tops too far apart never join: no need to measure.
                if items[a].high.max(items[b].high) - items[a].low.min(items[b].low) > 2.0 * t {
                    continue;
                }
                let d = shape::distance(&flat[a], &flat[b]);
                if d <= 2.0 * t {
                    pairs.push((d, a, b));
                }
            }
        }
    }
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));

    // Joined nearest first, while every top of a block is within `t`
    // of the block's.
    let mut parent: Vec<usize> = (0..items.len()).collect();
    let mut span: Vec<(f64, f64, f64, f64)> = items.iter().map(|i| (i.low, i.high, i.area, i.weighted)).collect();
    fn find(parent: &mut [usize], mut n: usize) -> usize {
        while parent[n] != n {
            parent[n] = parent[parent[n]];
            n = parent[n];
        }
        n
    }
    for (_, a, b) in pairs {
        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
        if ra == rb {
            continue;
        }
        let (low, high) = (span[ra].0.min(span[rb].0), span[ra].1.max(span[rb].1));
        let (area, weighted) = (span[ra].2 + span[rb].2, span[ra].3 + span[rb].3);
        let mean = weighted / area;
        if high - mean > t || mean - low > t {
            continue;
        }
        let (keep, gone) = (ra.min(rb), ra.max(rb));
        parent[gone] = keep;
        span[keep] = (low, high, area, weighted);
    }
    let mut members: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for n in 0..items.len() {
        let r = find(&mut parent, n);
        members.entry(r).or_default().push(n);
    }
    let groups: Vec<Vec<usize>> = members.into_values().collect();
    laps::parallel::map(&groups, |_, members| {
        outlined(items, &flat, plane, members, t)
            .into_iter()
            .map(|(rings, members)| (block(items, rings, &members, t), members))
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect()
}

type Rings = Vec<Vec<[f64; 2]>>;

/// The outlines that `members` of `items` fill, and which of them fill
/// each: those that touch only at a corner, or nearly, stay apart, for the
/// closing fills little between two corners. `flat` holds the items'
/// outlines in `plane`.
fn outlined(items: &[Item], flat: &[Rings], plane: Plane, members: &[usize], t: f64) -> Vec<(Rings, Vec<usize>)> {
    let alone = || simplified(&items[members[0]].rings, SIMPLIFY * t).0;
    if members.len() == 1 {
        return vec![(alone(), members.to_vec())];
    }
    let own = Plane::new(plane.from_plane(shape::centroid(&flat[members[0]])));
    let outlines: Vec<Rings> = members.iter().map(|&m| items[m].rings.iter().map(|r| r.iter().map(|&p| own.to_plane(p)).collect()).collect()).collect();
    let refs: Vec<&[Vec<[f64; 2]>]> = outlines.iter().map(|o| o.as_slice()).collect();
    let (outer, yards): (Rings, Rings) = shape::merge(&refs, t).into_iter().partition(|r| shape::signed_area2(r) > 0.0);
    if outer.is_empty() {
        return vec![(alone(), members.to_vec())];
    }
    let pieces: Vec<Rings> = outer
        .into_iter()
        .map(|outer| {
            let inside: Rings = yards.iter().filter(|yard| shape::contains(std::slice::from_ref(&outer), yard[0])).cloned().collect();
            [vec![outer], inside].concat()
        })
        .collect();
    // A member is in the piece it is nearest to.
    let mut filled: Vec<Vec<usize>> = vec![Vec::new(); pieces.len()];
    for (&m, outline) in members.iter().zip(&outlines) {
        let away: Vec<f64> = pieces.iter().map(|piece| shape::distance(outline, piece)).collect();
        filled[(0..away.len()).min_by(|&a, &b| away[a].total_cmp(&away[b])).unwrap()].push(m);
    }
    pieces
        .into_iter()
        .zip(filled)
        .filter(|(_, members)| !members.is_empty())
        .map(|(piece, members)| {
            // A block that its rectangle is within the tolerance of, as
            // a house can be, is that rectangle.
            let rings = match shape::rectangle(&piece[0], 0.7 * t) {
                Some(rect) if piece.len() == 1 => vec![rect],
                _ => piece,
            };
            (rings.into_iter().map(|r| r.into_iter().map(|p| own.from_plane(p)).collect()).collect(), members)
        })
        .collect()
}

/// The block that `members` of `items` make, of the outline `rings`.
fn block(items: &[Item], rings: Rings, members: &[usize], t: f64) -> Item {
    let first = &items[members[0]];
    let mut kinds = [0.0; 7];
    let mut mix = crate::look::Mix::default();
    for &m in members {
        for k in 0..7 {
            kinds[k] += items[m].kinds[k];
        }
        mix.add(&items[m].mix);
    }
    Item {
        rings,
        base: members.iter().map(|&m| items[m].base).fold(f64::INFINITY, f64::min),
        area: members.iter().map(|&m| items[m].area).sum(),
        weighted: members.iter().map(|&m| items[m].weighted).sum(),
        low: members.iter().map(|&m| items[m].low).fold(f64::INFINITY, f64::min),
        high: members.iter().map(|&m| items[m].high).fold(f64::NEG_INFINITY, f64::max),
        rise: if first.rise > t { first.rise } else { 0.0 },
        kinds,
        mix,
        one: if members.len() == 1 { first.one } else { None },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Basis, Source};

    fn house(at: [f64; 2], height: f64, side: f64) -> Building {
        let plane = Plane::new(at);
        let ring = [[0.0, 0.0], [side, 0.0], [side, side], [0.0, side]].map(|p| plane.from_plane(p)).to_vec();
        Building { source: Source::Way(1), kind: Kind::House, roof: Roof::Flat, rings: vec![ring], base: 10.0, height, rise: 0.0, basis: Basis::Rule, commercial: false, style: Default::default() }
    }

    #[test]
    fn houses_merge_and_a_tower_stands_alone() {
        let at = [37.78, -122.4];
        let plane = Plane::new(at);
        let mut row: Vec<Building> = (0..10).map(|n| house(plane.from_plane([n as f64 * 11.0, 0.0]), 5.0, 10.0)).collect();
        row.push(house(plane.from_plane([110.0 + 3.0, 0.0]), 120.0, 10.0));
        let items: Vec<Item> = row.iter().map(|b| Item::of(b)).collect();
        let blocks = blocks(&items, 6.4);
        assert_eq!(blocks.len(), 2, "the houses and the tower");
        let tower = blocks.iter().find(|b| b.high > 100.0).expect("the tower");
        assert!((tower.top() - 130.0).abs() < 1e-6);
        let houses = blocks.iter().find(|b| b.high < 100.0).unwrap();
        assert!((houses.top() - 15.0).abs() < 1e-6);
        // A level up, from the blocks: still apart.
        let up = super::blocks(&blocks, 25.6);
        assert_eq!(up.len(), 2);
        let origin = geodesy::to_ecef(geodesy::Geodetic::from_degrees(at[0], at[1], 0.0));
        let parts = parts(ROOT_LEVEL, &up, origin);
        assert_eq!(parts.len(), 1, "at the root level the houses are gone, the tower stays");
        assert!(look(origin) >= 0.0 && look(origin) <= 1.0);
    }

    /// Every house is in the outline of its block, or within the tolerance
    /// of it: also a row that touches the next only at a corner.
    #[test]
    fn no_house_is_lost_between_two_levels() {
        let plane = Plane::new([37.645, -122.445]);
        let t = tolerance(BLOCKS);
        let row: Vec<Building> = (0..12).map(|n| house(plane.from_plane([n as f64 * 12.0, if n < 6 { 0.0 } else { 12.0 }]), 5.0, 10.0)).collect();
        let items: Vec<Item> = row.iter().map(Item::of).collect();
        let made = grouped(&items, t);
        assert_eq!(made.iter().map(|(_, members)| members.len()).sum::<usize>(), row.len());
        for (block, members) in &made {
            let outline: Rings = block.rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect();
            for &m in members {
                let own: Rings = row[m].rings.iter().map(|r| r.iter().map(|&p| plane.to_plane(p)).collect()).collect();
                assert!(shape::contains(&outline, shape::centroid(&own)), "house {m} is not in its block");
            }
        }
    }

    #[test]
    fn a_large_hipped_roof_keeps_its_shape_until_it_is_within_the_tolerance() {
        let at = [37.43, -122.17];
        let plane = Plane::new(at);
        let hall = |x: f64, rise: f64| Building { kind: Kind::Civic, roof: Roof::Hipped, rise, ..house(plane.from_plane([x, 0.0]), 8.0, 20.0) };
        let row = [hall(0.0, 5.0), hall(21.0, 5.0), hall(42.0, 1.0), hall(63.0, 1.0)];
        let origin = geodesy::to_ecef(geodesy::Geodetic::from_degrees(at[0], at[1], 0.0));
        let near = blocks(&row.iter().map(Item::of).collect::<Vec<_>>(), 1.6);
        let parts = parts(BLOCKS, &near, origin);
        let mut shapes: Vec<_> = parts.iter().map(|p| (p.roof, p.height, p.rise)).collect();
        shapes.sort_by(|a, b| b.2.total_cmp(&a.2));
        assert_eq!(shapes, [(Roof::Hipped, 8.0, 5.0), (Roof::Hipped, 8.0, 5.0), (Roof::Flat, 9.0, 0.0)]);
        let far = blocks(&near, 6.4);
        assert_eq!((far.len(), far[0].rise), (1, 0.0), "one flat block, further out");
    }
}
