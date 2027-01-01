//! The buildings the page draws: a quadtree of tiles,
//! `<dir>/<block>/<level>/<x>/<y>.bld`, and its root, `buildings.json`,
//! made by `modeller buildings` from the buildings `lod` makes of each
//! level.
//!
//! The tree is the bridges' (`landmark::bridges`): tiles of the terrain's
//! addresses from `lod::ROOT_LEVEL` to `lod::LEAF_LEVEL`, each holding
//! what is filed under it at its level's tolerance, its children
//! replacing it where that tolerance would be more than a pixel. Its
//! nodes are the bridges' `Node`s, a box, a fade, a digest, and so is
//! its root.
//!
//! # The file
//!
//! Little-endian, `BLD6`, the length of the body once inflated as a
//! u32, then the body as raw DEFLATE. The tile's address is not in it:
//! whoever reads a tile knows which it asked for. The body:
//!
//! | Bytes | What |
//! |---|---|
//! | 1 | how many children |
//! | 41 or more each | a child: which quarter of this tile it is, u8 (x's bit, then y's); its box's middle from this tile's origin, 3 × f32; the box's half extents along the east, north and up of the child's middle (`axes_of`), 3 × f32; fade f32; digest 8 bytes; bytes and triangles, varints |
//! | 4 | the origin's height above the ellipsoid, f32, over the tile's middle (`origin_of`) |
//! | 4, 4 | the level's tolerance, and the block's window scale (`window_scale`), f32 |
//! | 4 | how many buildings, u32 |
//! | | the buildings' fields, a column each, below |
//! | | the commercial tail's length in bytes, a varint, then the tail |
//! | 4 | how many far casters (`Tile::far`), u32 |
//! | | the far casters' fields, a column each, as the buildings' |
//!
//! Each field of every building before the next field, so that like
//! goes with like for DEFLATE (as the roads' tables are packed,
//! `road::packing`). Each column is its length in bytes, a varint, then
//! the column. Whole numbers are LEB128 varints, signed ones zigzagged.
//!
//! | Column | A building's entry |
//! |---|---|
//! | flags | a byte: kind (low four bits), roof (the next two), the next where its one ring is a parallelogram, of which only three corners are written, and the top bit where the building is its parent tile's, as it was there |
//! | parent | for each building that is its parent's: which of the parent's, from the one before |
//! | east, north | the anchor's place in the plane tangent at the origin, in quanta, from the building before's |
//! | up | the anchor's height over that plane, cm, from the building before's |
//! | heights | its height and its roof's rise, dm; the rise only for a pitched roof |
//! | rings | how many rings, and for each how many corners |
//! | x, y | the corners, of the anchor in the building's own tangent plane turned by its angle, in quanta, each from the one before |
//! | angle | the angle of its longest wall from east, u8, 256ths of a turn |
//! | from | where its walls, its roof and its look come from (`LookFrom`): 0 the rule, worked out as the tile is read (`look::derived`); 1 held here; 2 the parent's part of the same building or block; 3 and 4 as 0 and 1, for one that is merged with others in a block of the parent's |
//! | look | for each held: its walls and its roof, indices into `look::WALLS` and `look::ROOFS`, a byte each |
//! | same | for each that has a part of the parent's (2 to 4): which of the parent's, from the one before |
//!
//! The commercial tail lists the one-based indices of non-inherited
//! parts eligible for commercial profiles, as unsigned varint deltas.
//! A far caster is never its parent's, and its walls and roof are held.
//!
//! The quantum is a quarter of the tolerance. What a building holds that
//! the file does not is worked out when it is read: its roof's triangles
//! (a fan where its one ring turns the same way at every corner, cut
//! otherwise, `shape::triangulate`), its fade and look (`lod::fade`,
//! `lod::look`), and whether it has walls (`Part::walls`). A building
//! that is its parent's is that building, moved to this tile's origin:
//! where a finer level changes nothing, it is not written twice.

use glam::{DVec3, Vec3};
use landmark::bridges::Node;
use serde::{Deserialize, Serialize};
use terrain::TileId;

use crate::{Kind, Roof};

pub const MAGIC: [u8; 4] = *b"BLD6";
pub const FORMAT: u32 = 6;

