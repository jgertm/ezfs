//! Where the water is in a global relief model, and how high its surface.
//!
//! A relief model gives the sea floor and some lake beds; an aircraft
//! meets the surface. This is what to put there instead: the open ocean,
//! at sea level, and the lakes whose beds the model gives, each at its
//! own height. See `ocean` and `lakes` for how they are found.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::decompress_to_vec_zlib;

use crate::lakes::Run;
use crate::ocean::OceanMask;
use crate::source::Grid;

const MAGIC: &[u8; 4] = b"FSWM";

pub struct Water {
    ocean: OceanMask,
    /// Lake cells by row: first and last column, and the surface's height
    /// above sea level, m.
    lakes: HashMap<u32, Vec<(u32, u32, f32)>>,
}

impl Water {
    pub fn new(ocean: OceanMask, lakes: Vec<Run>) -> Water {
        let mut by_row: HashMap<u32, Vec<(u32, u32, f32)>> = HashMap::new();
        for (row, first, last, surface) in lakes {
            by_row.entry(row).or_default().push((first, last, surface));
        }
        Water {
            ocean,
            lakes: by_row,
        }
    }

    pub fn fits(&self, grid: &Grid) -> bool {
        self.ocean.size() == (grid.width, grid.height)
    }

    /// The height above sea level to use for a cell whose relief is
    /// `height`: the water's surface where there is water above it.
    pub fn surface(&self, col: usize, row: usize, height: f32) -> f32 {
        if self.ocean.is_ocean(col, row) {
            return 0.0;
        }
        self.lakes
            .get(&(row as u32))
            .into_iter()
            .flatten()
            .find(|&&(first, last, _)| (first..=last).contains(&(col as u32)))
            .map_or(height, |&(_, _, surface)| height.max(surface))
    }

    /// Whether a cell whose relief is `height` is under water.
    pub fn is_water(&self, col: usize, row: usize, height: f32) -> bool {
        self.ocean.is_ocean(col, row) || self.surface(col, row, height) > height
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let (width, height) = self.ocean.size();
        let ocean = compress_to_vec_zlib(self.ocean.to_bytes(), 6);
        let mut file = Vec::new();
        file.extend_from_slice(MAGIC);
        file.extend_from_slice(&(width as u32).to_le_bytes());
        file.extend_from_slice(&(height as u32).to_le_bytes());
        file.extend_from_slice(&(ocean.len() as u32).to_le_bytes());
        file.extend_from_slice(&ocean);
        let mut rows: Vec<_> = self.lakes.iter().collect();
        rows.sort_by_key(|(row, _)| **row);
        for (row, runs) in rows {
            let mut runs = runs.clone();
            runs.sort_by_key(|run| run.0);
            for (first, last, surface) in runs {
                file.extend_from_slice(&row.to_le_bytes());
                file.extend_from_slice(&first.to_le_bytes());
                file.extend_from_slice(&last.to_le_bytes());
                file.extend_from_slice(&surface.to_le_bytes());
            }
        }
        fs::write(path, file).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn read(path: &Path) -> Result<Water, String> {
        let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let file = fs::read(path).map_err(|e| describe(&e))?;
        if file.len() < 16 || &file[..4] != MAGIC {
            return Err(describe(&"not a water file"));
        }
        let word = |at: usize| u32::from_le_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]);
        let (width, height, ocean_len) = (word(4) as usize, word(8) as usize, word(12) as usize);
        let lakes_at = 16 + ocean_len;
        if file.len() < lakes_at || (file.len() - lakes_at) % 16 != 0 {
            return Err(describe(&"corrupt"));
        }
        let ocean = decompress_to_vec_zlib(&file[16..lakes_at])
            .ok()
            .and_then(|bytes| OceanMask::from_bytes(width, height, bytes))
            .ok_or_else(|| describe(&"corrupt"))?;
        let lakes = (lakes_at..file.len())
            .step_by(16)
            .map(|at| (word(at), word(at + 4), word(at + 8), f32::from_bits(word(at + 12))))
            .collect();
        Ok(Water::new(ocean, lakes))
    }
}
