//! The tile file format.
//!
//! A 20-byte header, then two packed planes, or three:
//!
//! | bytes | content                         |
//! |-------|---------------------------------|
//! | 4     | magic, "FSTT"                   |
//! | 1     | format version                  |
//! | 1     | level                           |
//! | 2     | samples per side, little endian |
//! | 4     | x, little endian                |
//! | 4     | y, little endian                |
//! | 4     | bytes of heights, little endian |
//!
//! The heights: the lowest, i32 `UNIT`s; the step, a byte, a power of
//! two of `UNIT`s (`Tile::step`); every sample's whole steps above the
//! lowest, rounded down, packed as described in `pack`, and the bytes of
//! that, u32 before it; then what each sample on the tile's edge has
//! beyond its whole steps, in `UNIT`s, packed, along the south row, the
//! north row, the west column and the east column, corners in the rows.
//! Then the water fractions, packed. A tile with ground cover is version
//! 4: the bytes of the packed water, u32, come before it, and the ground
//! cover follows it, a byte a sample, compressed with zlib. Cover changes
//! from sample to sample, and its bytes compress to a quarter less than
//! their differences from a prediction do. A tile without is version 3,
//! so that cover on one tile does not change the bytes of the rest.
//! Nothing is lost beyond the quantisation already in `Tile`.
//!
//! Version 2 held every height in eighths of a metre (`QUANTUM`, 0.125).

use std::fmt;

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;

use crate::address::TileId;
use crate::pack::{pack, unpack};
use crate::tile::{GRID, GROUND_STEPS, Tile};

const MAGIC: &[u8; 4] = b"FSTT";
const VERSION: u8 = 3;
const COVERED: u8 = 4;
const HEADER: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    NotATile,
    NotAGeoid,
    NotAPage,
    UnsupportedVersion(u8),
    UnsupportedGrid(u16),
    Corrupt,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            DecodeError::NotATile => write!(f, "not a terrain tile"),
            DecodeError::NotAGeoid => write!(f, "not a geoid model"),
            DecodeError::NotAPage => write!(f, "not a page of the terrain index"),
            DecodeError::UnsupportedVersion(v) => write!(f, "unsupported format version {v}"),
            DecodeError::UnsupportedGrid(n) => write!(f, "unsupported tile grid of {n} samples"),
            DecodeError::Corrupt => write!(f, "corrupt terrain data"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// The samples on a tile's edge, in the file's order.
fn edge() -> impl Iterator<Item = usize> {
    let last = GRID - 1;
    (0..GRID)
        .map(|i| i)
        .chain((0..GRID).map(move |i| last * GRID + i))
        .chain((1..last).map(|j| j * GRID))
        .chain((1..last).map(move |j| j * GRID + last))
}

pub fn encode(tile: &Tile) -> Vec<u8> {
    let mut file = Vec::new();
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&[if tile.ground.is_empty() { VERSION } else { COVERED }, tile.id.level]);
    file.extend_from_slice(&(GRID as u16).to_le_bytes());
    file.extend_from_slice(&tile.id.x.to_le_bytes());
    file.extend_from_slice(&tile.id.y.to_le_bytes());
    let low = tile.heights.iter().copied().min().unwrap_or(0);
    let step = tile.step as u32;
    let steps: Vec<i32> = tile.heights.iter().map(|&h| ((h as i64 - low as i64) >> step) as i32).collect();
    let beyond: Vec<i32> = edge().map(|n| ((tile.heights[n] as i64 - low as i64) - ((steps[n] as i64) << step)) as i32).collect();
    let packed = pack(&steps, GRID);
    let mut heights = Vec::new();
    heights.extend_from_slice(&low.to_le_bytes());
    heights.push(tile.step);
    heights.extend_from_slice(&(packed.len() as u32).to_le_bytes());
    heights.extend_from_slice(&packed);
    heights.extend_from_slice(&pack(&beyond, beyond.len()));
    let plane = |bytes: &[u8]| pack(&bytes.iter().map(|&b| b as i32).collect::<Vec<_>>(), GRID);
    let water = plane(&tile.water);
    file.extend_from_slice(&(heights.len() as u32).to_le_bytes());
    file.extend_from_slice(&heights);
    if tile.ground.is_empty() {
        file.extend_from_slice(&water);
    } else {
        file.extend_from_slice(&(water.len() as u32).to_le_bytes());
        file.extend_from_slice(&water);
        file.extend_from_slice(&compress_to_vec_zlib(&tile.ground, 8));
    }
    file
}