/// A tile's origin: over the middle of the tile, at `base` above the
/// ellipsoid. The build makes every tile's so, and a file holds `base`
/// alone (BLD6, above).
pub fn origin_of(id: TileId, base: f32) -> DVec3 {
    let middle = |lo: f64| lo + id.size() / 2.0;
    geodesy::to_ecef(geodesy::Geodetic::from_degrees(middle(id.south()), middle(id.west()), base as f64))
}

/// The axes a tile's box is along, as its parent's file has them: east,
/// north and up over the middle of the tile.
pub fn axes_of(id: TileId) -> [DVec3; 3] {
    crate::mesh::axes(origin_of(id, 0.0))
}

/// The height `origin_of` was given for an origin made by it.
fn base_of(origin: DVec3) -> f32 {
    geodesy::from_ecef(origin).height as f32
}

/// What the page shows while it draws Microsoft's footprints or heights,
/// as their licence asks to be named.
pub const MICROSOFT: &str = "Building footprints and heights © Microsoft, Community Data License Agreement – Permissive, Version 2.0";

/// A building, or a block of them, in a tile.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: Kind,
    pub roof: Roof,
    /// The survey allows a commercial profile on this individual building.
    pub commercial: bool,
    /// Fine roof details, derived from the tile tolerance on creation/read.
    /// The on-disk format needs no additional field.
    pub roof_details: bool,
    /// The pixel sizes, m, where it begins to fade and where it is gone.
    pub fade: [f32; 2],
    /// From 0 to 1, by `noise` of its place: how its albedo varies from
    /// its kind's, and which of its windows are lit (`noise::BUILDING_LOOK`).
    pub look: f32,
    /// Its foot under the middle of its outline, from the tile's origin, m.
    pub anchor: Vec3,
    /// From its foot to its eaves, and the roof's rise above them, m.
    pub height: f32,
    pub rise: f32,
    /// Its outline and courtyards, m east and north of the anchor in the
    /// plane tangent there.
    pub rings: Vec<Vec<[f32; 2]>>,
    /// The triangles of a flat roof, over the corners of `rings`.
    pub roof_triangles: Vec<u32>,
    /// Whether it is drawn with walls: not where it is no taller than the
    /// tile's tolerance, which a roof alone is within of it.
    pub walls: bool,
    /// What its walls and its roof are made of: indices into
    /// `look::WALLS` and `look::ROOFS`.
    pub wall: u8,
    pub roofing: u8,
    /// What the parent tile's block that it is merged in looks like.
    pub far: Option<Far>,
}

/// What a block looks like, as the parts merged in it know it: their
/// colours are the block's where the page swaps the block for them, and
/// become their own as they come nearer (render/shaders/landmark.wgsl,
/// `building_ease`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Far {
    pub kind: Kind,
    pub wall: u8,
    pub roofing: u8,
    pub look: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub id: TileId,
    pub children: Vec<Node>,
    pub origin: DVec3,
    /// How far its shapes may be from the buildings', m (`lod::tolerance`).
    pub tolerance: f32,
    /// What a lit window's luminance is times its kind's
    /// (`rules::WINDOW_LUMINANCE`) in this tile's block: README,
    /// "Buildings", "At night".
    pub window_scale: f32,
    pub parts: Vec<Part>,
    /// For each part, which of the parent tile's it is, where it is one
    /// (`encode` writes those as references).
    pub inherited: Vec<Option<u32>>,
    /// For each part not inherited, where its walls and roof come from.
    pub look_from: Vec<LookFrom>,
    /// What casts its shadows into the coarse shadow maps, not drawn: a
    /// level of blocks' buildings thicker than a house, merged as its
    /// blocks are (`lod::far`). Empty for a level of buildings.
    pub far: Vec<Part>,
}

/// Where a part's walls and roof come from (`look`): the rule, worked out
/// from the part as it is read, for a building the map says nothing of;
/// held in the tile, for one it says something of and for a block; or
/// the parent tile's part of the same building or block, with its look, so
/// that it is the same at every level it is drawn at. One that is merged
/// with others in a block of the parent's names that block (`Part::far`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookFrom {
    Rule(Option<u32>),
    Held(Option<u32>),
    Parent(u32),
}

