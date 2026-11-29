//! Tile addresses and the ground they cover. Angles here are degrees:
//! tile edges are exact binary fractions of a degree.

/// Samples along each side of a tile.
pub const GRID: usize = 257;

/// A tile's place in the quadtree. `x` counts east from the antimeridian
/// and `y` north from the south pole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    pub level: u8,
    pub x: u32,
    pub y: u32,
}

impl TileId {
    /// Side length of a tile at `level`, degrees.
    pub fn size_at(level: u8) -> f64 {
        180.0 / (1u64 << level) as f64
    }

    pub fn size(self) -> f64 {
        TileId::size_at(self.level)
    }

    pub fn west(self) -> f64 {
        self.x as f64 * self.size() - 180.0
    }

    pub fn south(self) -> f64 {
        self.y as f64 * self.size() - 90.0
    }

    /// The tile at `level` containing a point.
    pub fn containing(level: u8, lat: f64, lon: f64) -> TileId {
        let size = TileId::size_at(level);
        let last = |count: u64| (count - 1) as f64;
        TileId {
            level,
            x: ((lon + 180.0) / size).floor().clamp(0.0, last(2 << level)) as u32,
            y: ((lat + 90.0) / size).floor().clamp(0.0, last(1 << level)) as u32,
        }
    }

    /// The tile `levels` levels up that contains this one.
    pub fn ancestor(self, level: u8) -> TileId {
        let up = self.level - level;
        TileId {
            level,
            x: self.x >> up,
            y: self.y >> up,
        }
    }

    pub fn children(self) -> [TileId; 4] {
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| TileId {
            level: self.level + 1,
            x: 2 * self.x + dx,
            y: 2 * self.y + dy,
        })
    }

    /// Every tile at `level` inside this one, south to north, west to east.
    pub fn descendants(self, level: u8) -> impl Iterator<Item = TileId> {
        let span = 1u32 << (level - self.level);
        let (x0, y0) = (self.x * span, self.y * span);
        (0..span).flat_map(move |dy| {
            (0..span).map(move |dx| TileId {
                level,
                x: x0 + dx,
                y: y0 + dy,
            })
        })
    }

    /// Latitude and longitude of grid sample (column `i`, row `j`), with
    /// column 0 on the west edge and row 0 on the south edge.
    /// The distance between neighbouring samples, the shorter way, at the
    /// tile's latitude nearest the equator, m: on a sphere of the WGS 84
    /// ellipsoid's mean radius, R1 (Moritz, "Geodetic Reference System
    /// 1980", 6,371,008.8 m), near enough for choosing a step by.
    pub fn spacing(self) -> f64 {
        const RADIUS: f64 = 6_371_008.8;
        let step = (self.size() / (GRID - 1) as f64).to_radians() * RADIUS;
        let (south, north) = (self.south(), self.south() + self.size());
        let widest = if south <= 0.0 && north >= 0.0 { 0.0 } else { south.abs().min(north.abs()) };
        step * widest.to_radians().cos()
    }

    pub fn sample_position(self, i: usize, j: usize) -> (f64, f64) {
        let step = self.size() / (GRID - 1) as f64;
        (self.south() + j as f64 * step, self.west() + i as f64 * step)
    }

    /// File path of this tile, relative to the directory of its root.
    pub fn path(self) -> String {
        self.file("ter")
    }

    /// File path of what a set with files of another kind holds for
    /// this tile: `<level>/<x>/<y>.<extension>`.
    pub fn file(self, extension: &str) -> String {
        format!("{}/{}/{}.{extension}", self.level, self.x, self.y)
    }

    /// File path of the index page rooted at this tile, beside the
    /// tile's own file.
    pub fn page_path(self) -> String {
        format!("{}/{}/{}.page", self.level, self.x, self.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_nest() {
        let leaf = TileId::containing(13, 37.4611, -122.115);
        let block = leaf.ancestor(8);
        assert_eq!(block, TileId::containing(8, 37.4611, -122.115));
        assert!(block.descendants(13).any(|t| t == leaf));
        assert_eq!(block.descendants(13).count(), 1024);
        assert!(leaf.ancestor(12).children().contains(&leaf));
    }

    #[test]
    fn neighbours_share_edge_samples() {
        let west = TileId { level: 13, x: 2634, y: 5800 };
        let east = TileId { x: west.x + 1, ..west };
        let north = TileId { y: west.y + 1, ..west };
        assert_eq!(west.sample_position(GRID - 1, 7), east.sample_position(0, 7));
        assert_eq!(west.sample_position(7, GRID - 1), north.sample_position(7, 0));
    }

    #[test]
    fn the_world_is_two_tiles_wide() {
        assert_eq!(TileId::containing(0, 10.0, -10.0), TileId { level: 0, x: 0, y: 0 });
        assert_eq!(TileId::containing(0, -10.0, 10.0), TileId { level: 0, x: 1, y: 0 });
        assert_eq!(TileId::containing(1, 90.0, 180.0), TileId { level: 1, x: 3, y: 1 });
    }
}
