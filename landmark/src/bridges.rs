//! Every bridge of the map as the page draws them: a quadtree of tiles,
//! `<dir>/<level>/<x>/<y>.brg`, and its root, `bridges.json`, written
//! by `modeller spans` from the decks `crate::viaduct` makes.
//!
//! # Why a tree, and not a landmark each
//!
//! The Dumbarton Bridge is one landmark with its own levels of detail
//! (`crate::index`). Sixteen thousand decks as sixteen thousand landmarks
//! would be as many entries in a list the page reads first, as many
//! files at every level, and as many draws. Here decks are filed by
//! their middles into tiles of the terrain's quadtree, from level
//! `ROOT_LEVEL` (80 km) to `LEAF_LEVEL` (1.2 km); a tile holds every
//! deck filed under it, at the tolerance of its level (`tolerance`): the
//! leaves at 0.1 m, the roots at 409.6 m. A
//! tile is drawn where its tolerance is no more than a pixel at the
//! nearest point of its box (`crate::index::FLAT_ENOUGH`), and where it
//! is not, its children are, as terrain tiles are chosen; the page draws
//! every tile chosen in one draw (`render::bridges`).
//!
//! The roots are coarse so that a far tile holds only what can be seen
//! from it. A tile leaves out each part no thicker than
//! `crate::index::left_out` of its tolerance, which is less than
//! `crate::index::GONE` of a pixel where the tile is drawn. Finer roots
//! put thousands of far decks, each a small part of a pixel, into the
//! picture.
//!
//! A deck longer than `PIECE` is cut into pieces, each filed by its own
//! middle, so that a long viaduct is not all drawn at the detail its
//! nearest part needs.
//!
//! # Seen as far as its road
//!
//! A deck is faded out where the road it carries is (`road::rules::
//! fade`): a street's bridge does not stand alone in the haze after the
//! street has gone. Each deck (`Part`) carries the pixel sizes its fading
//! begins and ends at, and a tile holds only the decks that can still be
//! seen where it is drawn: those whose fading ends at a pixel larger
//! than its tolerance. A node's `fade` is the largest of everything
//! under it, so that a tile too far for any of it is not looked into.
//!
//! # Boxes and digests
//!
//! Each node, in the root and in the tile above it, has the box of
//! everything under it at the finest level, in the axes east, north and
//! up at the tile's middle, the digest of its file and its size: the
//! tree is a Merkle tree, as the terrain's index is, and every file is
//! asked for as `<path>?v=<digest>` and kept for good.
//!
//! # The file
//!
//! Little-endian, `BRG1`, the length of the body once inflated as a
//! u32, then the body as raw DEFLATE:
//!
//! | Bytes | What |
//! |---|---|
//! | 1, 4, 4 | the tile: level, x, y |
//! | 1 | how many children |
//! | 125 each | a child: level u8, x u32, y u32; `centre` 3 × f64; `half` 9 × f64 in rows; `fade` f32; digest 8 bytes; bytes and triangles u32 each |
//! | 4 | how many parts, u32 |
//! | 36 each | a part: the deck's id i64; `fade` 2 × f32; its lines' first and count, u16 each; its sweeps' first and count, u32 each; its piece, from and to, f32 each |
//! | rest | a landmark mesh's body (`crate::mesh`): every part's sweeps, in order, about the tile's origin |

use glam::DVec3;
use serde::{Deserialize, Serialize};
use terrain::TileId;

use crate::mesh::Model;

pub const MAGIC: [u8; 4] = *b"BRG1";
pub const FORMAT: u32 = 1;

/// The coarsest and finest levels of the tree.
pub const ROOT_LEVEL: u8 = 8;
pub const LEAF_LEVEL: u8 = 14;

/// The longest piece of a deck, m.
pub const PIECE: f64 = 600.0;

/// How far a tile's shapes may be from the finest, m: 0.1 m at the
/// leaves, four times that each level up.
pub fn tolerance(level: u8) -> f64 {
    0.1 * 4f64.powi((LEAF_LEVEL - level.min(LEAF_LEVEL)) as i32)
}

/// A tile as its parent, or the root, lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// Level, x, y.
    pub tile: [u32; 3],
    /// A box that holds everything under it at the finest level: its
    /// middle, ECEF, m, and three vectors at right angles from the
    /// middle to the middles of three of its faces.
    pub centre: [f64; 3],
    pub half: [[f64; 3]; 3],
    /// The largest pixel, m, at which anything under it is still drawn.
    pub fade: f64,
    pub digest: String,
    pub bytes: u64,
    pub triangles: u64,
}

impl Node {
    pub fn id(&self) -> TileId {
        TileId { level: self.tile[0] as u8, x: self.tile[1], y: self.tile[2] }
    }

    pub fn centre(&self) -> DVec3 {
        DVec3::from_array(self.centre)
    }

    pub fn radius(&self) -> f64 {
        self.half.iter().map(|h| DVec3::from_array(*h).length_squared()).sum::<f64>().sqrt()
    }

    /// How far a point is from the box, m: 0 inside it.
    pub fn distance(&self, point: DVec3) -> f64 {
        let from_centre = point - self.centre();
        self.half
            .iter()
            .map(|&half| {
                let half = DVec3::from_array(half);
                let length = half.length().max(1e-9);
                (from_centre.dot(half / length).abs() - length).max(0.0)
            })
            .fold(0.0, |sum: f64, d| sum + d * d)
            .sqrt()
    }

    /// Where the tile's file is served, under the set's directory.
    pub fn path(&self, dir: &str) -> String {
        format!("{dir}/{}", self.id().file("brg"))
    }
}

