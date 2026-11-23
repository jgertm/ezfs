//! The tile file format.
//!
//! A 16-byte header, then a zlib stream:
//!
//! | bytes | content                         |
//! |-------|---------------------------------|
//! | 4     | magic, "FSTT"                   |
//! | 1     | format version                  |
//! | 1     | level                           |
//! | 2     | samples per side, little endian |
//! | 4     | x, little endian                |
//! | 4     | y, little endian                |
//!
//! The stream holds the heights, packed as described in `pack`. Nothing
//! is lost beyond the quantisation already in `Tile`.

use std::fmt;

use crate::address::TileId;
use crate::pack::{pack, unpack};
use crate::tile::{GRID, Tile};

const MAGIC: &[u8; 4] = b"FSTT";
const VERSION: u8 = 1;
const HEADER: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    NotATile,
    NotAGeoid,
    UnsupportedVersion(u8),
    UnsupportedGrid(u16),
    Corrupt,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            DecodeError::NotATile => write!(f, "not a terrain tile"),
            DecodeError::NotAGeoid => write!(f, "not a geoid model"),
            DecodeError::UnsupportedVersion(v) => write!(f, "unsupported tile format version {v}"),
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
    file.extend_from_slice(&pack(&tile.heights, GRID));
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

    let heights = unpack(&file[HEADER..], GRID, GRID * GRID).ok_or(DecodeError::Corrupt)?;
    Ok(Tile { id, heights })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hills() -> Tile {
        let id = TileId { level: 13, x: 2634, y: 5800 };
        Tile::from_metres(
            id,
            (0..GRID * GRID).map(|n| {
                let (x, y) = ((n % GRID) as f32, (n / GRID) as f32);
                400.0 + 300.0 * (x / 40.0).sin() * (y / 55.0).cos() - 2.0 * y
            }),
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
        let tile = Tile { id, heights };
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