fn varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn unzigzag(v: u64) -> i64 {
    (v >> 1) as i64 ^ -((v & 1) as i64)
}

/// Whether a ring turns the same way at every corner: its roof is a fan.
pub fn convex(ring: &[[f32; 2]]) -> bool {
    let n = ring.len();
    n >= 3
        && (0..n).all(|i| {
            let (p, q, r) = (ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
            (q[0] - p[0]) * (r[1] - q[1]) - (q[1] - p[1]) * (r[0] - q[0]) >= 0.0
        })
}

/// The triangles of a fan from a ring's first corner.
pub fn fan(n: usize) -> Vec<u32> {
    (1..n.saturating_sub(1) as u32).flat_map(|i| [0, i, i + 1]).collect()
}

/// The root of the tree: `buildings.json`. The tiles are made a block
/// at a time, each block a tile of `block_level` and everything under
/// it, in a directory of its own (`path`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Root {
    pub format: u32,
    /// Notices the page must show while it draws any of these.
    pub attribution: Vec<String>,
    /// Where the blocks' directories are served, from the site's root.
    pub dir: String,
    pub block_level: u8,
    pub root_level: u8,
    pub leaf_level: u8,
    /// The tiles of the root level.
    pub roots: Vec<Node>,
    /// Each block's window scale, its report's (`Tile::window_scale`):
    /// the block's level, x and y, and the scale. A landmark's lit
    /// windows take the scale of the block under it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub window_scales: Vec<([u32; 3], f32)>,
}

impl Root {
    /// The window scale of the block that holds a point, if the root
    /// has that block.
    pub fn window_scale_at(&self, lat: f64, lon: f64) -> Option<f32> {
        let id = TileId::containing(self.block_level, lat, lon);
        self.window_scales.iter().find(|(tile, _)| *tile == [id.level as u32, id.x, id.y]).map(|&(_, scale)| scale)
    }

    pub fn from_json(json: &str) -> Result<Root, String> {
        let root: Root = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if root.format != FORMAT {
            return Err(format!("buildings format {}, not {FORMAT}", root.format));
        }
        Ok(root)
    }

    /// Where a tile's file is served from the site's root.
    pub fn path(&self, id: TileId) -> String {
        format!("{}/{}", self.dir, path(self.block_level, id))
    }
}

/// A block's directory: `<level>_<x>_<y>` of the block's tile.
pub fn block_dir(block: TileId) -> String {
    format!("{}_{}_{}", block.level, block.x, block.y)
}

/// Where a tile's file is, under the set's directory: its block's
/// directory, then `<level>/<x>/<y>.bld`.
pub fn path(block_level: u8, id: TileId) -> String {
    format!("{}/{}", block_dir(id.ancestor(block_level)), id.file("bld"))
}

/// What the report says of a level.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LevelReport {
    pub level: u8,
    pub tolerance: f64,
    pub tiles: usize,
    pub parts: usize,
    /// Of those, the parent tile's, written as references to it.
    pub inherited: usize,
    pub triangles: u64,
    pub bytes: u64,
    pub largest: u64,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let b = self.bytes.get(self.at..self.at + N).ok_or("the file ends early")?;
        self.at += N;
        Ok(b.try_into().unwrap())
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take::<1>()?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take()?))
    }
    fn varint(&mut self) -> Result<u64, String> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.u8()?;
            v |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err("a number too long".into())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> [u8; 8] {
    let mut out = [0u8; 8];
    for (n, byte) in out.iter_mut().enumerate() {
        *byte = text.get(2 * n..2 * n + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0);
    }
    out
}

/// The angle of a ring's longest side, in 256ths of a turn: within 0.7
/// degrees of it, enough that walls square to it run nearly along an
/// axis.
fn longest(ring: &[[f32; 2]]) -> u8 {
    let n = ring.len();
    let (a, b) = (0..n)
        .map(|i| (ring[i], ring[(i + 1) % n]))
        .max_by(|(a, b), (c, d)| ((b[0] - a[0]).hypot(b[1] - a[1])).total_cmp(&(d[0] - c[0]).hypot(d[1] - c[1])))
        .unwrap_or(([0.0; 2], [1.0, 0.0]));
    let turn = ((b[1] - a[1]) as f64).atan2((b[0] - a[0]) as f64) / std::f64::consts::TAU;
    (turn.rem_euclid(1.0) * 256.0).round() as u32 as u8
}

