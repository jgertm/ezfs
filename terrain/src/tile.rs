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
}

impl Tile {
    /// Builds a tile from heights in metres.
    pub fn from_metres(id: TileId, metres: impl IntoIterator<Item = f32>) -> Tile {
        let heights: Vec<i32> = metres
            .into_iter()
            .map(|m| (m as f64 / QUANTUM).round() as i32)
            .collect();
        assert_eq!(heights.len(), GRID * GRID, "a tile is {GRID} samples square");
        Tile { id, heights }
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

    /// Height at a latitude and longitude in degrees, interpolated between
    /// the surrounding samples. Points outside the tile take the height of
    /// the nearest edge.
    pub fn height(&self, lat: f64, lon: f64) -> f64 {
        let cells = (GRID - 1) as f64;
        let u = ((lon - self.id.west()) / self.id.size() * cells).clamp(0.0, cells);
        let v = ((lat - self.id.south()) / self.id.size() * cells).clamp(0.0, cells);
        let (i, j) = ((u as usize).min(GRID - 2), (v as usize).min(GRID - 2));
        let (fu, fv) = (u - i as f64, v - j as f64);
        let south = self.at(i, j) * (1.0 - fu) + self.at(i + 1, j) * fu;
        let north = self.at(i, j + 1) * (1.0 - fu) + self.at(i + 1, j + 1) * fu;
        south * (1.0 - fv) + north * fv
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
    fn interpolates_between_samples() {
        let tile = ramp();
        let (lat, lon) = tile.id.sample_position(3, 5);
        assert_eq!(tile.height(lat, lon), 53.0);
        let (lat2, lon2) = tile.id.sample_position(4, 6);
        let middle = tile.height((lat + lat2) / 2.0, (lon + lon2) / 2.0);
        assert!((middle - 58.5).abs() < 1e-6, "{middle}");
    }

    #[test]
    fn clamps_outside_the_tile() {
        let tile = ramp();
        assert_eq!(tile.height(-80.0, -179.0), 0.0);
        assert_eq!(tile.height(80.0, 179.0), 256.0 + 2560.0);
    }

    #[test]
    fn knows_its_range() {
        assert_eq!(ramp().range(), (0.0, 2816.0));
    }
}
