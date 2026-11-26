//! Pictures of a grid of lidar returns, for people to look at while
//! working out how to measure something. Nothing reads them.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use crate::grid::Grid;

fn save(path: &Path, grid: &Grid, color: png::ColorType, bytes: &[u8]) -> Result<(), String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = File::create(path).map_err(|e| describe(&e))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), grid.columns as u32, grid.rows as u32);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| describe(&e))?;
    writer.write_image_data(bytes).map_err(|e| describe(&e))
}

/// North up. `intensity`: how strongly the ground sends the pulse back,
/// black where there is no ground return. `height`: how far the highest
/// return is above the lowest ground within 10 m, 0 to 12.75 m as 0 to
/// 255. `classes`: ground green, buildings red, water blue, anything
/// else grey, nothing black.
pub fn write(grid: &Grid, intensity: &Path, height: &Path, classes: &Path) -> Result<(), String> {
    let mut sorted: Vec<f64> = grid.cells.iter().filter_map(|c| c.intensity()).collect();
    sorted.sort_by(f64::total_cmp);
    let white = sorted.get(sorted.len() * 98 / 100).copied().unwrap_or(1.0);
    let cells = |f: &dyn Fn(usize, usize) -> Vec<u8>| -> Vec<u8> { (0..grid.rows).rev().flat_map(|row| (0..grid.columns).flat_map(move |column| f(column, row))).collect() };
    let cell = |column: usize, row: usize| &grid.cells[row * grid.columns + column];
    save(intensity, grid, png::ColorType::Grayscale, &cells(&|c, r| vec![cell(c, r).intensity().map_or(0, |i| (i / white * 255.0).clamp(1.0, 255.0) as u8)]))?;
    let reach = (10.0 / grid.cell) as usize;
    // The lowest ground in blocks of 10 m, then of the blocks around.
    let (bc, br) = (grid.columns.div_ceil(reach), grid.rows.div_ceil(reach));
    let mut low = vec![f64::INFINITY; bc * br];
    for row in 0..grid.rows {
        for column in 0..grid.columns {
            if let Some(h) = cell(column, row).ground_height() {
                let b = &mut low[row / reach * bc + column / reach];
                *b = b.min(h);
            }
        }
    }
    let ground = |column: usize, row: usize| {
        let (c, r) = (column / reach, row / reach);
        let mut least = f64::INFINITY;
        for rr in r.saturating_sub(1)..(r + 2).min(br) {
            for cc in c.saturating_sub(1)..(c + 2).min(bc) {
                least = least.min(low[rr * bc + cc]);
            }
        }
        least
    };
    save(
        height,
        grid,
        png::ColorType::Grayscale,
        &cells(&|c, r| {
            let cell = cell(c, r);
            vec![if cell.returns == 0 { 0 } else { ((cell.top as f64 - ground(c, r)) * 20.0).clamp(1.0, 255.0) as u8 }]
        }),
    )?;
    save(
        classes,
        grid,
        png::ColorType::Rgb,
        &cells(&|c, r| {
            let cell = cell(c, r);
            if cell.building > 0 {
                vec![220, 40, 40]
            } else if cell.water > 0 {
                vec![40, 80, 220]
            } else if cell.ground > 0 && cell.ground == cell.returns {
                vec![60, 160, 60]
            } else if cell.ground > 0 {
                vec![150, 200, 80]
            } else if cell.returns > 0 {
                vec![150, 150, 150]
            } else {
                vec![0, 0, 0]
            }
        }),
    )
}
