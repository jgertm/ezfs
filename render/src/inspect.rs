//! What every target of a frame holds, summed up: for seeing on a
//! device nobody here holds where a picture goes wrong
//! (`Renderer::inspect`, `?telemetry&inspect`, README "Telemetry").
//!
//! Each target the renderer can copy out (`COPY_SRC`, one sample, not
//! depth) is copied whole into a buffer after a frame is submitted, read
//! back, and decoded here, on the CPU: no shader of ours touches it, so
//! whatever the browser's shader compiler does to the frame, it does
//! nothing to the summary. Per channel: the least and the most finite
//! value, the mean of the finite ones, and how many are NaN, infinite
//! and zero; and an 8 by 8 thumbnail of each channel's finite mean.

/// Cells of the thumbnail across and down.
pub const THUMB: usize = 8;

/// A channel of a target, summed up.
#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    /// The least and the most finite value; None where none is finite.
    pub min: Option<f32>,
    pub max: Option<f32>,
    /// The mean of the finite values.
    pub mean: Option<f64>,
    pub nan: u64,
    pub inf: u64,
    pub zero: u64,
    /// The finite mean of each cell of `THUMB` by `THUMB`, row by row
    /// from the top left; None where a cell has no finite value.
    pub thumbnail: Vec<Option<f32>>,
}

/// A target, summed up.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub label: String,
    /// wgpu's name of its format.
    pub format: String,
    /// Width, height, and the layers read (stacked one under another).
    pub size: [u32; 3],
    /// The frame it was read after (`Renderer::frame`), and the exposure
    /// that frame was drawn with (`render::exposure`).
    pub frame: u64,
    pub exposure: f32,
    pub channels: Vec<Channel>,
    /// Why it could not be read, if it was not.
    pub failed: Option<String>,
}

/// How a texel of a format is laid out: its bytes and how they decode
/// into channels. None for a format this does not read.
pub fn texel_bytes(format: wgpu::TextureFormat) -> Option<u32> {
    use wgpu::TextureFormat as F;
    Some(match format {
        F::R8Unorm | F::R8Uint | F::R8Snorm => 1,
        F::R16Float | F::Rg8Unorm => 2,
        F::Rgba8Unorm | F::Bgra8Unorm | F::Rgba8Snorm | F::Rg16Float | F::R32Float | F::Rgba8UnormSrgb | F::Bgra8UnormSrgb => 4,
        F::Rgba16Float | F::Rg32Float => 8,
        F::Rgba32Float | F::Rgba32Uint => 16,
        _ => return None,
    })
}

/// A texel's channels.
fn decode(format: wgpu::TextureFormat, b: &[u8], out: &mut Vec<f32>) {
    use wgpu::TextureFormat as F;
    out.clear();
    let h = |i: usize| half(u16::from_le_bytes([b[2 * i], b[2 * i + 1]]));
    let f = |i: usize| f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().expect("four bytes"));
    let u = |i: usize| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().expect("four bytes"));
    match format {
        F::R8Unorm | F::Rg8Unorm | F::Rgba8Unorm | F::Rgba8UnormSrgb => out.extend(b.iter().map(|&v| v as f32 / 255.0)),
        F::Bgra8Unorm | F::Bgra8UnormSrgb => out.extend([b[2], b[1], b[0], b[3]].iter().map(|&v| v as f32 / 255.0)),
        F::R8Snorm | F::Rgba8Snorm => out.extend(b.iter().map(|&v| (v as i8 as f32 / 127.0).max(-1.0))),
        F::R8Uint => out.push(b[0] as f32),
        F::R16Float => out.push(h(0)),
        F::Rg16Float => out.extend([h(0), h(1)]),
        F::Rgba16Float => out.extend([h(0), h(1), h(2), h(3)]),
        F::R32Float => out.push(f(0)),
        F::Rg32Float => out.extend([f(0), f(1)]),
        F::Rgba32Float => out.extend([f(0), f(1), f(2), f(3)]),
        // The clouds: four words, each a pair of 16-bit floats
        // (cloud_resolve.wgsl, `pack`), low half first.
        F::Rgba32Uint => {
            for w in 0..4 {
                out.extend([half(u(w) as u16), half((u(w) >> 16) as u16)]);
            }
        }
        _ => {}
    }
}