/// A quarter turn in the steps of `turned`.
pub const TURNS: u32 = 32;

/// Which way what lies on a roof is laid out: along the building's longest
/// wall or square to it, in `TURNS` steps of a quarter turn from east.
/// Coarser than `longest`, so that a building's levels, whose corners
/// differ a little, nearly always agree.
pub fn turned(ring: &[[f32; 2]]) -> u32 {
    ((longest(ring) as f64 / 64.0).fract() * TURNS as f64).round() as u32 % TURNS
}

/// An angle of `longest`, radians.
fn angle(turn: u8) -> f64 {
    turn as f64 / 256.0 * std::f64::consts::TAU
}

/// The quantum of a tolerance: what corners are counted in, m.
pub fn quantum(tolerance: f32) -> f64 {
    tolerance as f64 / 4.0
}

/// A part as a tile of `tolerance` reads it, from what the file holds:
/// its triangles, fade, look and walls worked out.
#[allow(clippy::too_many_arguments)]
fn finish(kind: Kind, roof: Roof, anchor: Vec3, height: f32, rise: f32, rings: Vec<Vec<[f32; 2]>>, origin: DVec3, tolerance: f32, look: (u8, u8)) -> Part {
    let flat: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|c| [c[0] as f64, c[1] as f64]).collect()).collect();
    let roof_triangles = if rings.len() == 1 && convex(&rings[0]) { fan(rings[0].len()) } else { crate::shape::triangulate(&flat).unwrap_or_default() };
    let thickness = ((height + rise) as f64).min(crate::shape::area(&flat).sqrt()).max(0.5);
    Part {
        kind,
        roof,
        commercial: false,
        roof_details: tolerance <= crate::lod::tolerance(crate::lod::LEAF_LEVEL) as f32,
        fade: crate::lod::fade(thickness),
        look: crate::lod::look(origin + anchor.as_dvec3()),
        anchor,
        height,
        rise,
        rings,
        roof_triangles,
        walls: height + rise > tolerance,
        wall: look.0,
        roofing: look.1,
        far: None,
    }
}

/// A part of the parent tile as this tile has it: moved to this tile's
/// origin, its walls by this tile's tolerance.
pub fn inherit(part: &Part, parent_origin: DVec3, origin: DVec3, tolerance: f32) -> Part {
    let anchor = (parent_origin + part.anchor.as_dvec3() - origin).as_vec3();
    Part { anchor, walls: part.height + part.rise > tolerance, roof_details: tolerance <= crate::lod::tolerance(crate::lod::LEAF_LEVEL) as f32, far: None, ..part.clone() }
}

