//! A geoid model: the height of mean sea level above the ellipsoid,
//! everywhere on earth.
//!
//! Sea level is not the ellipsoid. It follows the earth's gravity field,
//! and sits anywhere from about 105 m below the WGS 84 ellipsoid (south
//! of India) to 85 m above it (near New Guinea). Terrain heights and
//! positions are relative to the ellipsoid; anything that means altitude
//! above sea level has to subtract this.
//!
//! The model is a grid of heights at whole fractions of a degree, covering
//! the globe. The file is a 8-byte header and then the grid, packed as
//! described in `pack`:
//!
//! | bytes | content                                  |
//! |-------|------------------------------------------|
//! | 4     | magic, "FSGD"                            |
//! | 1     | format version                           |
//! | 1     | unused                                   |
//! | 2     | grid cells per degree, little endian     |
//!
//! The same grid is also cut into tiles of `TILE` degrees, a file each
//! (`Geoid::tile`), so that a start takes only the tiles about it
//! (`Geoid::empty`, `Geoid::insert`). A tile has the nodes on all four
//! of its edges, which it shares with its neighbours. Its file is a
//! 10-byte header and then its nodes, packed likewise:
//!
//! | bytes | content                                  |
//! |-------|------------------------------------------|
//! | 4     | magic, "FSGT"                            |
//! | 1     | format version                           |
//! | 1     | unused                                   |
//! | 2     | grid cells per degree, little endian     |
//! | 1     | row of tiles, from the south pole        |
//! | 1     | column of tiles, from 180 west           |

use terrain_format::{DecodeError, pack, unpack};

const MAGIC: &[u8; 4] = b"FSGD";
const VERSION: u8 = 1;
const HEADER: usize = 8;
const TILE_MAGIC: &[u8; 4] = b"FSGT";
const TILE_HEADER: usize = 10;

/// The file beside the tiles that holds the label of each, as
/// `{"tiles":"<labels>"}`: `LABEL` hex digits a tile in the order of
/// `TileId::all`, the first 8 bytes of the SHA-256 of the tile's file.
/// A page asks for a tile by its label, as it does for a terrain tile
/// (`?v=`).
pub const TILES_INDEX: &str = "index.json";
/// The hex digits of a tile's label in `TILES_INDEX`.
pub const LABEL: usize = 16;

/// The label of a tile in the labels of `TILES_INDEX`.
pub fn label(labels: &str, id: TileId) -> Option<&str> {
    let at = (id.row as usize * TILE_COLUMNS + id.column as usize) * LABEL;
    labels.get(at..at + LABEL)
}

/// The side of a tile of the model, degrees.
pub const TILE: usize = 10;
/// The rows and columns of tiles that cover the globe.
pub const TILE_ROWS: usize = 180 / TILE;
pub const TILE_COLUMNS: usize = 360 / TILE;

/// A tile of the model: its row from the south pole and its column
/// from 180 west.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    pub row: u8,
    pub column: u8,
}

impl TileId {
    /// Every tile, row by row.
    pub fn all() -> impl Iterator<Item = TileId> {
        (0..TILE_ROWS).flat_map(|row| (0..TILE_COLUMNS).map(move |column| TileId { row: row as u8, column: column as u8 }))
    }

    /// The tile a latitude and longitude, degrees, are in.
    pub fn at(lat: f64, lon: f64) -> TileId {
        let row = (((lat + 90.0) / TILE as f64) as usize).min(TILE_ROWS - 1);
        let column = (((lon + 180.0).rem_euclid(360.0) / TILE as f64) as usize).min(TILE_COLUMNS - 1);
        TileId { row: row as u8, column: column as u8 }
    }

    /// The tiles any point within `reach` degrees of arc of a latitude
    /// and longitude, degrees, can be in, and never fewer than the tile
    /// there and the eight about it. Towards a pole a degree of arc is
    /// more of longitude: every column of a row that near one.
    pub fn about(lat: f64, lon: f64, reach: f64) -> Vec<TileId> {
        let side = TILE as f64;
        let here = TileId::at(lat, lon);
        let south = (((lat - reach + 90.0) / side).floor().max(0.0) as usize).min(here.row.saturating_sub(1) as usize);
        let north = (((lat + reach + 90.0) / side).floor().max(0.0) as usize).min(TILE_ROWS - 1).max((here.row as usize + 1).min(TILE_ROWS - 1));
        let mut tiles = Vec::new();
        for row in south..=north {
            // The row's edge nearest a pole, where a degree of arc is
            // the most degrees of longitude.
            let (low, high) = (row as f64 * side - 90.0, (row + 1) as f64 * side - 90.0);
            let polar = low.abs().max(high.abs()).min(90.0);
            let across = reach / polar.to_radians().cos().max(1e-9);
            let columns = if across >= 180.0 - side { TILE_COLUMNS as i64 / 2 } else { ((across / side).ceil() as i64).max(1) };
            let (first, last) = if columns >= TILE_COLUMNS as i64 / 2 { (0, TILE_COLUMNS as i64 - 1) } else { (here.column as i64 - columns, here.column as i64 + columns) };
            for column in first..=last {
                tiles.push(TileId { row: row as u8, column: column.rem_euclid(TILE_COLUMNS as i64) as u8 });
            }
        }
        tiles
    }

