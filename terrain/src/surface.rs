//! What the ground is between a tile's samples: what the simulator's
//! wheels stand on, and what the build's tools lay things on. The
//! reading side of a tile, apart from its format (`terrain_format`),
//! so that a change to how the ground is read does not cut the terrain
//! again: the tiler links the format alone.

use crate::{GRID, Tile};

/// The ground of a tile at a latitude and longitude, in degrees.
pub trait Surface {
    /// Height above the ellipsoid, m: on the triangles the page draws
    /// the tile with at full detail, two to a cell, split by the
    /// diagonal from its south-west corner to its north-east
    /// (`render::terrain::indices`), so that what the wheels stand on is
    /// the ground drawn and what is laid on it (an airport's pavement,
    /// `landmark_paving`). Points outside the tile take the value at
    /// the nearest edge.
    ///
    /// The page's triangles are flat in earth-centred axes and these are
    /// flat in latitude, longitude and height; across a cell of the
    /// finest tiles, 10 m, the two differ by the ellipsoid's sagitta,
    /// (10 m)² / 8R, a few micrometres.
    fn height(&self, lat: f64, lon: f64) -> f64;

    /// Fraction of water, 0 to 1, interpolated bilinearly.
    fn water(&self, lat: f64, lon: f64) -> f64;
}

/// Where a coordinate is along a side of a tile that starts at `from`,
/// degrees: the cell, and how far across it, 0 to 1. Outside the tile
/// it is at the nearest edge. A longitude from the tile's west is the
/// same for every point of a meridian, and a latitude from its south
/// for every point of a parallel.
pub fn along(tile: &Tile, from: f64, at: f64) -> (usize, f64) {
    let cells = (GRID - 1) as f64;
    let u = ((at - from) / tile.id.size() * cells).clamp(0.0, cells);
    let i = (u as usize).min(GRID - 2);
    (i, u - i as f64)
}

/// Where a point is in a tile: the cell, and how far across it, east
/// and north, 0 to 1. Points outside the tile are at its nearest edge.
fn cell(tile: &Tile, lat: f64, lon: f64) -> (usize, usize, f64, f64) {
    let ((i, fu), (j, fv)) = (along(tile, tile.id.west(), lon), along(tile, tile.id.south(), lat));
    (i, j, fu, fv)
}

/// `Surface::height` of a tile at a place `along` its west side and a
/// place along its south side.
pub fn height_at(tile: &Tile, (i, fu): (usize, f64), (j, fv): (usize, f64)) -> f64 {
    let (sw, ne) = (tile.at(i, j), tile.at(i + 1, j + 1));
    if fu >= fv {
        // South-east of the diagonal: south-west, south-east, north-east.
        sw + fu * (tile.at(i + 1, j) - sw) + fv * (ne - tile.at(i + 1, j))
    } else {
        // North-west of it: south-west, north-east, north-west.
        sw + fv * (tile.at(i, j + 1) - sw) + fu * (ne - tile.at(i, j + 1))
    }
}

impl Surface for Tile {
    fn height(&self, lat: f64, lon: f64) -> f64 {
        let (i, j, fu, fv) = cell(self, lat, lon);
        height_at(self, (i, fu), (j, fv))
    }

    fn water(&self, lat: f64, lon: f64) -> f64 {
        let (i, j, fu, fv) = cell(self, lat, lon);
        let south = self.water_at(i, j) * (1.0 - fu) + self.water_at(i + 1, j) * fu;
        let north = self.water_at(i, j + 1) * (1.0 - fu) + self.water_at(i + 1, j + 1) * fu;
        south * (1.0 - fv) + north * fv
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TileId;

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
    fn height_is_on_the_drawn_triangles() {
        // One cell raised at its north-east corner: bilinear would give a
        // quarter of it in the middle; the drawn triangles, split from
        // south-west to north-east, give half on the diagonal and nothing
        // south-east of it at its southern edge.
        let id = TileId { level: 13, x: 2634, y: 5800 };
        let raised = (5 + 1) * GRID + (3 + 1);
        let tile = Tile::from_metres(id, (0..GRID * GRID).map(|n| if n == raised { 4.0 } else { 0.0 }));
        let (lat, lon) = tile.id.sample_position(3, 5);
        let (lat2, lon2) = tile.id.sample_position(4, 6);
        let at = |fu: f64, fv: f64| tile.height(lat + fv * (lat2 - lat), lon + fu * (lon2 - lon));
        assert!((at(0.5, 0.5) - 2.0).abs() < 1e-9, "{}", at(0.5, 0.5));
        assert!((at(0.75, 0.25) - 1.0).abs() < 1e-9);
        assert!((at(0.25, 0.75) - 1.0).abs() < 1e-9);
        assert!(at(0.9, 0.0).abs() < 1e-9);
        assert!(at(0.0, 0.9).abs() < 1e-9);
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

}
