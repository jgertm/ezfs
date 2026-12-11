//! The levels of an airport's pavement as meshes, as the page reads
//! them: `<name>.<level>.pav`. `landmark_paving` makes them; this is the
//! file alone, so that what reads it links nothing that makes it.
//!
//! # The file
//!
//! Little-endian: `PAV2`, the length of the body once inflated, u32,
//! then the body as raw DEFLATE (RFC 1951):
//!
//! | Bytes | What |
//! |---|---|
//! | 4 | `tolerance`, f32, m |
//! | 4 | `error`, f32: how far above the finest ground the level lies at most, m |
//! | 4 | the number of chunks, u32 |
//! | | for each chunk: |
//! | 12 | the finest terrain tile it is cut from: level, x, y, u32 each |
//! | 4 | `block`, u32: which `BLOCK` by `BLOCK` square of the tile's cells, `x + y * BLOCKS` from its south-west |
//! | 24 | `origin`, ECEF, 3 × f64 |
//! | 4 | `radius`, f32: of a sphere about the origin holding every vertex |
//! | 12 | the numbers of vertices and indices, and the first index of the paint, u32 each |
//! | 48 each | vertices: `Vertex::BYTES` |
//! | 4 each | indices, u32 |
//!
//! A vertex, as the page's vertex buffer has it: its position relative
//! to the origin, 3 × f32; where it is in the chunk's tile, east and
//! north, 0 to 256, 2 × f32 (the tile of roads' lattice, `road::grid`);
//! the ground's normal, 3 × i8 / 127 and a byte unused; `push`, the
//! direction of its push in ECEF, 3 × i8 / 63.5 and a byte unused;
//! `slopes`, 4 × i8 / 63.5; the four distances, 4 × f16; and `kind`,
//! `fade`, `cap` and whether the pavement is inside either pair of
//! lines rather than both (at a corner where the outline turns in,
//! 1 or 0), 4 × f16.

use glam::DVec3;
use terrain::TileId;

#[path = "paving_far_file.rs"]
pub mod far;

pub const MAGIC: [u8; 4] = *b"PAV2";

/// The side of a chunk, in cells of its tile: a tile of 256 is cut into
/// `BLOCKS` by `BLOCKS` chunks, each chosen its level by its own distance
/// and culled by its own sphere. A whole tile: at San Francisco, whose
/// finest tiles are 1.2 km across, blocks of 64 cells drew 499,510
/// triangles from the 28R final where tiles draw 584,236, but each
/// block is a draw, and they took 49 draws more, scenes far from any
/// airport over the gallery's budget of draws.
pub const BLOCK: u32 = 256;
pub const BLOCKS: u32 = 256 / BLOCK;

/// A distance written where there is no line near: as far as matters.
pub const FAR: f32 = 4096.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub grid: [f32; 2],
    pub normal: [f32; 3],
    pub push: [f32; 3],
    pub slopes: [f32; 4],
    pub edges: [f32; 4],
    pub kind: u8,
    pub fade: f32,
    pub cap: f32,
    /// Whether the pavement is where it is inside either pair of lines,
    /// not both: at a corner where the outline turns in.
    pub union: bool,
}

impl Vertex {
    pub const BYTES: usize = 48;

    /// Appends the vertex as the file and the page's vertex buffer hold it.
    pub fn write(&self, out: &mut Vec<u8>) {
        for v in self.position.iter().chain(&self.grid) {
            out.extend(v.to_le_bytes());
        }
        let byte = |v: f32, scale: f32| ((v * scale).round().clamp(-127.0, 127.0) as i8) as u8;
        out.extend(self.normal.map(|v| byte(v, 127.0)));
        out.push(0);
        out.extend(self.push.map(|v| byte(v, 63.5)));
        out.push(0);
        out.extend(self.slopes.map(|v| byte(v, 63.5)));
        for v in self.edges.iter().chain(&[self.kind as f32, self.fade, self.cap, if self.union { 1.0 } else { 0.0 }]) {
            out.extend(f16_bits(*v).to_le_bytes());
        }
    }