    /// The tile's file's name.
    pub fn name(self) -> String {
        format!("{:02}_{:02}.geoid", self.row, self.column)
    }
}

/// Geoid heights are stored as whole multiples of this, m. Sea level is
/// never more than about 110 m from the ellipsoid, so 16 bits are plenty.
const QUANTUM: f64 = 0.01;

#[derive(Clone, Debug, PartialEq)]
pub struct Geoid {
    cells_per_degree: usize,
    /// Heights in units of `QUANTUM`, row by row from the south pole to
    /// the north pole, each row from 180 west eastward. Rows include both
    /// poles; columns stop one short of repeating 180 west.
    heights: Vec<i16>,
    /// Whether each tile's nodes are there, row by row: all of them for
    /// a model read whole.
    there: Vec<bool>,
}

impl Geoid {
    fn columns(cells_per_degree: usize) -> usize {
        360 * cells_per_degree
    }

    fn rows(cells_per_degree: usize) -> usize {
        180 * cells_per_degree + 1
    }

    /// Builds a model by asking for the height in metres at each grid
    /// node's latitude and longitude in degrees.
    pub fn from_fn(cells_per_degree: usize, height: impl Fn(f64, f64) -> f64) -> Geoid {
        let step = 1.0 / cells_per_degree as f64;
        let heights = (0..Geoid::rows(cells_per_degree))
            .flat_map(|row| (0..Geoid::columns(cells_per_degree)).map(move |col| (row, col)))
            .map(|(row, col)| {
                let metres = height(row as f64 * step - 90.0, col as f64 * step - 180.0);
                (metres / QUANTUM).round() as i16
            })
            .collect();
        Geoid {
            cells_per_degree,
            heights,
            there: vec![true; TILE_ROWS * TILE_COLUMNS],
        }
    }

    /// A model with none of its tiles (`insert`).
    pub fn empty(cells_per_degree: usize) -> Geoid {
        Geoid {
            cells_per_degree,
            heights: vec![0; Geoid::columns(cells_per_degree) * Geoid::rows(cells_per_degree)],
            there: vec![false; TILE_ROWS * TILE_COLUMNS],
        }
    }

    /// Whether a tile's nodes are there.
    pub fn has(&self, tile: TileId) -> bool {
        self.there[tile.row as usize * TILE_COLUMNS + tile.column as usize]
    }

    /// How many tiles are there.
    pub fn tiles(&self) -> usize {
        self.there.iter().filter(|&&there| there).count()
    }

    /// Whether every tile is there.
    pub fn whole(&self) -> bool {
        self.there.iter().all(|&there| there)
    }

    /// Height of sea level above the ellipsoid at a latitude and longitude
    /// in degrees, m. Interpolated between the surrounding grid nodes.
    /// Panics where the tile has not come: there is no sea level to give,
    /// and whoever asks has to wait for it (`has`).
    pub fn height(&self, lat: f64, lon: f64) -> f64 {
        let (column, row) = (self.column(lon), self.row(lat));
        let side = TILE * self.cells_per_degree;
        assert!(self.there[row.0 / side * TILE_COLUMNS + column.0 / side], "sea level asked for at {lat}, {lon}, where the geoid's tile has not come");
        self.between(column, row)
    }

    /// `height` where the tile is there.
    pub fn height_if_there(&self, lat: f64, lon: f64) -> Option<f64> {
        self.has(TileId::at(lat, lon)).then(|| self.between(self.column(lon), self.row(lat)))
    }

    /// A model with one tile, from its file, on that file's grid.
    pub fn of_tile(file: &[u8]) -> Result<Geoid, DecodeError> {
        if file.len() < TILE_HEADER || &file[..4] != TILE_MAGIC {
            return Err(DecodeError::NotAGeoid);
        }
        let cells_per_degree = u16::from_le_bytes([file[6], file[7]]) as usize;
        if cells_per_degree == 0 {
            return Err(DecodeError::Corrupt);
        }
        let mut geoid = Geoid::empty(cells_per_degree);
        geoid.insert(file)?;
        Ok(geoid)
    }