pub fn decode(file: &[u8]) -> Result<Tile, DecodeError> {
    if file.len() < HEADER || &file[..4] != MAGIC {
        return Err(DecodeError::NotATile);
    }
    if file[4] != VERSION && file[4] != COVERED {
        return Err(DecodeError::UnsupportedVersion(file[4]));
    }
    let grid = u16::from_le_bytes([file[6], file[7]]);
    if grid as usize != GRID {
        return Err(DecodeError::UnsupportedGrid(grid));
    }
    let word = |at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
    let id = TileId {
        level: file[5],
        x: word(8),
        y: word(12),
    };

    let water_at = HEADER + word(16) as usize;
    if file.len() < water_at || water_at < HEADER + 9 {
        return Err(DecodeError::Corrupt);
    }
    let low = word(HEADER) as i32;
    let step = file[HEADER + 4];
    if step > 31 {
        return Err(DecodeError::Corrupt);
    }
    let steps_at = HEADER + 9;
    let beyond_at = steps_at + word(HEADER + 5) as usize;
    if beyond_at > water_at {
        return Err(DecodeError::Corrupt);
    }
    let steps = unpack(&file[steps_at..beyond_at], GRID, GRID * GRID).ok_or(DecodeError::Corrupt)?;
    let mut heights: Vec<i32> = steps.iter().map(|&q| (low as i64 + ((q as i64) << step)) as i32).collect();
    let count = 4 * (GRID - 1);
    let beyond = unpack(&file[beyond_at..water_at], count, count).ok_or(DecodeError::Corrupt)?;
    for (n, b) in edge().zip(beyond) {
        heights[n] = (heights[n] as i64 + b as i64) as i32;
    }
    let plane = |bytes: &[u8]| -> Result<Vec<u8>, DecodeError> {
        unpack(bytes, GRID, GRID * GRID)
            .ok_or(DecodeError::Corrupt)?
            .into_iter()
            .map(|b| u8::try_from(b).map_err(|_| DecodeError::Corrupt))
            .collect()
    };
    let (water, ground) = if file[4] == COVERED {
        let from = water_at + 4;
        if file.len() < from {
            return Err(DecodeError::Corrupt);
        }
        let to = from.checked_add(word(water_at) as usize).filter(|&to| to <= file.len()).ok_or(DecodeError::Corrupt)?;
        let ground = decompress_to_vec_zlib_with_limit(&file[to..], GRID * GRID).map_err(|_| DecodeError::Corrupt)?;
        if ground.len() != GRID * GRID {
            return Err(DecodeError::Corrupt);
        }
        (plane(&file[from..to])?, ground)
    } else {
        (plane(&file[water_at..])?, Vec::new())
    };
    if ground.iter().any(|&g| g > GROUND_STEPS) {
        return Err(DecodeError::Corrupt);
    }
    Ok(Tile { id, heights, water, ground, step })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hills() -> Tile {
        let id = TileId { level: 13, x: 2634, y: 5800 };
        Tile::new(
            id,
            (0..GRID * GRID).map(|n| {
                let (x, y) = ((n % GRID) as f32, (n / GRID) as f32);
                400.0 + 300.0 * (x / 40.0).sin() * (y / 55.0).cos() - 2.0 * y
            }),
            // A lake in one corner, with a soft shore.
            (0..GRID * GRID).map(|n| (1.5 - ((n % GRID) + (n / GRID)) as f32 / 60.0).clamp(0.0, 1.0)),
        )
    }

    #[test]
    fn round_trips() {
        let tile = hills();
        assert_eq!(decode(&encode(&tile)), Ok(tile));
    }

    #[test]
    fn ground_cover_round_trips_and_changes_no_tile_without_it() {
        let bare = hills();
        let ground = (0..GRID * GRID).map(|n| if bare.water[n] > 0 { 0 } else { (n * 7 % 49) as u8 }).collect();
        let covered = Tile { ground, ..bare.clone() };
        assert_eq!((encode(&bare)[4], encode(&covered)[4]), (VERSION, COVERED));
        assert_eq!(decode(&encode(&covered)), Ok(covered.clone()));
        let file = encode(&covered);
        assert_eq!(decode(&file[..file.len() - 9]), Err(DecodeError::Corrupt));
    }

    #[test]
    fn round_trips_extremes() {
        let id = TileId { level: 0, x: 1, y: 0 };
        let heights = (0..GRID * GRID)
            .map(|n| [i32::MAX, i32::MIN, 0, -1][n % 4])
            .collect();
        let water = (0..GRID * GRID).map(|n| [0, 255, 1, 254][n % 4]).collect();
        // Whatever the step, the heights come back as they were held.
        let mut tile = Tile { id, heights, water, ground: Vec::new(), step: 31 };
        tile.quantise();
        assert_eq!(decode(&encode(&tile)), Ok(tile));
    }

    #[test]
    fn smooth_terrain_packs_small() {
        let bytes = encode(&hills()).len();
        assert!(bytes < GRID * GRID, "{bytes} bytes for {} samples", GRID * GRID);
    }

    #[test]
    fn rejects_other_files() {
        assert_eq!(decode(b"not a tile at all"), Err(DecodeError::NotATile));
        let mut file = encode(&hills());
        file[4] = 9;
        assert_eq!(decode(&file), Err(DecodeError::UnsupportedVersion(9)));
        let good = encode(&hills());
        assert_eq!(decode(&good[..good.len() / 2]), Err(DecodeError::Corrupt));
    }
}
