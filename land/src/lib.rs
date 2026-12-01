//! The colour of the land: its surface reflectance, month by month, on a
//! coarse grid along the terrain's quadtree. README, "The land's colour".
//!
//! A tile of the land (`.land`) holds, for each of the twelve months,
//! the reflectance at 33 x 33 points spaced evenly over its tile, the
//! outer ones on its edges, shared with its neighbours: so the colour
//! read at an edge is the same from either side. Each value is a
//! reflectance in linear sRGB, 0 to 1, stored with the sRGB transfer
//! function in a byte, which keeps steps of under 1% of the value down
//! to reflectances of 2%, where most vegetation is.
//!
//! The file:
//!
//! | bytes | content                                 |
//! |-------|-----------------------------------------|
//! | 4     | magic, "FSLA"                           |
//! | 1     | format version                          |
//! | 1     | level                                   |
//! | 1     | points along a side, 33                 |
//! | 1     | months, 12                              |
//! | 4     | x, little endian                        |
//! | 4     | y, little endian                        |
//! | rest  | deflated: month by month, rows from the south, points from the west, r, g, b |

pub mod bmng;
pub mod colour;

use terrain::TileId;

/// Points along a side of a tile of the land.
pub const SIDE: usize = 33;
/// Months a tile holds: January first.
pub const MONTHS: usize = 12;
/// Bytes of one month's points.
pub const MONTH_BYTES: usize = SIDE * SIDE * 3;

const MAGIC: &[u8; 4] = b"FSLA";
const VERSION: u8 = 1;
const HEADER: usize = 16;

/// A tile of the land as stored: sRGB-encoded bytes, `MONTHS` planes of
/// `SIDE` x `SIDE` points, r, g, b.
#[derive(Clone, Debug, PartialEq)]
pub struct LandTile {
    pub id: TileId,
    pub bytes: Vec<u8>,
}

impl LandTile {
    pub fn encode(&self) -> Vec<u8> {
        assert_eq!(self.bytes.len(), MONTHS * MONTH_BYTES);
        let mut out = Vec::with_capacity(HEADER + self.bytes.len() / 2);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&[VERSION, self.id.level, SIDE as u8, MONTHS as u8]);
        out.extend_from_slice(&self.id.x.to_le_bytes());
        out.extend_from_slice(&self.id.y.to_le_bytes());
        out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(&self.bytes, 9));
        out
    }

    pub fn decode(file: &[u8]) -> Result<LandTile, String> {
        if file.len() < HEADER || &file[..4] != MAGIC {
            return Err("not a tile of the land".into());
        }
        if file[4] != VERSION {
            return Err(format!("unsupported format version {}", file[4]));
        }
        if file[6] as usize != SIDE || file[7] as usize != MONTHS {
            return Err(format!("unsupported grid of {} points and {} months", file[6], file[7]));
        }
        let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
        let id = TileId { level: file[5], x: word(8), y: word(12) };
        let bytes = miniz_oxide::inflate::decompress_to_vec(&file[HEADER..]).map_err(|e| format!("corrupt: {e:?}"))?;
        if bytes.len() != MONTHS * MONTH_BYTES {
            return Err("corrupt: wrong length".into());
        }
        Ok(LandTile { id, bytes })
    }

    /// The reflectance at point (i, j) of month `m`, linear sRGB.
    pub fn at(&self, m: usize, i: usize, j: usize) -> [f32; 3] {
        let n = m * MONTH_BYTES + (j * SIDE + i) * 3;
        [0, 1, 2].map(|c| colour::from_srgb_byte(self.bytes[n + c]))
    }

    /// The reflectance at a place in the tile, linear sRGB, between its
    /// points as the GPU filters them, for month `m`.
    pub fn sample(&self, m: usize, lat: f64, lon: f64) -> [f32; 3] {
        let last = (SIDE - 1) as f64;
        let u = ((lon - self.id.west()) / self.id.size() * last).clamp(0.0, last);
        let v = ((lat - self.id.south()) / self.id.size() * last).clamp(0.0, last);
        let (i, j) = ((u.floor() as usize).min(SIDE - 2), (v.floor() as usize).min(SIDE - 2));
        let (fu, fv) = ((u - i as f64) as f32, (v - j as f64) as f32);
        let p = |a, b| self.at(m, a, b);
        let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i, j + 1), p(i + 1, j + 1));
        [0, 1, 2].map(|k| (a[k] * (1.0 - fu) + b[k] * fu) * (1.0 - fv) + (c[k] * (1.0 - fu) + d[k] * fu) * fv)
    }

    /// The texels the page draws a tile with at a time of year: the two
    /// months either side blended (`months_at`) in linear light, as the
    /// GPU holds them (`encode_snorm`), rows from the south.
    pub fn blend(&self, (a, b, t): (usize, usize, f32)) -> Vec<[i8; 4]> {
        (0..SIDE * SIDE)
            .map(|n| {
                let pa = &self.bytes[a * MONTH_BYTES + n * 3..][..3];
                let pb = &self.bytes[b * MONTH_BYTES + n * 3..][..3];
                encode_snorm([0, 1, 2].map(|c| colour::from_srgb_byte(pa[c]) * (1.0 - t) + colour::from_srgb_byte(pb[c]) * t))
            })
            .collect()
    }
}