/// The root of the tree: `bridges.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Root {
    pub format: u32,
    /// Notices the page must show while it draws any of these.
    pub attribution: Vec<String>,
    /// Where the tiles are served, from the site's root.
    pub dir: String,
    pub root_level: u8,
    pub leaf_level: u8,
    /// The tiles of the root level.
    pub roots: Vec<Node>,
}

impl Root {
    pub fn from_json(json: &str) -> Result<Root, String> {
        let root: Root = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if root.format != FORMAT {
            return Err(format!("bridges format {}, not {FORMAT}", root.format));
        }
        Ok(root)
    }
}

/// A deck, or a piece of one, in a tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// The deck's id: its first way's in the map.
    pub id: i64,
    /// The pixel sizes, m, where it begins to fade and where it is gone.
    pub fade: [f32; 2],
    /// Its lines among the model's: the first and how many.
    pub lines: [u16; 2],
    /// Its sweeps among the model's: the first and how many.
    pub sweeps: [u32; 2],
    /// The stations of the deck the piece is, m.
    pub piece: [f32; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub id: TileId,
    pub children: Vec<Node>,
    pub parts: Vec<Part>,
    pub model: Model,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let bytes = self.bytes.get(self.at..self.at + N).ok_or("the file ends early")?;
        self.at += N;
        Ok(bytes.try_into().unwrap())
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
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take()?))
    }
    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take()?))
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
        out.extend((self.parts.len() as u32).to_le_bytes());
        for part in &self.parts {
            out.extend(part.id.to_le_bytes());
            out.extend(part.fade[0].to_le_bytes());
            out.extend(part.fade[1].to_le_bytes());
            out.extend(part.lines[0].to_le_bytes());
            out.extend(part.lines[1].to_le_bytes());
            out.extend(part.sweeps[0].to_le_bytes());
            out.extend(part.sweeps[1].to_le_bytes());
            out.extend(part.piece[0].to_le_bytes());
            out.extend(part.piece[1].to_le_bytes());
        }
        out.extend(self.model.body());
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
            return Err("not a tile of bridges: it does not begin BRG1".into());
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
        let parts = (0..r.u32()?)
            .map(|_| {
                Ok(Part {
                    id: r.i64()?,
                    fade: [r.f32()?, r.f32()?],
                    lines: [r.u16()?, r.u16()?],
                    sweeps: [r.u32()?, r.u32()?],
                    piece: [r.f32()?, r.f32()?],
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let model = Model::from_body(&body[r.at..])?;
        for part in &parts {
            if part.sweeps[0] as usize + part.sweeps[1] as usize > model.sweeps.len() || part.lines[0] as usize + part.lines[1] as usize > model.lines.len() {
                return Err(format!("part of deck {} names sweeps or lines the tile does not have", part.id));
            }
        }
        Ok(Tile { id, children, parts, model })
    }
}

/// One tile's model from the models of its parts, each about its own
/// origin: their templates shared where they are the same, their
/// sweeps moved to `origin`, their lines one after another. Each part
/// comes with its id, fade and piece; what is returned says where its
/// sweeps and lines are.
pub fn assemble(origin: DVec3, tolerance: f32, parts: &[(i64, [f32; 2], [f32; 2], &Model)]) -> (Model, Vec<Part>) {
    use std::collections::HashMap;
    let mut model = Model { origin, tolerance, lines: Vec::new(), templates: Vec::new(), sweeps: Vec::new() };
    let mut known: HashMap<String, u16> = HashMap::new();
    let mut out = Vec::new();
    for &(id, fade, piece, part) in parts {
        let shift = (part.origin - origin).as_vec3();
        let ids: Vec<u16> = part
            .templates
            .iter()
            .map(|t| {
                *known.entry(format!("{t:?}")).or_insert_with(|| {
                    model.templates.push(t.clone());
                    (model.templates.len() - 1) as u16
                })
            })
            .collect();
        let (lines, sweeps) = (model.lines.len(), model.sweeps.len());
        model.lines.extend(part.lines.iter().copied());
        for sweep in &part.sweeps {
            let mut sweep = sweep.clone();
            sweep.template = ids[sweep.template as usize];
            for ring in &mut sweep.rings {
                ring.anchor += shift;
            }
            model.sweeps.push(sweep);
        }
        out.push(Part {
            id,
            fade,
            lines: [lines as u16, (model.lines.len() - lines) as u16],
            sweeps: [sweeps as u32, (model.sweeps.len() - sweeps) as u32],
            piece,
        });
    }
    (model, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_have_their_tolerances() {
        assert_eq!(tolerance(LEAF_LEVEL), 0.1);
        assert!((tolerance(10) - 25.6).abs() < 1e-9);
        assert!((tolerance(ROOT_LEVEL) - 409.6).abs() < 1e-9);
    }

    #[test]
    fn a_tile_round_trips() {
        let model = Model { origin: DVec3::new(-2.7e6, -4.3e6, 3.9e6), tolerance: 0.4, lines: Vec::new(), templates: Vec::new(), sweeps: Vec::new() };
        let child = Node { tile: [14, 2, 3], centre: [1.0, 2.0, 3.0], half: [[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 3.0]], fade: 19.0, digest: "0123456789abcdef".into(), bytes: 1000, triangles: 42 };
        let tile = Tile {
            id: TileId { level: 13, x: 1, y: 1 },
            children: vec![child.clone()],
            parts: vec![Part { id: 7, fade: [9.5, 19.0], lines: [0, 0], sweeps: [0, 0], piece: [0.0, 30.0] }],
            model,
        };
        let back = Tile::decode(&tile.encode()).unwrap();
        assert_eq!(back, tile);
        assert!((child.distance(DVec3::new(1.0, 2.0, 10.0)) - 4.0).abs() < 1e-9);
        assert_eq!(child.path("assets/bridges/bay_area"), "assets/bridges/bay_area/14/2/3.brg");
    }
}
