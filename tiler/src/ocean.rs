//! Which cells of a global relief model are open ocean.
//!
//! A relief model gives the sea floor under the oceans, but what an
//! aircraft meets there is the surface. Depth alone cannot tell the two
//! apart: Death Valley and the shore of the Dead Sea are dry land below
//! sea level. Connection can: the ocean is every cell at or below sea
//! level that can be reached from the open sea through other such cells.
//! Basins below sea level that are cut off from it stay as they are.

use std::fs;
use std::path::Path;

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::decompress_to_vec_zlib;

use crate::source::Grid;

const MAGIC: &[u8; 4] = b"FSOM";

/// Points that are certainly open sea, as (latitude, longitude): the
/// middle of each ocean.
const OPEN_SEA: [(f64, f64); 7] = [
    (0.0, -30.0),
    (30.0, -45.0),
    (0.0, -150.0),
    (0.0, 170.0),
    (-20.0, 80.0),
    (-60.0, 0.0),
    (88.0, 0.0),
];

/// One bit per cell of a grid, row by row.
#[derive(Clone)]
struct Bits {
    width: usize,
    height: usize,
    bytes: Vec<u8>,
}

impl Bits {
    fn new(width: usize, height: usize) -> Bits {
        Bits {
            width,
            height,
            bytes: vec![0; (width * height).div_ceil(8)],
        }
    }

    fn get(&self, col: usize, row: usize) -> bool {
        let n = row * self.width + col;
        self.bytes[n / 8] >> (n % 8) & 1 == 1
    }

    fn set(&mut self, col: usize, row: usize) {
        let n = row * self.width + col;
        self.bytes[n / 8] |= 1 << (n % 8);
    }
}

pub struct OceanMask(Bits);

/// Finds the ocean in a global relief grid whose values are heights
/// above sea level.
pub fn find(grid: &mut Grid) -> Result<OceanMask, String> {
    let mut low = Bits::new(grid.width, grid.height);
    grid.for_each_chunk(|col, row, width, values| {
        for (n, &value) in values.iter().enumerate() {
            if value <= 0.0 {
                low.set(col + n % width, row + n / width);
            }
        }
    })?;

    // Flood fill, a row span at a time. Cells touching at a corner count
    // as connected, so that straits a single cell wide stay open, and the
    // grid's east and west edges are neighbours.
    let (width, height) = (grid.width, grid.height);
    let mut ocean = Bits::new(width, height);
    let mut pending: Vec<(usize, usize)> = OPEN_SEA
        .iter()
        .map(|&(lat, lon)| grid.nearest(lat, lon))
        .collect();
    while let Some((col, row)) = pending.pop() {
        if !low.get(col, row) || ocean.get(col, row) {
            continue;
        }
        let open = |col: usize, ocean: &Bits| low.get(col, row) && !ocean.get(col, row);
        let mut west = col;
        while west > 0 && open(west - 1, &ocean) {
            west -= 1;
        }
        let mut east = col;
        while east + 1 < width && open(east + 1, &ocean) {
            east += 1;
        }
        for col in west..=east {
            ocean.set(col, row);
        }
        // Carry on from the cells next to the span: above and below it,
        // including the corners, and round the antimeridian.
        let reach = (west + width - 1)..=(east + width + 1);
        let neighbours = [row.checked_sub(1), (row + 1 < height).then_some(row + 1)];
        for next in neighbours.into_iter().flatten() {
            let mut in_run = false;
            for col in reach.clone().map(|col| col % width) {
                let fresh = low.get(col, next) && !ocean.get(col, next);
                if fresh && !in_run {
                    pending.push((col, next));
                }
                in_run = fresh;
            }
        }
        for col in [*reach.start() % width, *reach.end() % width] {
            pending.push((col, row));
        }
    }
    Ok(OceanMask(ocean))
}

impl OceanMask {
    pub fn is_ocean(&self, col: usize, row: usize) -> bool {
        self.0.get(col, row)
    }

    pub fn fits(&self, grid: &Grid) -> bool {
        (self.0.width, self.0.height) == (grid.width, grid.height)
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let mut file = Vec::new();
        file.extend_from_slice(MAGIC);
        file.extend_from_slice(&(self.0.width as u32).to_le_bytes());
        file.extend_from_slice(&(self.0.height as u32).to_le_bytes());
        file.extend_from_slice(&compress_to_vec_zlib(&self.0.bytes, 6));
        fs::write(path, file).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn read(path: &Path) -> Result<OceanMask, String> {
        let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let file = fs::read(path).map_err(|e| describe(&e))?;
        if file.len() < 12 || &file[..4] != MAGIC {
            return Err(describe(&"not an ocean mask"));
        }
        let word = |at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
        let (width, height) = (word(4) as usize, word(8) as usize);
        let bytes = decompress_to_vec_zlib(&file[12..]).map_err(|_| describe(&"corrupt"))?;
        if bytes.len() != (width * height).div_ceil(8) {
            return Err(describe(&"corrupt"));
        }
        Ok(OceanMask(Bits {
            width,
            height,
            bytes,
        }))
    }
}
