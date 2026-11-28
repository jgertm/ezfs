//! The buildings the page draws: a quadtree of tiles,
//! `<dir>/<level>/<x>/<y>.bld`, and its root, `buildings.json`, made
//! by `modeller buildings` from the buildings `lod` makes of each level.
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
//! Little-endian, `BLD1`, the length of the body once inflated as a
//! u32, then the body as raw DEFLATE:
//!
//! | Bytes | What |
//! |---|---|
//! | 1, 4, 4 | the tile: level, x, y |
//! | 1 | how many children |
//! | 125 each | a child, as a tile of bridges has it (`landmark::bridges`) |
//! | 24 | the origin, ECEF, 3 × f64 |
//! | 4 | how many buildings, u32 |
//! | each | a building (`Part`), below |
//!
//! A building: a byte of its kind (low four bits), roof (the next two)
//! and whether its roof's triangles follow (the next); `anchor` 3 × f32;
//! `height` and `rise` as u16 decimetres; `light` f32; how many rings
//! u8, and for each its count of corners and the corners, east and
//! north in units of the tile's quantum, each from the one before (the
//! first from the anchor): whole numbers as LEB128 varints, signed ones
//! zigzagged. A roof with one ring that turns the same way at every
//! corner is a fan from its first corner, and its triangles are not
//! written; any other's follow, as a count and its corners' numbers.
//!
//! The quantum, after the origin as f32, is an eighth of the level's
//! tolerance: what a corner may move by is well within what the level
//! allows. A building's fade and look are worked out from it when it is
//! read (`lod::fade`, `lod::look`), not written.

use glam::{DVec3, Vec3};
use landmark::bridges::Node;
use serde::{Deserialize, Serialize};
use terrain::TileId;

use crate::{Kind, Roof};

pub const MAGIC: [u8; 4] = *b"BLD1";
pub const FORMAT: u32 = 1;

/// What the page shows while it draws Microsoft's footprints or heights,
/// as their licence asks to be named.
pub const MICROSOFT: &str = "Building footprints and heights © Microsoft, Community Data License Agreement – Permissive, Version 2.0";

/// A building, or a block of them, in a tile.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: Kind,
    pub roof: Roof,
    /// The pixel sizes, m, where it begins to fade and where it is gone.
    pub fade: [f32; 2],
    /// From 0 to 1, by `noise` of its place: how its albedo varies from
    /// its kind's, and which of its windows are lit (`noise::BUILDING_LOOK`).
    pub look: f32,
    /// What its lit windows send out at night, lm.
    pub light: f32,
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub id: TileId,
    pub children: Vec<Node>,
    pub origin: DVec3,
    /// What corners are counted in, m.
    pub quantum: f32,
    pub parts: Vec<Part>,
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
}

impl Root {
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
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take()?))
    }
    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take()?))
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

impl Tile {
    fn body(&self) -> Vec<u8> {
        let mut out = vec![self.id.level];
        out.extend(self.id.x.to_le_bytes());
        out.extend(self.id.y.to_le_bytes());
        out.push(self.children.len() as u8);
        for child in &self.children {
            out.push(child.tile[0] as u8);
            out.extend(child.tile[1].to_le_bytes());
            out.extend(child.tile[2].to_le_bytes());
            for c in child.centre {
                out.extend(c.to_le_bytes());
            }
            for row in child.half {
                for c in row {
                    out.extend(c.to_le_bytes());
                }
            }
            out.extend((child.fade as f32).to_le_bytes());
            out.extend(unhex(&child.digest));
            out.extend((child.bytes as u32).to_le_bytes());
            out.extend((child.triangles as u32).to_le_bytes());
        }
        for c in self.origin.to_array() {
            out.extend(c.to_le_bytes());
        }
        out.extend(self.quantum.to_le_bytes());
        out.extend((self.parts.len() as u32).to_le_bytes());
        let q = self.quantum as f64;
        for p in &self.parts {
            let rings: Vec<Vec<[i64; 2]>> = p.rings.iter().map(|r| r.iter().map(|c| [(c[0] as f64 / q).round() as i64, (c[1] as f64 / q).round() as i64]).collect()).collect();
            let as_read: Vec<[f32; 2]> = rings[0].iter().map(|c| [(c[0] as f64 * q) as f32, (c[1] as f64 * q) as f32]).collect();
            let fanned = p.rings.len() == 1 && convex(&as_read);
            out.push(p.kind.code() | (p.roof.code() << 4) | if fanned { 0 } else { 0x40 });
            for v in [p.anchor.x, p.anchor.y, p.anchor.z] {
                out.extend(v.to_le_bytes());
            }
            out.extend(((p.height * 10.0).round().clamp(0.0, 65535.0) as u16).to_le_bytes());
            out.extend(((p.rise * 10.0).round().clamp(0.0, 65535.0) as u16).to_le_bytes());
            out.extend(p.light.to_le_bytes());
            out.push(rings.len() as u8);
            for ring in &rings {
                varint(&mut out, ring.len() as u64);
                let mut last = [0, 0];
                for c in ring {
                    varint(&mut out, zigzag(c[0] - last[0]));
                    varint(&mut out, zigzag(c[1] - last[1]));
                    last = *c;
                }
            }
            if !fanned {
                varint(&mut out, p.roof_triangles.len() as u64 / 3);
                for &i in &p.roof_triangles {
                    varint(&mut out, i as u64);
                }
            }
        }
        out
    }

