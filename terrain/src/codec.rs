//! The tile file format.
//!
//! A 20-byte header, then two packed planes:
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
//! First the heights, then the water fractions, each packed as described
//! in `pack`. Nothing is lost beyond the quantisation already in `Tile`.

use std::fmt;

use crate::address::TileId;
use crate::pack::{pack, unpack};
use crate::tile::{GRID, Tile};

const MAGIC: &[u8; 4] = b"FSTT";
const VERSION: u8 = 2;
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

pub fn encode(tile: &Tile) -> Vec<u8> {
    let mut file = Vec::new();
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&[VERSION, tile.id.level]);
    file.extend_from_slice(&(GRID as u16).to_le_bytes());
    file.extend_from_slice(&tile.id.x.to_le_bytes());
    file.extend_from_slice(&tile.id.y.to_le_bytes());
    let heights = pack(&tile.heights, GRID);
    let water: Vec<i32> = tile.water.iter().map(|&w| w as i32).collect();
    file.extend_from_slice(&(heights.len() as u32).to_le_bytes());
    file.extend_from_slice(&heights);
    file.extend_from_slice(&pack(&water, GRID));
    file
}

pub fn decode(file: &[u8]) -> Result<Tile, DecodeError> {
    if file.len() < HEADER || &file[..4] != MAGIC {
        return Err(DecodeError::NotATile);
    }
    if file[4] != VERSION {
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
    if file.len() < water_at {
        return Err(DecodeError::Corrupt);
    }
    let heights = unpack(&file[HEADER..water_at], GRID, GRID * GRID).ok_or(DecodeError::Corrupt)?;
    let water = unpack(&file[water_at..], GRID, GRID * GRID)
        .ok_or(DecodeError::Corrupt)?
        .into_iter()
        .map(|w| u8::try_from(w).map_err(|_| DecodeError::Corrupt))
        .collect::<Result<_, _>>()?;
    Ok(Tile { id, heights, water })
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
    fn round_trips_extremes() {
        let id = TileId { level: 0, x: 1, y: 0 };
        let heights = (0..GRID * GRID)
            .map(|n| [i32::MAX, i32::MIN, 0, -1][n % 4])
            .collect();
        let water = (0..GRID * GRID).map(|n| [0, 255, 1, 254][n % 4]).collect();
        let tile = Tile { id, heights, water };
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