    /// The nodes of a tile: where it begins on the grid, and how many
    /// to a side.
    fn nodes(&self, tile: TileId) -> (usize, usize, usize) {
        let side = TILE * self.cells_per_degree;
        (tile.row as usize * side, tile.column as usize * side, side + 1)
    }

    /// A tile's file.
    pub fn tile(&self, tile: TileId) -> Vec<u8> {
        let (row, column, side) = self.nodes(tile);
        let columns = Geoid::columns(self.cells_per_degree);
        let heights: Vec<i32> = (0..side).flat_map(|j| (0..side).map(move |i| (j, i))).map(|(j, i)| self.heights[(row + j) * columns + (column + i) % columns] as i32).collect();
        let mut file = Vec::new();
        file.extend_from_slice(TILE_MAGIC);
        file.extend_from_slice(&[VERSION, 0]);
        file.extend_from_slice(&(self.cells_per_degree as u16).to_le_bytes());
        file.extend_from_slice(&[tile.row, tile.column]);
        file.extend_from_slice(&pack(&heights, side));
        file
    }

    /// Takes a tile's nodes from its file (`tile`), and says which.
    pub fn insert(&mut self, file: &[u8]) -> Result<TileId, DecodeError> {
        if file.len() < TILE_HEADER || &file[..4] != TILE_MAGIC {
            return Err(DecodeError::NotAGeoid);
        }
        if file[4] != VERSION {
            return Err(DecodeError::UnsupportedVersion(file[4]));
        }
        let tile = TileId { row: file[8], column: file[9] };
        if u16::from_le_bytes([file[6], file[7]]) as usize != self.cells_per_degree || tile.row as usize >= TILE_ROWS || tile.column as usize >= TILE_COLUMNS {
            return Err(DecodeError::Corrupt);
        }
        let (row, column, side) = self.nodes(tile);
        let columns = Geoid::columns(self.cells_per_degree);
        let heights = unpack(&file[TILE_HEADER..], side, side * side).ok_or(DecodeError::Corrupt)?;
        for (n, height) in heights.into_iter().enumerate() {
            self.heights[(row + n / side) * columns + (column + n % side) % columns] = i16::try_from(height).map_err(|_| DecodeError::Corrupt)?;
        }
        self.there[tile.row as usize * TILE_COLUMNS + tile.column as usize] = true;
        Ok(tile)
    }

    /// Where a longitude in degrees is on the grid: the column west of
    /// it, and how far past it, 0 to 1. For `between`: the same for
    /// every point of a meridian.
    pub fn column(&self, lon: f64) -> (usize, f64) {
        let u = (lon + 180.0).rem_euclid(360.0) * self.cells_per_degree as f64;
        let i = (u as usize).min(Geoid::columns(self.cells_per_degree) - 1);
        (i, u - i as f64)
    }

    /// Where a latitude in degrees is on the grid: the row south of it,
    /// and how far past it, 0 to 1. The same for every point of a
    /// parallel.
    pub fn row(&self, lat: f64) -> (usize, f64) {
        let rows = Geoid::rows(self.cells_per_degree);
        let v = ((lat + 90.0) * self.cells_per_degree as f64).clamp(0.0, (rows - 1) as f64);
        let j = (v as usize).min(rows - 2);
        (j, v - j as f64)
    }

    /// `height` at a `column` and a `row`.
    pub fn between(&self, column: (usize, f64), (j, fv): (usize, f64)) -> f64 {
        self.on_row(column, j) * (1.0 - fv) + self.on_row(column, j + 1) * fv
    }

    /// `height` at a `column` on a row of the grid: for `between`, and
    /// the same for every parallel between two rows.
    pub fn on_row(&self, (i, fu): (usize, f64), j: usize) -> f64 {
        let columns = Geoid::columns(self.cells_per_degree);
        // Longitude wraps around; the last column's eastern neighbour is
        // the first.
        let at = |i: usize| self.heights[j * columns + i % columns] as f64 * QUANTUM;
        at(i) * (1.0 - fu) + at(i + 1) * fu
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut file = Vec::new();
        file.extend_from_slice(MAGIC);
        file.extend_from_slice(&[VERSION, 0]);
        file.extend_from_slice(&(self.cells_per_degree as u16).to_le_bytes());
        let heights: Vec<i32> = self.heights.iter().map(|&h| h as i32).collect();
        file.extend_from_slice(&pack(&heights, Geoid::columns(self.cells_per_degree)));
        file
    }

