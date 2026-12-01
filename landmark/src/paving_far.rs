//! The pavement's far field: how much of each texel of a grid over an
//! airport's plan is paved, how much of that is light (concrete), and
//! how much is painted white and yellow, worked out from the finest
//! level's outlines and marks, with its levels of detail the means of the
//! level before. Read by the page where a pixel's footprint along the
//! view is long against the outline's sides, which the mesh's blurred
//! edges cannot then draw (README, "Airports' pavement as a mesh").
//!
//! # The file
//!
//! `<airport>.far`: `MAGIC`; the grid's south-west corner, plan metres
//! east and north, two f64; its texel, m, f64; its width and height in
//! texels and how many levels, three u32; then, deflated, each level's
//! texels row by row from the south, four bytes each: paved, light,
//! white, yellow, each a share of the texel from 0 to 255. A level is
//! half the one before a side, rounded up, its texels the means of the
//! four under them (those past the edge counted as nothing), down to one
//! texel. All little-endian.

use glam::DVec2;

use crate::{Drawn, Paving};
use landmark::pavement::{Area, Pavement, kind};
use landmark_ground::Ground;

/// The file's first eight bytes.
pub const MAGIC: &[u8; 8] = b"PAVFAR01";

/// A texel's side, m: at KSFO from 3 km a pixel is about 2 m across the
/// view, and the texture is read with the pixel's footprint across the
/// view at least half a texel, so a texel is no wider than the pixels
/// that read it.
pub const TEXEL: f64 = 2.0;

/// Samples along each side of a texel.
const SAMPLES: usize = 8;

/// A far field: its grid, and its levels' texels.
#[derive(Clone, Debug, PartialEq)]
pub struct FarField {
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
        if bytes.len() < 44 || &bytes[..8] != MAGIC {
            return Err("not a far field of pavement".into());
        }
        let f64_at = |at: usize| f64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let (west, south, texel) = (f64_at(8), f64_at(16), f64_at(24));
        let (width, height, count) = (u32_at(32), u32_at(36), u32_at(40));
        let sizes = level_sizes(width, height, count as usize);
        let total: usize = sizes.iter().map(|(w, h)| (w * h) as usize * 4).sum();
        let body = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[44..], total).map_err(|e| format!("{e:?}"))?;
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
        Ok(FarField { west, south, texel, width, height, levels })
    }
}

/// Each level's width and height, from `width` by `height` halved,
/// rounded up, `count` levels.
pub fn level_sizes(width: u32, height: u32, count: usize) -> Vec<(u32, u32)> {
    let mut out = Vec::with_capacity(count);
    let (mut w, mut h) = (width, height);
    for _ in 0..count {
        out.push((w, h));
        w = w.div_ceil(2).max(1);
        h = h.div_ceil(2).max(1);
    }
    out
}

