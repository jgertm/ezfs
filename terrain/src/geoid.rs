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

use crate::codec::DecodeError;
use crate::pack::{pack, unpack};

const MAGIC: &[u8; 4] = b"FSGD";
const VERSION: u8 = 1;
const HEADER: usize = 8;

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
        }
    }

    /// Height of sea level above the ellipsoid at a latitude and longitude
    /// in degrees, m. Interpolated between the surrounding grid nodes.
    pub fn height(&self, lat: f64, lon: f64) -> f64 {
        self.between(self.column(lon), self.row(lat))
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

    #[test]
    fn rejects_other_files() {
        assert_eq!(Geoid::decode(b"FSTTxxxxxxxx"), Err(DecodeError::NotAGeoid));
    }
}