/// Writes `parts` as the file's columns, and gives back the commercial
/// tail: the one-based indices of the parts with commercial profiles.
fn write_parts(out: &mut Vec<u8>, parts: &[Part], inherited: &[Option<u32>], look_from: &[LookFrom], origin: DVec3, tolerance: f32) -> Vec<u8> {
    let q = quantum(tolerance);
    let [east, north, up] = crate::mesh::axes(origin);
    let mut cols: [Vec<u8>; 13] = Default::default();
    let mut last_same = 0i64;
    let (mut commercial, mut last_commercial) = (Vec::new(), 0);
    let (mut last_ref, mut last) = (0i64, [0i64; 3]);
    for (n, p) in parts.iter().enumerate() {
        let inherited = inherited.get(n).copied().flatten();
        cols[0].push(p.kind.code() | (p.roof.code() << 4) | if inherited.is_some() { 0x80 } else { 0 });
        if let Some(k) = inherited {
            varint(&mut cols[1], zigzag(k as i64 - last_ref));
            last_ref = k as i64;
            continue;
        }
        if p.commercial {
            varint(&mut commercial, (n + 1 - last_commercial) as u64);
            last_commercial = n + 1;
        }
        // The anchor in quanta and centimetres; the corners from where
        // it then is, so that a corner moves by one rounding only.
        let a = p.anchor.as_dvec3();
        let at = [(a.dot(east) / q).round() as i64, (a.dot(north) / q).round() as i64, (a.dot(up) * 100.0).round() as i64];
        let moved = east * (at[0] as f64 * q) + north * (at[1] as f64 * q) + up * (at[2] as f64 / 100.0) - a;
        let [be, bn, _] = crate::mesh::axes(origin + a);
        let shift = [moved.dot(be), moved.dot(bn)];
        for (k, col) in [2, 3, 4].into_iter().enumerate() {
            varint(&mut cols[col], zigzag(at[k] - last[k]));
        }
        last = at;
        let from = look_from.get(n).copied().unwrap_or(LookFrom::Held(None));
        let (code, named) = match from {
            LookFrom::Rule(k) => (if k.is_some() { 3 } else { 0 }, k),
            LookFrom::Held(k) => (if k.is_some() { 4 } else { 1 }, k),
            LookFrom::Parent(k) => (2, Some(k)),
        };
        cols[10].push(code);
        if let LookFrom::Held(_) = from {
            cols[11].extend([p.wall, p.roofing]);
        }
        if let Some(k) = named {
            varint(&mut cols[12], zigzag(k as i64 - last_same));
            last_same = k as i64;
        }
        varint(&mut cols[5], (p.height * 10.0).round().max(0.0) as u64);
        if p.roof != Roof::Flat {
            varint(&mut cols[5], (p.rise * 10.0).round().max(0.0) as u64);
        }
        // The corners in a frame turned to the building's longest
        // wall, its angle in 256ths of a turn: walls at right
        // angles to it then run along the axes.
        let turn = longest(&p.rings[0]);
        cols[9].push(turn);
        let (sin, cos) = angle(turn).sin_cos();
        let rings: Vec<Vec<[i64; 2]>> = p
            .rings
            .iter()
            .map(|ring| {
                ring.iter()
                    .map(|c| {
                        let (x, y) = (c[0] as f64 - shift[0], c[1] as f64 - shift[1]);
                        [((x * cos + y * sin) / q).round() as i64, ((-x * sin + y * cos) / q).round() as i64]
                    })
                    .collect()
            })
            .collect();
        // A parallelogram, a rectangle among them, as its first three
        // corners: the fourth is the first and third less the second.
        let parallel = rings.len() == 1 && rings[0].len() == 4 && (0..2).all(|k| rings[0][3][k] == rings[0][0][k] + rings[0][2][k] - rings[0][1][k]);
        if parallel {
            *cols[0].last_mut().expect("its flags") |= 0x40;
        }
        varint(&mut cols[6], rings.len() as u64);
        for ring in &rings {
            varint(&mut cols[6], ring.len() as u64);
            let mut prev = [0i64; 2];
            for c in &ring[..if parallel { 3 } else { ring.len() }] {
                varint(&mut cols[7], zigzag(c[0] - prev[0]));
                varint(&mut cols[8], zigzag(c[1] - prev[1]));
                prev = *c;
            }
        }
    }
    for col in cols {
        varint(out, col.len() as u64);
        out.extend(col);
    }
    commercial
}