/// The far field of what `drawn` (a level's outlines and marks) paves and
/// paints, `texel` metres a texel: `SAMPLES` by `SAMPLES` points a texel,
/// each paved by the area that holds it and painted by the last mark that
/// does, counted.
pub fn far_field(drawn: &Drawn, texel: f64) -> FarField {
    let rings: Vec<(u8, &Vec<[f64; 2]>)> = drawn.areas.iter().flat_map(|a| a.rings().into_iter().map(move |r| (a.kind, r))).collect();
    let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
    for (_, ring) in &rings {
        for p in ring.iter() {
            lo = lo.min(DVec2::from_array(*p));
            hi = hi.max(DVec2::from_array(*p));
        }
    }
    if lo.x > hi.x {
        return FarField { west: 0.0, south: 0.0, texel, width: 1, height: 1, levels: vec![vec![[0; 4]]] };
    }
    // A margin all round as wide as the far mesh grows beyond the
    // pavement, and two texels, so that its ground is all on the grid.
    let margin = GROWN + 2.0 * texel;
    let (west, south) = (lo.x - margin, lo.y - margin);
    let width = ((hi.x + margin - west) / texel).ceil() as u32;
    let height = ((hi.y + margin - south) / texel).ceil() as u32;
    let step = texel / SAMPLES as f64;
    let columns = width as usize * SAMPLES;
    // Each side of every ring, and each mark, filed by the rows of
    // texels it spans.
    let mut sides: Vec<Vec<(DVec2, DVec2, usize)>> = vec![Vec::new(); height as usize];
    for (n, (_, ring)) in rings.iter().enumerate() {
        for k in 0..ring.len() {
            let (a, b) = (DVec2::from_array(ring[k]), DVec2::from_array(ring[(k + 1) % ring.len()]));
            let (r0, r1) = (((a.y.min(b.y) - south) / texel).floor() as usize, ((a.y.max(b.y) - south) / texel).floor() as usize);
            for r in r0..=r1.min(height as usize - 1) {
                sides[r].push((a, b, n));
            }
        }
    }
    let mut marks: Vec<Vec<usize>> = vec![Vec::new(); height as usize];
    for (n, m) in drawn.marks.iter().enumerate() {
        let ys = m.corners.map(|c| c[1]);
        let (y0, y1) = (ys.iter().copied().fold(f64::MAX, f64::min), ys.iter().copied().fold(f64::MIN, f64::max));
        let (r0, r1) = (((y0 - south) / texel).floor().max(0.0) as usize, ((y1 - south) / texel).floor() as usize);
        for r in r0..=r1.min(height as usize - 1) {
            marks[r].push(n);
        }
    }
    // A row of texels: for each of its rows of samples, the spans each
    // ring's crossings make (inside where an odd number of a kind's
    // rings' crossings lie to the left), and the marks' spans over them.
    let rows: Vec<Vec<[u8; 4]>> = laps::parallel::map_range(height as usize, |r| {
        let mut counts = vec![[0u32; 4]; width as usize];
        let mut sample = vec![0u8; columns];
        for s in 0..SAMPLES {
            let y = south + r as f64 * texel + (s as f64 + 0.5) * step;
            sample.iter_mut().for_each(|k| *k = 0);
            // Paved: 1 asphalt, 2 concrete, by the even-odd rule over all
            // rings, the kind of the area whose ring is crossed.
            let mut crossings: Vec<(f64, usize)> = sides[r]
                .iter()
                .filter(|(a, b, _)| (a.y > y) != (b.y > y))
                .map(|(a, b, n)| (a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x), *n))
                .collect();
            crossings.sort_by(|p, q| p.0.total_cmp(&q.0));
            // Inside a kind where the parity of its rings crossed so far is odd.
            let mut parity = [false; 2];
            for pair in crossings.windows(2) {
                let (x, n) = pair[0];
                let kind = rings[n].0.min(1) as usize;
                parity[kind] = !parity[kind];
                let fill = if parity[1] { 2 } else if parity[0] { 1 } else { 0 };
                if fill != 0 {
                    let c0 = (((x - west) / step) - 0.5).ceil().max(0.0) as usize;
                    let c1 = (((pair[1].0 - west) / step) - 0.5).ceil().max(0.0) as usize;
                    for c in c0..c1.min(columns) {
                        sample[c] = fill;
                    }
                }
            }
            // Paint: the last mark over each sample, 4 white, 8 yellow,
            // over whatever is paved.
            let mut paint = vec![0u8; columns];
            for &n in &marks[r] {
                let m = &drawn.marks[n];
                let c = m.corners.map(DVec2::from_array);
                // The mark is convex: its span at y between its sides' crossings.
                let xs: Vec<f64> = (0..4)
                    .filter_map(|k| {
                        let (a, b) = (c[k], c[(k + 1) % 4]);
                        ((a.y > y) != (b.y > y)).then(|| a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x))
                    })
                    .collect();
                if xs.len() < 2 {
                    continue;
                }
                let (x0, x1) = (xs.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max));
                let colour = match m.kind {
                    kind::WHITE => 1,
                    kind::YELLOW => 2,
                    _ => 3,
                };
                let c0 = (((x0 - west) / step) - 0.5).ceil().max(0.0) as usize;
                let c1 = (((x1 - west) / step) - 0.5).ceil().max(0.0) as usize;
                for c in c0..c1.min(columns) {
                    paint[c] = colour;
                }
            }
            for c in 0..columns {
                let t = &mut counts[c / SAMPLES];
                match sample[c] {
                    1 => t[0] += 1,
                    2 => {
                        t[0] += 1;
                        t[1] += 1;
                    }
                    _ => {}
                }
                // Paint where it is on pavement, as the mesh draws it.
                match (paint[c], sample[c] != 0) {
                    (1, true) => t[2] += 1,
                    (2, true) => t[3] += 1,
                    _ => {}
                }
            }
        }
        let whole = (SAMPLES * SAMPLES) as f64;
        counts.iter().map(|t| t.map(|n| (n as f64 / whole * 255.0).round() as u8)).collect()
    });
    let finest: Vec<[f32; 4]> = rows.iter().flatten().map(|t| t.map(|v| v as f32 / 255.0)).collect();
    // The coarser levels, each texel the mean of the four under it, in
    // floats, down to one texel.
    let count = (width.max(height) as f64).log2().ceil() as usize + 1;
    let sizes = level_sizes(width, height, count);
    let mut levels: Vec<Vec<[f32; 4]>> = vec![finest];
    for k in 1..count {
        let (pw, ph) = sizes[k - 1];
        let (w, h) = sizes[k];
        let before = &levels[k - 1];
        let mut level = vec![[0.0f32; 4]; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0.0f32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (sx, sy) = (2 * x + dx, 2 * y + dy);
                    if sx < pw && sy < ph {
                        let t = before[(sy * pw + sx) as usize];
                        for c in 0..4 {
                            sum[c] += t[c];
                        }
                    }
                }
                level[(y * w + x) as usize] = sum.map(|s| s / 4.0);
            }
        }
        levels.push(level);
    }
    let levels = levels.iter().map(|l| l.iter().map(|t| t.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)).collect()).collect();
    FarField { west, south, texel, width, height, levels }
}

