//! Builds the simulation's geoid model from a published one.

use std::path::Path;

use terrain_geoid::Geoid;

use crate::source::{self, Bounds};

/// Thins a global geoid grid to `cells_per_degree` and checks what that
/// costs: the result, interpolated, must reproduce every value of the
/// source to within `max_error` metres.
pub fn build(path: &Path, cells_per_degree: usize, max_error: f64) -> Result<Geoid, String> {
    let file = source::open(path)?;
    let (north, west) = file.position(0, 0);
    let (south, _) = file.position(0, file.height - 1);
    let position = |col: usize, row: usize| file.position(col, row);
    let grid = source::load(path, Bounds::WORLD)?
        .ok_or(format!("{}: no data", path.display()))?;
    let step = (north - south) / (grid.height - 1) as f64;
    let global = (north - 90.0).abs() < 1e-9
        && (south + 90.0).abs() < 1e-9
        && (west + 180.0).abs() < 1e-9
        && (grid.width as f64 * step - 360.0).abs() < 1e-6;
    if !global {
        return Err(format!("{}: not a global grid from 180 west", path.display()));
    }
    // The new grid's nodes must fall on the source's, so that no
    // resampling is involved.
    let stride = 1.0 / (cells_per_degree as f64 * step);
    if (stride - stride.round()).abs() > 1e-9 {
        return Err(format!(
            "{} cells per degree does not divide the source's {} per degree",
            cells_per_degree,
            1.0 / step
        ));
    }
    let stride = stride.round() as usize;
    let rows = 180 * cells_per_degree;

    let geoid = Geoid::from_fn(cells_per_degree, |lat, lon| {
        let row = (((90.0 - lat) * cells_per_degree as f64).round() as usize).min(rows) * stride;
        let col = ((lon + 180.0) * cells_per_degree as f64).round() as usize * stride;
        grid.value(col % grid.width, row) as f64
    });

    let worst = (0..grid.height)
        .flat_map(|row| (0..grid.width).map(move |col| (col, row)))
        .map(|(col, row)| {
            let (lat, lon) = position(col, row);
            (geoid.height(lat, lon) - grid.value(col, row) as f64).abs()
        })
        .fold(0.0, f64::max);
    if worst > max_error {
        return Err(format!(
            "at {cells_per_degree} cells per degree the model is off by up to {worst:.2} m, \
             more than the {max_error} m allowed"
        ));
    }
    Ok(geoid)
}
