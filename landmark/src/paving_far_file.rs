//! An airport's far field of pavement as the page reads it:
//! `<airport>.far`. `landmark_paving::far_field` makes it.
//!
//! # The file
//!
//! `<airport>.far`: `MAGIC`; the airport's plan (`landmark::plan::Plan`):
//! its origin, east, north and up, ECEF, twelve f64; the grid's south-west
//! corner, plan metres east and north, two f64; its texel, m, f64; its
//! width and height in texels and how many levels, three u32; then,
//! deflated, each level's
//! texels row by row from the south, four bytes each: paved, light,
//! white, yellow, each a share of the texel from 0 to 255; `light` is the
//! paved share times how light it is, of `pavement::Tone::MOST`. The width
//! and height are multiples of `ALIGN`, so that each level is half the
//! one before a side exactly, as WebGPU sizes a texture's levels, its
//! texels the means of the four under them, down to texels `ALIGN`
//! times the first's. All little-endian.

use crate::plan::Plan;

/// The file's first eight bytes.
pub const MAGIC: &[u8; 8] = b"PAVFAR03";

/// The header's bytes, before the deflated texels.
const HEADER: usize = 8 + 15 * 8 + 3 * 4;

/// A far field: its grid, and its levels' texels.
#[derive(Clone, Debug, PartialEq)]
pub struct FarField {
    /// The plan the grid is laid on: the pavement's.
    pub plan: Plan,
    pub west: f64,
    pub south: f64,
    pub texel: f64,
    pub width: u32,
    pub height: u32,
    /// Each level's texels, row by row from the south: paved, light,
    /// white, yellow.
    pub levels: Vec<Vec<[u8; 4]>>,
}

impl FarField {
    /// The paved area, m², and the white and yellow paint's, of the
    /// finest level: its shares times a texel's area.
    pub fn areas(&self) -> [f64; 4] {
        let texel = self.texel * self.texel;
        let mut out = [0.0; 4];
        for t in &self.levels[0] {
            for c in 0..4 {
                out[c] += t[c] as f64 / 255.0 * texel;
            }
        }
        out
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::new();
        for level in &self.levels {
            for t in level {
                body.extend_from_slice(t);
            }
        }
        let mut out = MAGIC.to_vec();
        for v in self.plan.origin.iter().chain(&self.plan.east).chain(&self.plan.north).chain(&self.plan.up) {
            out.extend(v.to_le_bytes());
        }
        out.extend(self.west.to_le_bytes());
        out.extend(self.south.to_le_bytes());
        out.extend(self.texel.to_le_bytes());
        out.extend(self.width.to_le_bytes());
        out.extend(self.height.to_le_bytes());
        out.extend((self.levels.len() as u32).to_le_bytes());
        out.extend(miniz_oxide::deflate::compress_to_vec(&body, 9));
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<FarField, String> {
        if bytes.len() < HEADER || &bytes[..8] != MAGIC {
            return Err("not a far field of pavement".into());
        }
        let f64_at = |n: usize| f64::from_le_bytes(bytes[8 + 8 * n..16 + 8 * n].try_into().unwrap());
        let u32_at = |n: usize| u32::from_le_bytes(bytes[128 + 4 * n..132 + 4 * n].try_into().unwrap());
        let three = |n: usize| [f64_at(n), f64_at(n + 1), f64_at(n + 2)];
        let plan = Plan { origin: three(0), east: three(3), north: three(6), up: three(9) };
        let (west, south, texel) = (f64_at(12), f64_at(13), f64_at(14));
        let (width, height, count) = (u32_at(0), u32_at(1), u32_at(2));
        let sizes = level_sizes(width, height, count as usize);
        let total: usize = sizes.iter().map(|(w, h)| (w * h) as usize * 4).sum();
        let body = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[HEADER..], total).map_err(|e| format!("{e:?}"))?;
        if body.len() != total {
            return Err(format!("a far field of {} bytes, not {total}", body.len()));
        }
        let mut at = 0;
        let levels = sizes
            .iter()
            .map(|(w, h)| {
                let n = (w * h) as usize;
                let level = body[at..at + 4 * n].chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
                at += 4 * n;
                level
            })
            .collect();
        Ok(FarField { plan, west, south, texel, width, height, levels })
    }
}

/// What the grid's width and height are multiples of: `LEVELS` levels
/// halve them exactly, to texels 512 m across.
pub const ALIGN: u32 = 256;

/// How many levels a far field has: down to `ALIGN` texels a texel.
pub const LEVELS: usize = 9;

/// Each level's width and height, from `width` by `height` halved,
/// `count` levels.
pub fn level_sizes(width: u32, height: u32, count: usize) -> Vec<(u32, u32)> {
    let mut out = Vec::with_capacity(count);
    let (mut w, mut h) = (width, height);
    for _ in 0..count {
        out.push((w, h));
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    out
}