/// The vertices' kind of a far mesh (`landmark::pavement::kind`, after
/// its last): the page draws its cover, material and paint from the far
/// field.
pub const FAR_KIND: u8 = kind::COUNT;

/// The widest gap of grass the far mesh closes over, m, either side: the
/// grass between strips, so that all the field's cover has ground under
/// it, the outer edges a texel or two past the pavement's (`EDGE`).
pub const GROWN: f64 = 30.0;

/// The ground the far field is drawn on: what `far` paves, closed by
/// `GROWN` (grown by it and shrunk back but for `EDGE`: the grass between
/// strips filled, the outer edges a little past the pavement's), traced
/// and straightened to a texel, as a pavement of one area kind for
/// `pave_level` to lay on the ground.
pub fn far_ground(far: &FarField, pavement: &Pavement) -> Pavement {
    let (w, h) = (far.width as i64, far.height as i64);
    let paved: Vec<bool> = far.levels[0].iter().map(|t| t[0] > 0).collect();
    let grown = dilated(&paved, w, h, (GROWN / far.texel).ceil() as i64);
    let not: Vec<bool> = grown.iter().map(|g| !g).collect();
    let shrunk: Vec<bool> = dilated(&not, w, h, (GROWN / far.texel).ceil() as i64 - EDGE).iter().map(|g| !g).collect();
    // Never less than the pavement grown by `EDGE`.
    let edged = dilated(&paved, w, h, EDGE);
    let ground: Vec<bool> = shrunk.iter().zip(&edged).map(|(a, b)| *a || *b).collect();
    let rings: Vec<Vec<[f64; 2]>> = landmark::airport::borders(w as usize, h as usize, |x, y| x >= 0 && y >= 0 && x < w && y < h && ground[(y * w + x) as usize])
        .into_iter()
        .map(|ring| {
            let points: Vec<DVec2> = ring.iter().map(|&(x, y)| DVec2::new(far.west + x as f64 * far.texel, far.south + y as f64 * far.texel)).collect();
            landmark::airport::simplified(&points, far.texel).iter().map(|p| p.to_array()).collect::<Vec<[f64; 2]>>()
        })
        .filter(|r| r.len() >= 3)
        .collect();
    let (outer, holes): (Vec<_>, Vec<_>) = rings.into_iter().partition(|r| landmark::pavement::twice_area(r) > 0.0);
    let mut areas: Vec<Area> = outer.into_iter().map(|outline| Area { kind: kind::ASPHALT, outline, holes: Vec::new() }).collect();
    areas.sort_by(|a, b| b.area().total_cmp(&a.area()));
    for hole in holes {
        let inside = DVec2::from_array(hole[0]);
        if let Some(owner) = areas.iter_mut().rev().find(|a| landmark::plan::inside(&a.outline, inside)) {
            owner.holes.push(hole);
        }
    }
    Pavement { plan: pavement.plan, height: pavement.height, areas, footprints: Vec::new(), marks: Vec::new() }
}

