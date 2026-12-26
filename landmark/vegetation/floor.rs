//! How much of the ground is the floor of a wood: what the land's colour
//! (`//land`) takes from the map of the woods. The file has the latitude and
//! the longitude of its south-west corner and the side of a square, degrees
//! (three f64), its columns and rows (two u32), all little-endian, and the
//! share of each square in 255ths, by rows from the south.
use std::fs;
use std::path::PathBuf;

use clap::Args;

use crate::kinds::{Growth, Woods};

/// Writes how much of the ground is the floor of a wood.
#[derive(Args)]
pub struct Floor {
    #[arg(long, value_delimiter = ',')]
    landfire: Vec<PathBuf>,
    #[arg(long)]
    woods: PathBuf,
    #[arg(long)]
    out: PathBuf,
}

/// The side of a square, degrees: half the spacing of the land's finest
/// points everywhere.
const SIDE: f64 = 0.18 / 64.;

/// Places looked at along a square.
const FINE: usize = 8;

/// The share of the ground under crowns from which all of it is a wood's
/// floor. ESTIMATE.
const WHOLE: f64 = 0.6;

pub fn run(args: Floor) -> Result<(), String> {
    let woods = Woods::read(&args.woods, &args.landfire)?;
    let [south, west, north, east] = woods.bounds();
    let (columns, rows) = (((east - west) / SIDE) as usize, ((north - south) / SIDE) as usize);
    let squares: Vec<usize> = (0..rows * columns).collect();
    let shares = laps::parallel::map(&squares, |_, n| {
        let at = |first: f64, n: usize, k: usize| first + (n as f64 + (k as f64 + 0.5) / FINE as f64) * SIDE;
        let sum: f64 = (0..FINE * FINE)
            .map(|k| match woods.at(at(south, n / columns, k / FINE), at(west, n % columns, k % FINE)) {
                Growth::Wood { cover, .. } => (cover / WHOLE).min(1.),
                _ => 0.,
            })
            .sum();
        (sum / (FINE * FINE) as f64 * 255.).round() as u8
    });
    let mut bytes: Vec<u8> = [south, west, SIDE].iter().flat_map(|v| v.to_le_bytes()).collect();
    bytes.extend([columns as u32, rows as u32].iter().flat_map(|v| v.to_le_bytes()));
    bytes.extend(shares);
    fs::write(&args.out, bytes).map_err(|e| format!("{}: {e}", args.out.display()))
}