/// Reads `count` parts' columns (`write_parts`), of a tile about
/// `origin` of `tolerance` whose parent is `parent`.
fn read_parts(r: &mut Reader, count: usize, origin: DVec3, tolerance: f32, parent: Option<&Tile>) -> Result<(Vec<Part>, Vec<Option<u32>>, Vec<LookFrom>), String> {
    let mut cols: Vec<Reader> = Vec::with_capacity(13);
    for _ in 0..13 {
        let n = r.varint()? as usize;
        let slice = r.bytes.get(r.at..r.at + n).ok_or("a column runs past the file")?;
        r.at += n;
        cols.push(Reader { bytes: slice, at: 0 });
    }
    let q = quantum(tolerance);
    let [east, north, up] = crate::mesh::axes(origin);
    let (mut last_ref, mut last, mut last_same) = (0i64, [0i64; 3], 0i64);
    let (mut parts, mut inherited, mut look_from) = (Vec::with_capacity(count), Vec::with_capacity(count), Vec::with_capacity(count));
    for _ in 0..count {
        let flags = cols[0].u8()?;
        let kind = Kind::from_code(flags & 15)?;
        let roof = Roof::from_code((flags >> 4) & 3)?;
        if flags & 0x80 != 0 {
            last_ref += unzigzag(cols[1].varint()?);
            let parent = parent.ok_or("a building of its parent's, and no parent")?;
            let part = parent.parts.get(last_ref as usize).ok_or("a building its parent does not have")?;
            parts.push(inherit(part, parent.origin, origin, tolerance));
            inherited.push(Some(last_ref as u32));
            look_from.push(LookFrom::Parent(last_ref as u32));
            continue;
        }
        for k in 0..3 {
            last[k] += unzigzag(cols[2 + k].varint()?);
        }
        let anchor = (east * (last[0] as f64 * q) + north * (last[1] as f64 * q) + up * (last[2] as f64 / 100.0)).as_vec3();
        let code = cols[10].u8()?;
        if (2..=4).contains(&code) {
            last_same += unzigzag(cols[12].varint()?);
        }
        let from = match code {
            0 => LookFrom::Rule(None),
            1 => LookFrom::Held(None),
            2 => LookFrom::Parent(last_same as u32),
            3 => LookFrom::Rule(Some(last_same as u32)),
            4 => LookFrom::Held(Some(last_same as u32)),
            n => return Err(format!("walls and a roof from {n}, which is nothing")),
        };
        let held = if let LookFrom::Held(_) = from { (cols[11].u8()?, cols[11].u8()?) } else { (0, 0) };
        if held.0 as usize >= crate::look::WALLS.len() || held.1 as usize >= crate::look::ROOFS.len() {
            return Err(format!("no such walls or roof as {held:?}"));
        }
        let height = cols[5].varint()? as f32 / 10.0;
        let rise = if roof != Roof::Flat { cols[5].varint()? as f32 / 10.0 } else { 0.0 };
        let turn = cols[9].u8()?;
        let (sin, cos) = angle(turn).sin_cos();
        let ring_count = cols[6].varint()? as usize;
        let mut rings: Vec<Vec<[f32; 2]>> = Vec::with_capacity(ring_count);
        let parallel = flags & 0x40 != 0;
        for _ in 0..ring_count {
            let n = cols[6].varint()? as usize;
            let mut prev = [0i64; 2];
            let mut at: Vec<[i64; 2]> = Vec::with_capacity(n);
            for _ in 0..if parallel { 3.min(n) } else { n } {
                prev = [prev[0] + unzigzag(cols[7].varint()?), prev[1] + unzigzag(cols[8].varint()?)];
                at.push(prev);
            }
            if parallel {
                if n != 4 || at.len() != 3 {
                    return Err("a parallelogram of other than four corners".into());
                }
                at.push([at[0][0] + at[2][0] - at[1][0], at[0][1] + at[2][1] - at[1][1]]);
            }
            rings.push(
                at.iter()
                    .map(|c| {
                        let (x, y) = (c[0] as f64 * q, c[1] as f64 * q);
                        [(x * cos - y * sin) as f32, (x * sin + y * cos) as f32]
                    })
                    .collect(),
            );
        }
        if rings.is_empty() || rings[0].len() < 3 {
            return Err("a building with no outline".to_string());
        }
        let mut part = finish(kind, roof, anchor, height, rise, rings, origin, tolerance, held);
        let theirs = |k: u32| parent.and_then(|p| p.parts.get(k as usize)).ok_or("the look of a part its parent does not have");
        if let LookFrom::Rule(_) = from {
            (part.wall, part.roofing) = crate::look::derived(&part, origin);
        }
        match from {
            LookFrom::Parent(k) => {
                let p = theirs(k)?;
                (part.wall, part.roofing, part.look) = (p.wall, p.roofing, p.look);
            }
            LookFrom::Rule(Some(k)) | LookFrom::Held(Some(k)) => {
                let p = theirs(k)?;
                part.far = Some(Far { kind: p.kind, wall: p.wall, roofing: p.roofing, look: p.look });
            }
            LookFrom::Rule(None) | LookFrom::Held(None) => {}
        }
        parts.push(part);
        inherited.push(None);
        look_from.push(from);
    }
    Ok((parts, inherited, look_from))
}