    pub fn decode(file: &[u8]) -> Result<Geoid, DecodeError> {
        if file.len() < HEADER || &file[..4] != MAGIC {
            return Err(DecodeError::NotAGeoid);
        }
        if file[4] != VERSION {
            return Err(DecodeError::UnsupportedVersion(file[4]));
        }
        let cells_per_degree = u16::from_le_bytes([file[6], file[7]]) as usize;
        if cells_per_degree == 0 {
            return Err(DecodeError::Corrupt);
        }
        let columns = Geoid::columns(cells_per_degree);
        let heights = unpack(&file[HEADER..], columns, columns * Geoid::rows(cells_per_degree))
            .ok_or(DecodeError::Corrupt)?
            .into_iter()
            .map(|h| i16::try_from(h).map_err(|_| DecodeError::Corrupt))
            .collect::<Result<_, _>>()?;
        Ok(Geoid {
            cells_per_degree,
            heights,
            there: vec![true; TILE_ROWS * TILE_COLUMNS],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A smooth made-up geoid that varies with both coordinates.
    fn model() -> Geoid {
        Geoid::from_fn(2, |lat, lon| {
            60.0 * lat.to_radians().sin() * (2.0 * lon.to_radians()).cos() - 20.0
        })
    }

    #[test]
    fn round_trips() {
        let geoid = model();
        assert_eq!(Geoid::decode(&geoid.encode()), Ok(geoid));
    }

    #[test]
    fn interpolates_and_wraps() {
        let geoid = model();
        let exact = |lat: f64, lon: f64| {
            60.0 * lat.to_radians().sin() * (2.0 * lon.to_radians()).cos() - 20.0
        };
        for (lat, lon) in [(37.46, -122.11), (-33.9, 151.2), (89.9, 10.0), (-90.0, 0.0), (12.3, 179.9)] {
            let found = geoid.height(lat, lon);
            assert!((found - exact(lat, lon)).abs() < 0.05, "{lat} {lon}: {found}");
        }
        // The same meridian by either name, and across the seam.
        assert_eq!(geoid.height(10.0, 180.0), geoid.height(10.0, -180.0));
        assert!((geoid.height(10.0, 179.99) - geoid.height(10.0, -179.99)).abs() < 0.05);
    }

    /// Every tile put into an empty model makes the whole one, node for
    /// node; before a tile has come its sea level is not to be had.
    #[test]
    fn the_tiles_make_the_whole() {
        let whole = model();
        let mut made = Geoid::empty(2);
        assert!(!made.whole() && !made.has(TileId::at(37.0, -122.0)));
        assert!(std::panic::catch_unwind(|| Geoid::empty(2).height(37.0, -122.0)).is_err());
        for id in TileId::all() {
            assert_eq!(made.insert(&whole.tile(id)), Ok(id));
            assert!(made.has(id));
        }
        assert!(made.whole());
        assert_eq!(made, whole);
        assert_eq!(made.insert(b"FSGDxxxxxxxxxx"), Err(DecodeError::NotAGeoid));
    }

    #[test]
    fn the_tiles_about_a_point_hold_all_within_reach() {
        // The tile and the eight about it, at the least.
        let near = TileId::about(37.46, -122.11, 0.5);
        assert_eq!(near.len(), 9);
        assert!(near.contains(&TileId { row: 12, column: 5 }) && near.contains(&TileId { row: 11, column: 4 }) && near.contains(&TileId { row: 13, column: 6 }));
        // Across the seam at 180.
        assert!(TileId::about(0.5, 179.5, 1.0).contains(&TileId { row: 9, column: 0 }));
        // Every point within reach is in one of them, by brute force.
        for (lat, lon, reach) in [(37.0, -122.0, 12.0), (-33.9, 151.2, 25.0), (84.0, 10.0, 8.0), (-89.0, 0.0, 3.0), (5.0, -179.0, 31.0)] {
            let tiles = TileId::about(lat, lon, reach);
            let unit = |lat: f64, lon: f64| {
                let (lat, lon) = (lat.to_radians(), lon.to_radians());
                [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()]
            };
            let from = unit(lat, lon);
            for j in -180..=180 {
                for i in -360..720 {
                    let (at_lat, at_lon) = (j as f64 * 0.5, i as f64 * 0.5 - 180.0);
                    let to = unit(at_lat, at_lon);
                    let arc = (from[0] * to[0] + from[1] * to[1] + from[2] * to[2]).clamp(-1.0, 1.0).acos().to_degrees();
                    if arc <= reach {
                        assert!(tiles.contains(&TileId::at(at_lat, at_lon)), "{at_lat}, {at_lon} is {arc} degrees from {lat}, {lon} and not among its tiles");
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_other_files() {
        assert_eq!(Geoid::decode(b"FSTTxxxxxxxx"), Err(DecodeError::NotAGeoid));
    }
}
