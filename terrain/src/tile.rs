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

    /// Interpolates a per-sample quantity at a latitude and longitude in
    /// degrees. Points outside the tile take the value at the nearest
    /// edge.
    fn interpolate(&self, lat: f64, lon: f64, at: impl Fn(usize, usize) -> f64) -> f64 {
        let cells = (GRID - 1) as f64;
        let u = ((lon - self.id.west()) / self.id.size() * cells).clamp(0.0, cells);
        let v = ((lat - self.id.south()) / self.id.size() * cells).clamp(0.0, cells);
        let (i, j) = ((u as usize).min(GRID - 2), (v as usize).min(GRID - 2));
        let (fu, fv) = (u - i as f64, v - j as f64);
        let south = at(i, j) * (1.0 - fu) + at(i + 1, j) * fu;
        let north = at(i, j + 1) * (1.0 - fu) + at(i + 1, j + 1) * fu;
        south * (1.0 - fv) + north * fv
    }

    /// Height at a latitude and longitude in degrees, m.
    pub fn height(&self, lat: f64, lon: f64) -> f64 {
        self.interpolate(lat, lon, |i, j| self.at(i, j))
    }

    /// Fraction of water at a latitude and longitude in degrees, 0 to 1.
    pub fn water(&self, lat: f64, lon: f64) -> f64 {
        self.interpolate(lat, lon, |i, j| self.water_at(i, j))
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
    fn interpolates_water() {
        let id = TileId { level: 13, x: 2634, y: 5800 };
        // Water in the western half.
        let tile = Tile::new(
            id,
            std::iter::repeat_n(0.0, GRID * GRID),
            (0..GRID * GRID).map(|n| if n % GRID < GRID / 2 { 1.0 } else { 0.0 }),
        );
        let (lat, west) = id.sample_position(10, 40);
        let (_, east) = id.sample_position(GRID - 10, 40);
        assert_eq!(tile.water(lat, west), 1.0);
        assert_eq!(tile.water(lat, east), 0.0);
        let (_, a) = id.sample_position(GRID / 2 - 1, 40);
        let (_, b) = id.sample_position(GRID / 2, 40);
        assert!((tile.water(lat, (a + b) / 2.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn knows_its_range() {
        assert_eq!(ramp().range(), (0.0, 2816.0));
    }
}