/// Texels the far mesh's outer edge lies past the pavement's.
const EDGE: i64 = 2;

/// The tolerance the far mesh is laid at, m: its outline straightened by
/// half of it, less than `EDGE` texels, so that it still holds all the
/// pavement; the lattice it is cut along as coarse as that allows.
pub const MESH_TOLERANCE: f64 = 1.6;

/// A mask of `w` by `h` grown by squares of `reach` texels each way.
fn dilated(mask: &[bool], w: i64, h: i64, reach: i64) -> Vec<bool> {
    let along = |get: &dyn Fn(i64) -> bool, n: i64| -> Vec<bool> {
        // The nearest set index at or before and at or after each.
        let mut out = vec![false; n as usize];
        let mut last = i64::MIN / 2;
        for i in 0..n {
            if get(i) {
                last = i;
            }
            out[i as usize] = i - last <= reach;
        }
        let mut next = i64::MAX / 2;
        for i in (0..n).rev() {
            if get(i) {
                next = i;
            }
            out[i as usize] |= next - i <= reach;
        }
        out
    };
    let mut rows = vec![false; (w * h) as usize];
    for y in 0..h {
        let line = along(&|x| mask[(y * w + x) as usize], w);
        rows[(y * w) as usize..((y + 1) * w) as usize].copy_from_slice(&line);
    }
    let mut out = vec![false; (w * h) as usize];
    for x in 0..w {
        let line = along(&|y| rows[(y * w + x) as usize], h);
        for y in 0..h {
            out[(y * w + x) as usize] = line[y as usize];
        }
    }
    out
}

/// The far mesh of a far field: its ground laid as a coarse level of
/// `tolerance`, along the coarsest lattice that holds it, every vertex of
/// `FAR_KIND`. (A level the first of its tolerances is laid as the
/// finest, along the finest lattice: the far mesh is laid as the second,
/// after `finest`.)
pub fn far_mesh(far: &FarField, pavement: &Pavement, ground: &Ground, finest: f64, tolerance: f64) -> Result<Paving, String> {
    let (mut paving, _) = crate::pave_level(&far_ground(far, pavement), ground, &[finest, tolerance], 1)?;
    for chunk in &mut paving.chunks {
        for v in &mut chunk.vertices {
            v.kind = FAR_KIND;
        }
    }
    Ok(paving)
}

#[cfg(test)]
mod tests {
    use super::*;
    use landmark::pavement::Mark;

    #[test]
    fn a_square_and_its_paint_are_counted_as_they_are() {
        let square = |x0: f64, y0: f64, side: f64| vec![[x0, y0], [x0 + side, y0], [x0 + side, y0 + side], [x0, y0 + side]];
        let mut hole = square(30.0, 30.0, 10.0);
        hole.reverse();
        let drawn = Drawn {
            areas: vec![Area { kind: kind::ASPHALT, outline: square(0.0, 0.0, 100.0), holes: vec![hole] }],
            marks: vec![Mark { kind: kind::WHITE, corners: [[10.0, 10.0], [20.0, 10.0], [20.0, 11.0], [10.0, 11.0]] }],
        };
        let far = far_field(&drawn, TEXEL);
        let [paved, light, white, yellow] = far.areas();
        assert!((paved - 9900.0).abs() < 10.0, "{paved}");
        assert!(light == 0.0 && yellow == 0.0);
        assert!((white - 10.0).abs() < 0.5, "{white}");
        // Every level means the same, to its texels' rounding.
        for (k, level) in far.levels.iter().enumerate() {
            let (w, h) = level_sizes(far.width, far.height, far.levels.len())[k];
            let scale = (far.texel * (1 << k) as f64).powi(2);
            let sum: f64 = level.iter().map(|t| t[0] as f64 / 255.0).sum::<f64>() * scale;
            assert_eq!(level.len(), (w * h) as usize);
            // Within a percent, and each texel's rounding to a 255th.
            let rounding = level.len() as f64 * 0.5 / 255.0 * scale;
            assert!((sum - 9900.0).abs() < 9900.0 * 0.01 + rounding, "level {k}: {sum}");
        }
        assert_eq!(FarField::decode(&far.encode()).unwrap(), far);
    }
}