    fn read(b: &[u8]) -> Vertex {
        let f = |n: usize| f32::from_le_bytes(b[4 * n..4 * n + 4].try_into().unwrap());
        let i8s = |at: usize, scale: f32| -> [f32; 4] { std::array::from_fn(|k| b[at + k] as i8 as f32 / scale) };
        let h = |n: usize| f16_value(u16::from_le_bytes(b[32 + 2 * n..34 + 2 * n].try_into().unwrap()));
        let (normal, push, slopes) = (i8s(20, 127.0), i8s(24, 63.5), i8s(28, 63.5));
        Vertex {
            position: [f(0), f(1), f(2)],
            grid: [f(3), f(4)],
            normal: [normal[0], normal[1], normal[2]],
            push: [push[0], push[1], push[2]],
            slopes,
            edges: [h(0), h(1), h(2), h(3)],
            kind: h(4) as u8,
            fade: h(5),
            cap: h(6),
            union: h(7) > 0.5,
        }
    }

    /// What a vertex holds once written and read back.
    pub fn rounded(&self) -> Vertex {
        let mut out = Vec::new();
        self.write(&mut out);
        Vertex::read(&out)
    }
}

/// An IEEE 754 half: what the page's vertex buffer holds. Rounded to
/// nearest, overflowing to the largest finite half.
pub fn f16_bits(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let a = v.abs();
    if a.is_nan() {
        return 0x7e00;
    }
    if a >= 65504.0 {
        return sign | 0x7bff;
    }
    if a < 6.103_515_6e-5 {
        // Subnormal: in units of 2^-24.
        return sign | (a * 16_777_216.0).round() as u16;
    }
    let exponent = ((a.to_bits() >> 23) & 0xff) as i32 - 127;
    let mantissa = a / 2f32.powi(exponent) - 1.0;
    let m = (mantissa * 1024.0).round() as u32;
    let (exponent, m) = if m == 1024 { (exponent + 1, 0) } else { (exponent, m) };
    if exponent > 15 {
        return sign | 0x7bff;
    }
    sign | (((exponent + 15) as u16) << 10) | m as u16
}

pub fn f16_value(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = ((h >> 10) & 0x1f) as i32;
    let m = (h & 0x3ff) as f32;
    sign * match exponent {
        0 => m / 16_777_216.0,
        31 => f32::INFINITY,
        e => (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}

/// The pavement and paint within one tile of the finest terrain.
#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub tile: TileId,
    /// Which block of the tile: `BLOCK`.
    pub block: u32,
    pub origin: DVec3,
    pub radius: f64,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// The first index of the paint: pavement before, paint after.
    pub paint: u32,
}

impl Chunk {
    /// The vertices as the page's vertex buffer holds them.
    pub fn vertex_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.vertices.len() * Vertex::BYTES);
        for v in &self.vertices {
            v.write(&mut out);
        }
        out
    }
}

/// One level of an airport's pavement.
#[derive(Clone, Debug, PartialEq)]
pub struct Paving {
    pub tolerance: f64,
    /// How far above the finest ground it lies at most, m.
    pub error: f64,
    pub chunks: Vec<Chunk>,
}

impl Paving {
    pub fn triangles(&self) -> usize {
        self.chunks.iter().map(|c| c.indices.len() / 3).sum()
    }

    fn body(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend((self.tolerance as f32).to_le_bytes());
        out.extend((self.error as f32).to_le_bytes());
        out.extend((self.chunks.len() as u32).to_le_bytes());
        for chunk in &self.chunks {
            for v in [chunk.tile.level as u32, chunk.tile.x, chunk.tile.y, chunk.block] {
                out.extend(v.to_le_bytes());
            }
            for v in chunk.origin.to_array() {
                out.extend(v.to_le_bytes());
            }
            out.extend((chunk.radius as f32).to_le_bytes());
            for v in [chunk.vertices.len() as u32, chunk.indices.len() as u32, chunk.paint] {
                out.extend(v.to_le_bytes());
            }
            out.extend(chunk.vertex_bytes());
            for i in &chunk.indices {
                out.extend(i.to_le_bytes());
            }
        }
        out
    }

    pub fn inflated_size(&self) -> usize {
        self.body().len()
    }

    pub fn encode(&self) -> Vec<u8> {
        let body = self.body();
        let mut out = MAGIC.to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(miniz_oxide::deflate::compress_to_vec(&body, 9));
        out
    }