impl Tile {
    fn body(&self) -> Vec<u8> {
        let mut out = vec![self.children.len() as u8];
        for child in &self.children {
            let id = child.id();
            assert_eq!(id.ancestor(self.id.level), self.id, "a child of another tile");
            out.push(((id.x & 1) | (id.y & 1) << 1) as u8);
            for c in (child.centre() - self.origin).to_array() {
                out.extend((c as f32).to_le_bytes());
            }
            for (axis, half) in axes_of(id).iter().zip(child.half) {
                out.extend((axis.dot(DVec3::from_array(half)) as f32).to_le_bytes());
            }
            out.extend((child.fade as f32).to_le_bytes());
            out.extend(unhex(&child.digest));
            varint(&mut out, child.bytes);
            varint(&mut out, child.triangles);
        }
        out.extend(base_of(self.origin).to_le_bytes());
        out.extend(self.tolerance.to_le_bytes());
        out.extend(self.window_scale.to_le_bytes());
        out.extend((self.parts.len() as u32).to_le_bytes());
        let commercial = write_parts(&mut out, &self.parts, &self.inherited, &self.look_from, self.origin, self.tolerance);
        varint(&mut out, commercial.len() as u64);
        out.extend(commercial);
        out.extend((self.far.len() as u32).to_le_bytes());
        write_parts(&mut out, &self.far, &vec![None; self.far.len()], &vec![LookFrom::Held(None); self.far.len()], self.origin, self.tolerance);
        out
    }

    pub fn encode(&self) -> Vec<u8> {
        let body = self.body();
        let mut out = MAGIC.to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(miniz_oxide::deflate::compress_to_vec(&body, 9));
        out
    }

    /// A tile from its file; `parent` is the parent tile as read, which a
    /// tile with buildings of its parent's needs (the root level's have
    /// none).
    pub fn decode(bytes: &[u8], id: TileId, parent: Option<&Tile>) -> Result<Tile, String> {
        if bytes.len() < 8 || bytes[..4] != MAGIC {
            return Err("not a tile of buildings: it does not begin BLD6".into());
        }
        let length = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let body = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[8..], length).map_err(|e| format!("inflating: {e}"))?;
        if body.len() != length {
            return Err(format!("{} bytes inflated, {length} promised", body.len()));
        }
        let mut r = Reader { bytes: &body, at: 0 };
        let count = r.u8()?;
        let mut held = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let quarter = r.u8()? as u32;
            let child = TileId { level: id.level + 1, x: id.x * 2 + (quarter & 1), y: id.y * 2 + (quarter >> 1) };
            let offset = DVec3::new(r.f32()? as f64, r.f32()? as f64, r.f32()? as f64);
            let extents = [r.f32()? as f64, r.f32()? as f64, r.f32()? as f64];
            let fade = r.f32()? as f64;
            let digest = hex(&r.take::<8>()?);
            let (bytes, triangles) = (r.varint()?, r.varint()?);
            held.push((child, offset, extents, fade, digest, bytes, triangles));
        }
        let origin = origin_of(id, r.f32()?);
        let children = held
            .into_iter()
            .map(|(child, offset, extents, fade, digest, bytes, triangles)| {
                let axes = axes_of(child);
                Node {
                    tile: [child.level as u32, child.x, child.y],
                    centre: (origin + offset).to_array(),
                    half: [0, 1, 2].map(|n| (axes[n] * extents[n]).to_array()),
                    fade,
                    digest,
                    bytes,
                    triangles,
                }
            })
            .collect();
        let tolerance = r.f32()?;
        let window_scale = r.f32()?;
        let count = r.u32()? as usize;
        let (mut parts, inherited, look_from) = read_parts(&mut r, count, origin, tolerance, parent)?;
        let length = r.varint()? as usize;
        let tail = body.get(r.at..r.at + length).ok_or("the commercial tail runs past the file")?;
        r.at += length;
        let mut tail = Reader { bytes: tail, at: 0 };
        let mut position = 0u64;
        while tail.at < tail.bytes.len() {
            let delta = tail.varint()?;
            position = position.checked_add(delta).filter(|&i| delta > 0 && i <= count as u64)
                .ok_or("invalid commercial profile index")?;
            let n = position as usize - 1;
            if inherited[n].is_some() {
                return Err("commercial profile on an inherited part".into());
            }
            parts[n].commercial = true;
        }
        let count = r.u32()? as usize;
        let (far, _, _) = read_parts(&mut r, count, origin, tolerance, None)?;
        if r.at != body.len() {
            return Err(format!("{} bytes after the far casters", body.len() - r.at));
        }
        Ok(Tile { id, children, origin, tolerance, window_scale, parts, inherited, look_from, far })
    }

    /// The tile as `decode` would give it back: its parts rounded as the
    /// file rounds them. What the build measures and tests what the page
    /// draws with.
    pub fn as_read(&self, parent: Option<&Tile>) -> Result<Tile, String> {
        Tile::decode(&self.encode(), self.id, parent)
    }
}