    pub fn encode(&self) -> Vec<u8> {
        let body = self.body();
        let mut out = MAGIC.to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(miniz_oxide::deflate::compress_to_vec(&body, 9));
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Tile, String> {
        if bytes.len() < 8 || bytes[..4] != MAGIC {
            return Err("not a tile of buildings: it does not begin BLD1".into());
        }
        let length = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let body = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[8..], length).map_err(|e| format!("inflating: {e}"))?;
        if body.len() != length {
            return Err(format!("{} bytes inflated, {length} promised", body.len()));
        }
        let mut r = Reader { bytes: &body, at: 0 };
        let id = TileId { level: r.u8()?, x: r.u32()?, y: r.u32()? };
        let children = (0..r.u8()?)
            .map(|_| {
                let tile = [r.u8()? as u32, r.u32()?, r.u32()?];
                let centre = [r.f64()?, r.f64()?, r.f64()?];
                let mut half = [[0.0; 3]; 3];
                for row in &mut half {
                    for c in row.iter_mut() {
                        *c = r.f64()?;
                    }
                }
                let fade = r.f32()? as f64;
                let digest = hex(&r.take::<8>()?);
                Ok(Node { tile, centre, half, fade, digest, bytes: r.u32()? as u64, triangles: r.u32()? as u64 })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let origin = DVec3::new(r.f64()?, r.f64()?, r.f64()?);
        let quantum = r.f32()?;
        let q = quantum as f64;
        let parts = (0..r.u32()?)
            .map(|_| {
                let flags = r.u8()?;
                let kind = Kind::from_code(flags & 15)?;
                let roof = Roof::from_code((flags >> 4) & 3)?;
                let anchor = Vec3::new(r.f32()?, r.f32()?, r.f32()?);
                let height = r.u16()? as f32 / 10.0;
                let rise = r.u16()? as f32 / 10.0;
                let light = r.f32()?;
                let rings = (0..r.u8()?)
                    .map(|_| {
                        let mut last = [0i64, 0i64];
                        (0..r.varint()?)
                            .map(|_| {
                                last = [last[0] + unzigzag(r.varint()?), last[1] + unzigzag(r.varint()?)];
                                Ok([(last[0] as f64 * q) as f32, (last[1] as f64 * q) as f32])
                            })
                            .collect::<Result<Vec<_>, String>>()
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                if rings.is_empty() || rings[0].len() < 3 {
                    return Err("a building with no outline".to_string());
                }
                let corners: usize = rings.iter().map(|r| r.len()).sum();
                let roof_triangles = if flags & 0x40 == 0 {
                    fan(rings[0].len())
                } else {
                    let n = r.varint()? as usize * 3;
                    (0..n).map(|_| Ok(r.varint()? as u32)).collect::<Result<Vec<_>, String>>()?
                };
                if roof_triangles.iter().any(|&i| i as usize >= corners) {
                    return Err("a roof over corners it does not have".to_string());
                }
                let flat: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|c| [c[0] as f64, c[1] as f64]).collect()).collect();
                let thickness = ((height + rise) as f64).min(crate::shape::area(&flat).sqrt()).max(0.5);
                Ok(Part { kind, roof, fade: crate::lod::fade(thickness), look: crate::lod::look(origin + anchor.as_dvec3()), light, anchor, height, rise, rings, roof_triangles })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Tile { id, children, origin, quantum, parts })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_round_trips() {
        let origin = DVec3::new(-2.7e6, -4.3e6, 3.9e6);
        let mut part = Part {
            kind: Kind::Commercial,
            roof: Roof::Flat,
            fade: [0.0; 2],
            look: 0.0,
            light: 1500.0,
            anchor: Vec3::new(10.0, -20.5, 3.25),
            height: 40.0,
            rise: 0.0,
            rings: vec![vec![[-5.0, -3.0], [5.0, -3.0], [5.0, 3.0], [-5.0, 3.0]]],
            roof_triangles: fan(4),
        };
        part.fade = crate::lod::fade(40.0f64.min(60f64.sqrt()));
        part.look = crate::lod::look(origin + part.anchor.as_dvec3());
        let mut l = part.clone();
        l.rings = vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [5.0, 4.0], [0.0, 10.0]]];
        l.roof_triangles = crate::shape::triangulate(&[l.rings[0].iter().map(|c| [c[0] as f64, c[1] as f64]).collect()]).unwrap();
        let flat: Vec<Vec<[f64; 2]>> = l.rings.iter().map(|r| r.iter().map(|c| [c[0] as f64, c[1] as f64]).collect()).collect();
        l.fade = crate::lod::fade(40.0f64.min(crate::shape::area(&flat).sqrt()));
        let tile = Tile { id: TileId { level: 14, x: 5, y: 6 }, children: Vec::new(), origin, quantum: 0.05, parts: vec![part, l] };
        let back = Tile::decode(&tile.encode()).unwrap();
        assert_eq!(back, tile);
        assert_eq!(path(14, tile.id), "14_5_6/14/5/6.bld");
        assert_eq!(path(10, TileId { level: 14, x: 5 * 16 + 3, y: 6 * 16 }), "10_5_6/14/83/96.bld");
        assert_eq!(unzigzag(zigzag(-12345)), -12345);
    }
}