/// A reflectance, linear, as the GPU holds it: 2√r - 1 in a signed
/// normalised byte, -1 to 1, which terrain.wgsl squares back. The texture
/// it shares is of that format (render::gpu, `LandAtlas`); the root
/// keeps its steps to 2.5% of the value at a reflectance of 0.1 and 5.6%
/// at 0.02, about a forest's, where the byte taken linearly would step
/// by 7.9% and 39%.
pub fn encode_snorm(linear: [f32; 3]) -> [i8; 4] {
    let byte = |v: f32| ((2.0 * v.clamp(0.0, 1.0).sqrt() - 1.0) * 127.0).round() as i8;
    [byte(linear[0]), byte(linear[1]), byte(linear[2]), 127]
}

/// What terrain.wgsl reads back from `encode_snorm`'s byte.
pub fn decode_snorm(byte: i8) -> f32 {
    let half = 0.5 * (byte as f32 / 127.0).max(-1.0) + 0.5;
    half * half
}

impl LandTile {
}

/// Days since 1970-01-01 of a date in the proleptic Gregorian calendar:
/// Howard Hinnant's `days_from_civil`
/// (https://howardhinnant.github.io/date_algorithms.html), as
/// `sky::time` has it.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) as i64 + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Days of each month of a common year.
const MONTH_DAYS: [f64; 12] = [31.0, 28.0, 31.0, 30.0, 31.0, 30.0, 31.0, 31.0, 30.0, 31.0, 30.0, 31.0];

/// Which two months' composites a POSIX time falls between, and how far
/// from the first to the second: each month's composite stands for the
/// middle of its month (Stöckli et al. 2005: monthly means of the fitted
/// reflectance), and between two middles the reflectance goes linearly.
/// The year is taken as a common one, 365 days: a leap day moves the
/// weights by at most a day's share. A pure function of the date.
pub fn months_at(utc: f64) -> (usize, usize, f32) {
    let days = (utc / 86_400.0).floor() as i64;
    // The year: the last 1 January not after the day.
    let mut year = 1970 + days.div_euclid(365);
    while days_from_civil(year, 1, 1) > days {
        year -= 1;
    }
    while days_from_civil(year + 1, 1, 1) <= days {
        year += 1;
    }
    let start = days_from_civil(year, 1, 1) as f64;
    let leap = days_from_civil(year + 1, 1, 1) as f64 - start - 365.0;
    // The day of the year, from 0, with the time of day; 29 February
    // counts as 28 February's end.
    let mut day = utc / 86_400.0 - start;
    if leap > 0.0 && day >= 59.0 {
        day = (day - 1.0).max(59.0 - 1e-9);
    }
    let middles: Vec<f64> = (0..12).map(|m| MONTH_DAYS[..m].iter().sum::<f64>() + MONTH_DAYS[m] / 2.0).collect();
    // Before January's middle or after December's, between December and
    // January across the year's end.
    let n = middles.iter().take_while(|&&middle| middle <= day).count();
    let (a, b, from, to) = match n {
        0 => (11, 0, middles[11] - 365.0, middles[0]),
        12 => (11, 0, middles[11], middles[0] + 365.0),
        n => (n - 1, n, middles[n - 1], middles[n]),
    };
    (a, b, ((day - from) / (to - from)).clamp(0.0, 1.0) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(year: i64, month: u32, day: u32) -> f64 {
        days_from_civil(year, month, day) as f64 * 86_400.0
    }

    fn at_common(month: u32, day: u32) -> (usize, usize, f32) {
        months_at(utc(2027, month, day))
    }

    #[test]
    fn the_gpu_s_bytes_hold_a_reflectance_closely() {
        for r in [0.02f32, 0.05, 0.1, 0.3] {
            let back = decode_snorm(encode_snorm([r; 3])[0]);
            assert!((back - r).abs() / r < 0.031, "{r}: {back}");
        }
        assert_eq!(decode_snorm(encode_snorm([0.0; 3])[0]), 0.0);
        assert_eq!(decode_snorm(encode_snorm([1.0; 3])[0]), 1.0);
    }

    #[test]
    fn a_tile_comes_back() {
        let tile = LandTile {
            id: TileId { level: 9, x: 81, y: 361 },
            bytes: (0..MONTHS * MONTH_BYTES).map(|n| (n * 7 % 251) as u8).collect(),
        };
        assert_eq!(LandTile::decode(&tile.encode()), Ok(tile));
    }

    #[test]
    fn days_are_counted_as_hinnant_counts_them() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(days_from_civil(2026, 12, 1), 20_788);
    }

    #[test]
    fn the_middle_of_a_month_is_its_composite() {
        // 16 July 2026 12:00 UTC is the middle of July: 196.5 days in.
        let (a, b, t) = months_at(utc(2026, 7, 16) + 43_200.0);
        assert!((a == 6 && t < 1e-6) || (b == 6 && t > 1.0 - 1e-6), "{a} {b} {t}");
        // 1 January, between December's middle and January's.
        let (a, b, t) = months_at(utc(2027, 1, 1));
        assert_eq!((a, b), (11, 0));
        assert!((t - 15.5 / 31.0).abs() < 1e-4, "{t}");
        // Halfway between April's and May's middles.
        let (a, b, t) = months_at(utc(2026, 5, 1));
        assert_eq!((a, b), (3, 4));
        assert!((t - 15.0 / 30.5).abs() < 1e-4, "{t}");
    }

    #[test]
    fn a_leap_year_goes_on_smoothly() {
        let at = |m, d| months_at(utc(2028, m, d));
        let (feb28, feb29, mar1) = (at(2, 28), at(2, 29), at(3, 1));
        assert_eq!((feb29.0, feb29.1), (1, 2));
        assert!(feb28.2 < feb29.2 && feb29.2 <= mar1.2, "{feb28:?} {feb29:?} {mar1:?}");
        // 1 March of a leap year is 1 March of a common one.
        assert_eq!(mar1, at_common(3, 1));
    }
}
