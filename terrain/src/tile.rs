//! One tile's heights.

use crate::address::TileId;

/// Samples along each side of a tile.
pub const GRID: usize = 257;

/// Heights are stored as whole multiples of this, m. The same everywhere,
/// so a sample shared by two tiles is stored identically in both.
pub const QUANTUM: f64 = 0.125;

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub id: TileId,
    /// Heights above the ellipsoid in units of `QUANTUM`, row by row from the
    /// south edge, each row west to east. `GRID * GRID` of them.
    pub heights: Vec<i32>,
    /// How much of the ground around each sample is water, from 0 for
    /// none to 255 for all, in the same order as the heights. Where it
    /// is water, the height is that of the water's surface.
    pub water: Vec<u8>,
}

impl Tile {
    /// Builds a tile from heights in metres and the fraction of water
    /// at each sample, from 0 to 1.
    pub fn new(
        id: TileId,
        metres: impl IntoIterator<Item = f32>,
        water: impl IntoIterator<Item = f32>,
    ) -> Tile {
        let heights: Vec<i32> = metres
            .into_iter()
            .map(|m| (m as f64 / QUANTUM).round() as i32)
            .collect();
        let water: Vec<u8> = water
            .into_iter()
            .map(|w| (w.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect();
        assert_eq!(heights.len(), GRID * GRID, "a tile is {GRID} samples square");
        assert_eq!(water.len(), GRID * GRID, "a tile is {GRID} samples square");
        Tile { id, heights, water }
    }

    /// Builds a tile of dry land from heights in metres.
    pub fn from_metres(id: TileId, metres: impl IntoIterator<Item = f32>) -> Tile {
        Tile::new(id, metres, std::iter::repeat_n(0.0, GRID * GRID))
    }

    /// Fraction of water at grid sample (column `i`, row `j`), 0 to 1.
    pub fn water_at(&self, i: usize, j: usize) -> f64 {
        self.water[j * GRID + i] as f64 / 255.0
    }

    /// Height of grid sample (column `i`, row `j`), m.
    pub fn at(&self, i: usize, j: usize) -> f64 {
        self.heights[j * GRID + i] as f64 * QUANTUM
    }

    /// Lowest and highest heights in the tile, m.
    pub fn range(&self) -> (f64, f64) {
        let (low, high) = self
            .heights
            .iter()
            .fold((i32::MAX, i32::MIN), |(low, high), &h| (low.min(h), high.max(h)));
        (low as f64 * QUANTUM, high as f64 * QUANTUM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tile whose height rises one metre per column and ten per row.
    fn ramp() -> Tile {
        let id = TileId { level: 13, x: 2634, y: 5800 };
        Tile::from_metres(
            id,
            (0..GRID * GRID).map(|n| (n % GRID) as f32 + 10.0 * (n / GRID) as f32),
        )
    }

    #[test]
    fn knows_its_range() {
        assert_eq!(ramp().range(), (0.0, 2816.0));
    }
}