    /// How many chunks a file holds, from the start of its body alone:
    /// the page draws each chunk in view with a draw of its own.
    pub fn chunks(bytes: &[u8]) -> Result<u32, String> {
        if bytes.len() < 8 || bytes[..4] != MAGIC {
            return Err("not a PAV2 file".into());
        }
        // The tolerance, the error and the count: 12 bytes.
        let head = match miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[8..], 12) {
            Ok(head) => head,
            Err(e) if e.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => e.output,
            Err(e) => return Err(format!("inflating: {e}")),
        };
        let count = head.get(8..12).ok_or("the file ends early")?;
        Ok(u32::from_le_bytes(count.try_into().unwrap()))
    }

    pub fn decode(bytes: &[u8]) -> Result<Paving, String> {
        if bytes.len() < 8 || bytes[..4] != MAGIC {
            return Err("not a PAV2 file".into());
        }
        let length = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        let body = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[8..], length).map_err(|e| format!("inflating: {e}"))?;
        let mut at = 0usize;
        let mut take = |n: usize| -> Result<&[u8], String> {
            let slice = body.get(at..at + n).ok_or("the file ends early")?;
            at += n;
            Ok(slice)
        };
        let u32_ = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let f32_ = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap());
        let tolerance = f32_(take(4)?) as f64;
        let error = f32_(take(4)?) as f64;
        let count = u32_(take(4)?);
        let mut chunks = Vec::new();
        for _ in 0..count {
            let (level, x, y, block) = (u32_(take(4)?), u32_(take(4)?), u32_(take(4)?), u32_(take(4)?));
            let origin = DVec3::new(
                f64::from_le_bytes(take(8)?.try_into().unwrap()),
                f64::from_le_bytes(take(8)?.try_into().unwrap()),
                f64::from_le_bytes(take(8)?.try_into().unwrap()),
            );
            let radius = f32_(take(4)?) as f64;
            let (vertices, indices, paint) = (u32_(take(4)?) as usize, u32_(take(4)?) as usize, u32_(take(4)?));
            let raw = take(vertices * Vertex::BYTES)?;
            let vertices: Vec<Vertex> = raw.chunks_exact(Vertex::BYTES).map(Vertex::read).collect();
            let raw = take(indices * 4)?;
            let indices: Vec<u32> = raw.chunks_exact(4).map(u32_).collect();
            if indices.iter().any(|&i| i as usize >= vertices.len()) || paint as usize > indices.len() {
                return Err("an index past the vertices".into());
            }
            chunks.push(Chunk { tile: TileId { level: level as u8, x, y }, block, origin, radius, vertices, indices, paint });
        }
        Ok(Paving { tolerance, error, chunks })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_are_ieee_halves() {
        for v in [0.0f32, 1.0, -2.5, 0.152, 4096.0, 65504.0, 6.0e-5, 1.0e-7, 0.333_333] {
            let back = f16_value(f16_bits(v));
            assert!((back - v).abs() <= v.abs() / 1024.0 + 6.0e-8, "{v} came back as {back}");
        }
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(-2.0), 0xc000);
        assert_eq!(f16_value(0x7bff), 65504.0);
    }

    #[test]
    fn a_level_comes_back_from_its_file_as_written() {
        let vertex = Vertex {
            position: [1.5, -2.25, 0.125],
            grid: [12.5, 200.25],
            normal: [0.0, 0.0, 1.0],
            push: [0.5, -0.5, 0.0],
            slopes: [-1.0, 0.0, 1.0, 0.0],
            edges: [0.0, 4096.0, 0.152, 4096.0],
            // Yellow paint (`pavement::kind`).
            kind: 3,
            fade: 1.6,
            cap: 4096.0,
            union: true,
        };
        let paving = Paving {
            tolerance: 0.5,
            error: 0.0,
            chunks: vec![Chunk {
                tile: TileId { level: 13, x: 2634, y: 5800 },
                block: 5,
                origin: DVec3::new(-2694804.25, -4293378.5, 3858140.125),
                radius: 1234.5,
                vertices: vec![vertex.rounded(); 3],
                indices: vec![0, 1, 2],
                paint: 0,
            }],
        };
        let back = Paving::decode(&paving.encode()).unwrap();
        assert_eq!(back, paving);
        assert_eq!(back.chunks[0].vertices[0].kind, 3);
        assert!(Paving::decode(b"LMK1....").is_err());
        assert_eq!(Paving::chunks(&paving.encode()), Ok(1));
        let two = Paving { chunks: vec![paving.chunks[0].clone(); 2], ..paving };
        assert_eq!(Paving::chunks(&two.encode()), Ok(2));
        assert!(Paving::chunks(b"LMK1....").is_err());
    }
}
