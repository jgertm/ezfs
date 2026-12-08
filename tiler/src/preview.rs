//! A shaded relief picture of built tiles, for checking them by eye.

use std::collections::BTreeMap;
use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use terrain::{GRID, TileId};
use terrain_geoid::Geoid;

const CELLS: usize = GRID - 1;

const WATER: [f64; 3] = [0.25, 0.42, 0.62];

/// Map colour for land at a height above sea level in metres: lowland green through
/// tan and brown to pale rock.
fn tint(height: f64) -> [f64; 3] {
    const STOPS: [(f64, [f64; 3]); 6] = [
        (0.5, [0.44, 0.62, 0.42]),
        (60.0, [0.56, 0.70, 0.45]),
        (250.0, [0.80, 0.78, 0.55]),
        (600.0, [0.72, 0.60, 0.42]),
        (1000.0, [0.60, 0.50, 0.42]),
        (1400.0, [0.92, 0.90, 0.88]),
    ];
    if height < STOPS[0].0 {
        return STOPS[0].1;
    }
    STOPS
        .windows(2)
        .find(|pair| height < pair[1].0)
        .map(|pair| {
            let t = (height - pair[0].0) / (pair[1].0 - pair[0].0);
            [0, 1, 2].map(|c| pair[0].1[c] + t * (pair[1].1[c] - pair[0].1[c]))
        })
        .unwrap_or(STOPS[5].1)
}

pub fn write(dirs: &[PathBuf], level: u8, sea_level: &Geoid, out: &Path) -> Result<(), String> {
    let tiles: BTreeMap<(u32, u32), _> = crate::pages::tiles_at(dirs, level)?
        .into_iter()
        .map(|(id, tile)| ((id.x, id.y), tile))
        .collect();
    let range = |axis: fn(&(u32, u32)) -> u32| {
        let values = tiles.keys().map(axis);
        values.clone().min().zip(values.max())
    };
    let ((x0, x1), (y0, y1)) = range(|k| k.0)
        .zip(range(|k| k.1))
        .ok_or("no tiles to draw")?;
    let width = (x1 - x0 + 1) as usize * CELLS;
    let height = (y1 - y0 + 1) as usize * CELLS;

    // Height above the ellipsoid at a pixel, counted from the south-west
    // corner; none where there is no tile.
    let at = |px: usize, py: usize| {
        let (px, py) = (px.min(width - 1), py.min(height - 1));
        tiles
            .get(&(x0 + (px / CELLS) as u32, y0 + (py / CELLS) as u32))
            .map(|tile| tile.at(px % CELLS, py % CELLS))
    };
    let wetness = |px: usize, py: usize| {
        tiles
            .get(&(x0 + (px / CELLS) as u32, y0 + (py / CELLS) as u32))
            .map_or(1.0, |tile| tile.water_at(px % CELLS, py % CELLS))
    };
    let origin = TileId { level, x: x0, y: y0 };
    let step = TileId::size_at(level) / CELLS as f64;
    // Ground distance between samples, m.
    let spacing = TileId::size_at(level) / CELLS as f64 * 111_320.0;

    let mut pixels = Vec::with_capacity(width * height * 3);
    for row in 0..height {
        let py = height - 1 - row;
        let lat = origin.south() + py as f64 * step;
        for px in 0..width {
            let sea = sea_level.height(lat, origin.west() + px as f64 * step);
            let above_sea = |px: usize, py: usize| at(px, py).map_or(0.0, |h| h - sea);
            let h = above_sea(px, py);
            // Slope lit from the north-west.
            let east = (above_sea(px + 1, py) - above_sea(px.saturating_sub(1), py))
                / (2.0 * spacing * lat.to_radians().cos());
            let north = (above_sea(px, py + 1) - above_sea(px, py.saturating_sub(1))) / (2.0 * spacing);
            let shade = (1.0 + 2.5 * (north - east)).clamp(0.35, 1.5);
            let land = tint(h).map(|c| c * shade);
            let wet = wetness(px, py);
            pixels.extend([0, 1, 2].map(|c| {
                ((land[c] * (1.0 - wet) + WATER[c] * wet) * 255.0).clamp(0.0, 255.0) as u8
            }));
        }
    }

    let file = fs::File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&pixels))
        .map_err(|e| format!("{}: {e}", out.display()))
}
