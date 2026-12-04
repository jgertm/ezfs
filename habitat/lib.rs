//! Build-time habitat cover on a shared geographic lattice. Tiles of land
//! color use the same sample coordinates on either side of an edge.
use std::{collections::BTreeMap, fs, path::Path};

pub const SIDE: i32 = 128;
pub const SCALE: f64 = 8192.;
pub const SCRUB: u8 = 1;
pub const GRASS: u8 = 2;
pub const SALT_MARSH: u8 = 3;
pub const FRESH_MARSH: u8 = 4;
pub const RIPARIAN: u8 = 5;
pub const MANAGED: u8 = 6;
pub const HEDGE: u8 = 7;

type Key = (i32, i32);
const CELLS: usize = (SIDE * SIDE) as usize;

#[derive(Default)]
pub struct Cover(BTreeMap<Key, Vec<u8>>);

fn key(row: i32, col: i32) -> Key {
    (row.div_euclid(SIDE), col.div_euclid(SIDE))
}

fn index(row: i32, col: i32) -> usize {
    (row.rem_euclid(SIDE) * SIDE + col.rem_euclid(SIDE)) as usize
}

impl Cover {
    pub fn paint(&mut self, row: i32, start: i32, end: i32, value: u8) {
        let mut col = start;
        while col < end {
            let tile = key(row, col);
            let next = end.min((tile.1 + 1) * SIDE);
            let offset = index(row, col);
            let data = self.0.entry(tile).or_insert_with(|| vec![0; CELLS]);
            for cell in &mut data[offset..offset + (next - col) as usize] {
                *cell = (*cell).max(value);
            }
            col = next;
        }
    }

    pub fn get(&self, row: i32, col: i32) -> u8 {
        self.0
            .get(&key(row, col))
            .map_or(0, |tile| tile[index(row, col)])
    }

    pub fn tiles_mut(&mut self) -> &mut BTreeMap<Key, Vec<u8>> {
        &mut self.0
    }

    pub fn write(mut self, path: &Path) -> Result<(), String> {
        self.0.retain(|_, tile| tile.iter().any(|&cell| cell != 0));
        let mut bytes = b"FSHAB001".to_vec();
        for ((row, col), tile) in self.0 {
            bytes.extend(row.to_le_bytes());
            bytes.extend(col.to_le_bytes());
            bytes.extend(tile);
        }
        fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let Some(payload) = bytes.strip_prefix(b"FSHAB001") else {
            return Err(format!("{}: invalid habitat header", path.display()));
        };
        if payload.len() % (8 + CELLS) != 0 {
            return Err(format!("{}: truncated habitat tile", path.display()));
        }
        Ok(Self(
            payload
                .chunks_exact(8 + CELLS)
                .map(|tile| {
                    let row = i32::from_le_bytes(tile[..4].try_into().unwrap());
                    let col = i32::from_le_bytes(tile[4..8].try_into().unwrap());
                    ((row, col), tile[8..].to_vec())
                })
                .collect(),
        ))
    }

    pub fn reaches(&self, south: f64, west: f64, north: f64, east: f64) -> bool {
        let (lo, hi) = (key(cell(south), cell(west)), key(cell(north), cell(east)));
        self.0
            .range((lo.0, i32::MIN)..=(hi.0, i32::MAX))
            .any(|(&(_, x), _)| (lo.1..=hi.1).contains(&x))
    }
}

pub fn cell(degrees: f64) -> i32 {
    (degrees * SCALE).floor() as i32
}

pub fn degrees(cell: i32) -> f64 {
    (f64::from(cell) + 0.5) / SCALE
}