/// A part as `lod` makes it, before the file rounds it.
#[allow(clippy::too_many_arguments)]
pub fn part(kind: Kind, roof: Roof, anchor: Vec3, height: f32, rise: f32, rings: Vec<Vec<[f32; 2]>>, origin: DVec3, tolerance: f32, look: (u8, u8)) -> Part {
    finish(kind, roof, anchor, height, rise, rings, origin, tolerance, look)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(parts: Vec<Part>, origin: DVec3) -> Tile {
        let n = parts.len();
        Tile { id: here(), children: Vec::new(), origin, tolerance: 0.4, window_scale: 0.8, parts, inherited: vec![None; n], look_from: vec![LookFrom::Held(None); n], far: Vec::new() }
    }

    /// The level-16 tile at 37.79 N, 122.4 W.
    fn here() -> TileId {
        TileId::containing(16, 37.79, -122.4)
    }

    #[test]
    fn a_tile_round_trips_within_its_quantum() {
        let origin = origin_of(here(), 0.0);
        let mut a = part(Kind::Commercial, Roof::Flat, Vec3::new(10.0, -20.5, 3.25), 40.0, 0.0, vec![vec![[-5.0, -3.0], [5.0, -3.0], [5.0, 3.0], [-5.0, 3.0]]], origin, 0.4, (14, 0));
        let l = part(Kind::House, Roof::Gabled, Vec3::new(-30.0, 12.0, -1.0), 5.0, 2.0, vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [5.0, 4.0], [0.0, 10.0]]], origin, 0.4, (0, 7));
        a.commercial = true;
        let t = tile(vec![a, l], origin);
        let back = Tile::decode(&t.encode(), t.id, None).unwrap();
        assert_eq!(back.parts.len(), 2);
        for (p, b) in t.parts.iter().zip(&back.parts) {
            assert!((p.anchor - b.anchor).length() < 0.08, "{:?} {:?}", p.anchor, b.anchor);
            for (rp, rb) in p.rings.iter().zip(&b.rings) {
                for (cp, cb) in rp.iter().zip(rb) {
                    // A corner's place: the anchor's and its own rounding
                    // together, within one quantum's half diagonal.
                    let pa = p.anchor + Vec3::new(cp[0], cp[1], 0.0);
                    let pb = b.anchor + Vec3::new(cb[0], cb[1], 0.0);
                    assert!(((pa - pb).truncate()).length() < 0.08 + 0.01, "{pa:?} {pb:?}");
                }
            }
            assert_eq!(p.roof_triangles.len(), b.roof_triangles.len());
            assert_eq!((p.kind, p.roof, p.walls, p.commercial), (b.kind, b.roof, b.walls, b.commercial));
        }
        // A child with its parent's first building, inherited.
        let mut child = tile(vec![back.parts[0].clone()], origin_of(here(), 30.0));
        child.parts[0] = inherit(&back.parts[0], origin, child.origin, 0.4);
        child.inherited = vec![Some(0)];
        let read = Tile::decode(&child.encode(), child.id, Some(&back)).unwrap();
        assert_eq!(read.parts[0], child.parts[0]);
        assert_eq!(path(16, TileId { level: 16, x: 5, y: 6 }), "16_5_6/16/5/6.bld");
        assert_eq!(unzigzag(zigzag(-12345)), -12345);
    }
}
