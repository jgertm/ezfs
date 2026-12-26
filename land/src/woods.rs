//! The floor of the woods: what the ground between the trees is like. The
//! satellite's points are too far apart to tell a wood from the dry grass
//! beside it. landmark/vegetation/floor.rs makes the file and gives its
//! format.
use std::path::Path;

use land::SIDE;
use terrain::TileId;

/// Litter and low growth in the shade of the crowns, dark enough for the
/// terrain's shader to draw it as a canopy from afar (`land`, terrain.wgsl).
/// ESTIMATE.
pub const FLOOR: [f64; 3] = [0.031, 0.037, 0.018];

#[derive(Default)]
pub struct Woods {
    south: f64,
    west: f64,
    side: f64,
    columns: usize,
    shares: Vec<u8>,
}

pub fn read(path: &Path) -> Result<Woods, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let wrong = || format!("{}: not the floor of the woods", path.display());
    let (head, shares) = bytes.split_at_checked(32).ok_or_else(wrong)?;
    let degrees = |n: usize| f64::from_le_bytes(head[8 * n..][..8].try_into().unwrap());
    let count = |n: usize| u32::from_le_bytes(head[24 + 4 * n..][..4].try_into().unwrap()) as usize;
    if shares.len() != count(0) * count(1) || degrees(2) <= 0.0 {
        return Err(wrong());
    }
    Ok(Woods { south: degrees(0), west: degrees(1), side: degrees(2), columns: count(0), shares: shares.to_vec() })
}

impl Woods {
    fn at(&self, row: i64, column: i64) -> f64 {
        let (Ok(row), Ok(column)) = (usize::try_from(row), usize::try_from(column)) else { return 0.0 };
        if column >= self.columns { 0.0 } else { self.shares.get(row * self.columns + column).map_or(0.0, |&s| f64::from(s) / 255.0) }
    }

    /// The share of wood about a place, over a square of `spacing` degrees or
    /// of the file's own: a function of the place alone, so that two tiles
    /// have it alike on their edge.
    fn share(&self, lat: f64, lon: f64, spacing: f64) -> f64 {
        let along = |v: f64, first: f64| {
            let (middle, half) = ((v - first) / self.side, 0.5 * (spacing / self.side).max(1.0));
            let (from, to) = (middle - half, middle + half);
            (from.floor() as i64..to.ceil() as i64).map(move |n| (n, (to.min(n as f64 + 1.0) - from.max(n as f64)).max(0.0) / (2.0 * half))).collect::<Vec<_>>()
        };
        let columns = along(lon, self.west);
        along(lat, self.south).into_iter().map(|(row, high)| high * columns.iter().map(|&(column, wide)| wide * self.at(row, column)).sum::<f64>()).sum()
    }

    pub fn tile_cover(&self, id: TileId) -> Vec<f64> {
        if self.shares.is_empty() {
            return vec![0.0; SIDE * SIDE];
        }
        let spacing = id.size() / (SIDE - 1) as f64;
        (0..SIDE * SIDE).map(|n| self.share(id.south() + (n / SIDE) as f64 * spacing, id.west() + (n % SIDE) as f64 * spacing, spacing)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_is_the_mean_over_its_square() {
        let woods = Woods { south: 37.0, west: -122.0, side: 0.01, columns: 4, shares: (0..16).map(|n| if n % 4 < 2 { 255 } else { 0 }).collect() };
        for (lon, spacing, share) in [(-121.99, 0.01, 1.0), (-121.98, 0.01, 0.5), (-121.98, 0.04, 0.5), (-121.97, 0.02, 0.0), (-121.9, 0.01, 0.0)] {
            assert!((woods.share(37.02, lon, spacing) - share).abs() < 1e-6, "at {lon} over {spacing}");
        }
    }
}