/// An IEEE 754 binary16 as f32.
pub fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = ((bits >> 10) & 0x1f) as i32;
    let fraction = (bits & 0x3ff) as f32;
    match exponent {
        0 => sign * fraction * 2f32.powi(-24),
        31 if fraction == 0.0 => sign * f32::INFINITY,
        31 => f32::NAN,
        _ => sign * (1.0 + fraction / 1024.0) * 2f32.powi(exponent - 15),
    }
}

/// Sums up `rows` rows of `width` texels of `format`, each row
/// `row_bytes` apart in `bytes`.
pub fn summarize(format: wgpu::TextureFormat, width: u32, rows: u32, row_bytes: u32, bytes: &[u8]) -> Vec<Channel> {
    let Some(texel) = texel_bytes(format) else { return Vec::new() };
    let mut texel_out = Vec::with_capacity(8);
    decode(format, &vec![0u8; texel as usize], &mut texel_out);
    let channels = texel_out.len();
    struct Acc {
        min: f32,
        max: f32,
        sum: f64,
        finite: u64,
        nan: u64,
        inf: u64,
        zero: u64,
        cells: Vec<(f64, u64)>,
    }
    let mut acc: Vec<Acc> = (0..channels)
        .map(|_| Acc { min: f32::INFINITY, max: f32::NEG_INFINITY, sum: 0.0, finite: 0, nan: 0, inf: 0, zero: 0, cells: vec![(0.0, 0); THUMB * THUMB] })
        .collect();
    for y in 0..rows {
        let cy = (y as usize * THUMB / rows.max(1) as usize).min(THUMB - 1);
        let row = &bytes[(y * row_bytes) as usize..];
        for x in 0..width {
            let cx = (x as usize * THUMB / width.max(1) as usize).min(THUMB - 1);
            decode(format, &row[(x * texel) as usize..((x + 1) * texel) as usize], &mut texel_out);
            for (a, &v) in acc.iter_mut().zip(&texel_out) {
                if v.is_nan() {
                    a.nan += 1;
                } else if v.is_infinite() {
                    a.inf += 1;
                } else {
                    if v == 0.0 {
                        a.zero += 1;
                    }
                    a.min = a.min.min(v);
                    a.max = a.max.max(v);
                    a.sum += v as f64;
                    a.finite += 1;
                    let cell = &mut a.cells[cy * THUMB + cx];
                    cell.0 += v as f64;
                    cell.1 += 1;
                }
            }
        }
    }
    acc.into_iter()
        .map(|a| Channel {
            min: (a.finite > 0).then_some(a.min),
            max: (a.finite > 0).then_some(a.max),
            mean: (a.finite > 0).then(|| a.sum / a.finite as f64),
            nan: a.nan,
            inf: a.inf,
            zero: a.zero,
            thumbnail: a.cells.iter().map(|&(s, n)| (n > 0).then(|| (s / n as f64) as f32)).collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_are_read() {
        assert_eq!(half(0x3c00), 1.0);
        assert_eq!(half(0xc000), -2.0);
        assert_eq!(half(0x0001), 2f32.powi(-24));
        assert_eq!(half(0x7c00), f32::INFINITY);
        assert!(half(0x7e00).is_nan());
    }

    #[test]
    fn a_target_is_summed_up() {
        // Two by two of 16-bit floats, rows 16 bytes apart: 1, NaN, inf, 0
        // in red; green 2 everywhere.
        let mut bytes = vec![0u8; 32];
        let reds = [0x3c00u16, 0x7e00, 0x7c00, 0x0000];
        for (i, red) in reds.iter().enumerate() {
            let at = (i / 2) * 16 + (i % 2) * 8;
            bytes[at..at + 2].copy_from_slice(&red.to_le_bytes());
            bytes[at + 2..at + 4].copy_from_slice(&0x4000u16.to_le_bytes());
        }
        let c = summarize(wgpu::TextureFormat::Rgba16Float, 2, 2, 16, &bytes);
        assert_eq!(c.len(), 4);
        assert_eq!((c[0].min, c[0].max, c[0].mean, c[0].nan, c[0].inf, c[0].zero), (Some(0.0), Some(1.0), Some(0.5), 1, 1, 1));
        assert_eq!(c[1].mean, Some(2.0));
        assert_eq!(c[1].thumbnail.iter().filter(|v| v.is_some()).count(), 4);
    }
}
