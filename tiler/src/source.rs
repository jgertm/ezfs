//! Source data: GeoTIFF grids of 32-bit float values, such as elevation
//! models and geoid models, and windows cut from them.

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::tags::Tag;

/// A latitude and longitude box, degrees. A box that crosses the
/// antimeridian has longitudes beyond 180 on that side.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

impl Bounds {
    pub const WORLD: Bounds = Bounds {
        south: -90.0,
        west: -180.0,
        north: 90.0,
        east: 180.0,
    };

    /// These bounds grown by `margin` degrees on every side.
    pub fn grown(self, margin: f64) -> Bounds {
        Bounds {
            south: self.south - margin,
            west: self.west - margin,
            north: self.north + margin,
            east: self.east + margin,
        }
    }
}

/// An open GeoTIFF grid.
pub struct Grid {
    path: PathBuf,
    tiff: Decoder<BufReader<File>>,
    pub width: usize,
    pub height: usize,
    /// Longitude and latitude of the value in the first column and first
    /// row, and the spacing between values, degrees. Rows run from north
    /// to south.
    west: f64,
    north: f64,
    step_lon: f64,
    step_lat: f64,
    /// Whether the columns go all the way round the earth, so that the
    /// last column's eastern neighbour is the first.
    wraps: bool,
    nodata: f32,
    chunk_width: usize,
    chunk_height: usize,
}

/// GeoTIFF key 1025 says whether a value belongs to the centre of its
/// pixel (1, "area") or to the pixel's corner coordinate itself (2,
/// "point"). Returns how far the first value is from the tie point, in
/// pixels.
fn value_offset(geo_keys: &[u16]) -> f64 {
    let is_point = geo_keys
        .chunks_exact(4)
        .skip(1)
        .any(|key| key[0] == 1025 && key[3] == 2);
    if is_point { 0.0 } else { 0.5 }
}

pub fn open(path: &Path) -> Result<Grid, String> {
    let describe = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let err = |e: tiff::TiffError| describe(&e);
    let file = File::open(path).map_err(|e| describe(&e))?;
    let mut tiff = Decoder::new(BufReader::new(file))
        .map_err(err)?
        .with_limits(Limits::unlimited());

    let (width, height) = tiff.dimensions().map_err(err)?;
    let (width, height) = (width as usize, height as usize);
    let scale = tiff.get_tag_f64_vec(Tag::ModelPixelScaleTag).map_err(err)?;
    let tie = tiff.get_tag_f64_vec(Tag::ModelTiepointTag).map_err(err)?;
    if scale.len() < 2 || tie.len() < 6 || tie[0] != 0.0 || tie[1] != 0.0 {
        return Err(describe(&"unexpected georeferencing"));
    }
    let offset = value_offset(&tiff.get_tag_u16_vec(Tag::GeoKeyDirectoryTag).map_err(err)?);
    let (step_lon, step_lat) = (scale[0], scale[1]);
    let nodata = tiff
        .get_tag_ascii_string(Tag::GdalNodata)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(f32::NAN);
    let (chunk_width, chunk_height) = tiff.chunk_dimensions();
    Ok(Grid {
        path: path.to_owned(),
        tiff,
        width,
        height,
        // Some grids count longitude from 0 to 360 east.
        west: (tie[3] + 180.0).rem_euclid(360.0) - 180.0 + offset * step_lon,
        north: tie[4] - offset * step_lat,
        step_lon,
        step_lat,
        wraps: (width as f64 * step_lon - 360.0).abs() < 1e-6,
        nodata,
        chunk_width: chunk_width as usize,
        chunk_height: chunk_height as usize,
    })
}

/// The values of a GeoTIFF needed to interpolate anywhere inside
/// `bounds`, or `None` if the file does not reach them.
pub fn load(path: &Path, bounds: Bounds) -> Result<Option<Source>, String> {
    open(path)?.window(bounds)
}

impl Grid {
    fn describe(&self, e: impl std::fmt::Display) -> String {
        format!("{}: {e}", self.path.display())
    }

    /// Latitude and longitude of the value at a column and row, degrees.
    pub fn position(&self, col: usize, row: usize) -> (f64, f64) {
        (
            self.north - row as f64 * self.step_lat,
            self.west + col as f64 * self.step_lon,
        )
    }

    /// Where a point falls among the grid's values, as a fractional
    /// column and row: whole numbers are exactly on a value.
    pub fn fractional(&self, lat: f64, lon: f64) -> (f64, f64) {
        (
            (lon - self.west) / self.step_lon,
            (self.north - lat) / self.step_lat,
        )
    }

    /// Column and row of the value nearest a point.
    pub fn nearest(&self, lat: f64, lon: f64) -> (usize, usize) {
        let col = ((lon - self.west) / self.step_lon).round();
        let row = ((self.north - lat) / self.step_lat).round();
        (
            (col.rem_euclid(self.width as f64) as usize).min(self.width - 1),
            (row.max(0.0) as usize).min(self.height - 1),
        )
    }

    /// Decodes one of the independently compressed chunks the file is
    /// stored as: its first column and row, its extent, and its values
    /// with missing data as NaN.
    fn chunk(&mut self, index: usize) -> Result<(usize, usize, usize, usize, Vec<f32>), String> {
        let across = self.width.div_ceil(self.chunk_width);
        let (width, height) = self.tiff.chunk_data_dimensions(index as u32);
        let values = match self.tiff.read_chunk(index as u32) {
            Ok(DecodingResult::F32(values)) => values,
            Ok(_) => return Err(self.describe("values are not 32-bit floats")),
            Err(e) => return Err(self.describe(e)),
        };
        let nodata = self.nodata;
        let values = values
            .into_iter()
            .map(|v| if v == nodata { f32::NAN } else { v })
            .collect();
        Ok((
            index % across * self.chunk_width,
            index / across * self.chunk_height,
            width as usize,
            height as usize,
            values,
        ))
    }

    /// Calls `f` with every chunk of the grid in turn: its first column
    /// and row, its width, and its values row by row.
    pub fn for_each_chunk(
        &mut self,
        mut f: impl FnMut(usize, usize, usize, &[f32]),
    ) -> Result<(), String> {
        let chunks = self.width.div_ceil(self.chunk_width) * self.height.div_ceil(self.chunk_height);
        for index in 0..chunks {
            let (col, row, width, _, values) = self.chunk(index)?;
            f(col, row, width, &values);
        }
        Ok(())
    }

    /// Cuts out the values needed to interpolate anywhere inside `bounds`.
    pub fn window(&mut self, bounds: Bounds) -> Result<Option<Source>, String> {
        // Interpolation reads the value either side of a point, so take
        // one more than the bounds strictly cover.
        let first = |edge: f64| edge.floor() as i64 - 1;
        let last = |edge: f64| edge.floor() as i64 + 3;
        let (width, height) = (self.width as i64, self.height as i64);
        let (mut col, mut col_end) = (
            first((bounds.west - self.west) / self.step_lon),
            last((bounds.east - self.west) / self.step_lon),
        );
        if !self.wraps || col_end - col >= width {
            // Columns beyond the ends of a grid that goes round the earth
            // are the ones from the other end; otherwise there are none.
            (col, col_end) = (col.clamp(0, width), col_end.clamp(0, width));
        }
        let row = first((self.north - bounds.north) / self.step_lat).clamp(0, height);
        let row_end = last((self.north - bounds.south) / self.step_lat).clamp(0, height);
        if col >= col_end || row >= row_end {
            return Ok(None);
        }

        let mut source = Source {
            west: self.west + col as f64 * self.step_lon,
            north: self.north - row as f64 * self.step_lat,
            step_lon: self.step_lon,
            step_lat: self.step_lat,
            col,
            row: row as usize,
            width: (col_end - col) as usize,
            height: (row_end - row) as usize,
            grid_width: self.width,
            // The grid's first or last row counts as an edge of the world
            // only if it is at a pole, within half a step.
            at_top: row == 0 && self.north > 90.0 - 0.51 * self.step_lat,
            at_bottom: row_end == height
                && self.north - (height - 1) as f64 * self.step_lat < -90.0 + 0.51 * self.step_lat,
            data: vec![f32::NAN; ((col_end - col) * (row_end - row)) as usize],
        };
        // Split the columns where they pass the end of the grid, and copy
        // each run from the chunks that hold it.
        let mut from = col;
        while from < col_end {
            let turn = from.div_euclid(width);
            let to = col_end.min((turn + 1) * width);
            self.copy(
                &mut source,
                (from - turn * width) as usize..(to - turn * width) as usize,
                (from - col) as usize,
            )?;
            from = to;
        }
        Ok(Some(source))
    }

    /// Copies the grid's `columns`, for the rows of `source`, into
    /// `source` starting at its column `at`.
    fn copy(
        &mut self,
        source: &mut Source,
        columns: std::ops::Range<usize>,
        at: usize,
    ) -> Result<(), String> {
        let rows = source.row..source.row + source.height;
        let across = self.width.div_ceil(self.chunk_width);
        for chunk_y in rows.start / self.chunk_height..=(rows.end - 1) / self.chunk_height {
            for chunk_x in columns.start / self.chunk_width..=(columns.end - 1) / self.chunk_width {
                let (left, top, width, height, values) = self.chunk(chunk_y * across + chunk_x)?;
                let from = left.max(columns.start);
                let to = (left + width).min(columns.end);
                for y in top.max(rows.start)..(top + height).min(rows.end) {
                    let values = &values[(y - top) * width..][from - left..to - left];
                    let start = (y - rows.start) * source.width + at + from - columns.start;
                    source.data[start..start + values.len()].copy_from_slice(values);
                }
            }
        }
        Ok(())
    }
}

/// A window cut from a grid.
#[derive(Clone)]
pub struct Source {
    /// Longitude and latitude of the window's first value, and the
    /// spacing between values, degrees.
    west: f64,
    north: f64,
    step_lon: f64,
    step_lat: f64,
    /// The window's first column and row in the grid. The column is
    /// negative, or beyond the grid's width, where the window reaches
    /// round the antimeridian.
    col: i64,
    row: usize,
    pub width: usize,
    pub height: usize,
    grid_width: usize,
    /// Whether the window includes the north or south pole.
    at_top: bool,
    at_bottom: bool,
    /// Values row by row from the north. Missing data is NaN.
    data: Vec<f32>,
}

impl Source {
    /// The value at a column and row of the window; NaN where missing.
    pub fn value(&self, col: usize, row: usize) -> f32 {
        self.data[row * self.width + col]
    }

    /// The value at a column and row of the grid the window was cut from,
    /// if the window holds it.
    pub fn cell(&self, col: usize, row: usize) -> Option<f32> {
        let col = usize::try_from(col as i64 - self.col).ok()?;
        let row = row.checked_sub(self.row)?;
        (col < self.width && row < self.height).then(|| self.value(col, row))
    }

    /// Replaces every value with `f` of its column and row in the grid
    /// and the value itself.
    pub fn map(mut self, f: impl Fn(usize, usize, f32) -> f32) -> Source {
        for (n, value) in self.data.iter_mut().enumerate() {
            let col = (self.col + (n % self.width) as i64).rem_euclid(self.grid_width as i64);
            *value = f(col as usize, self.row + n / self.width, *value);
        }
        self
    }

    /// Interpolates between the four values surrounding a point, after
    /// passing each through `value`. `None` where the window does not
    /// hold all four. Beyond the last row before a pole there is nothing
    /// to interpolate with, so that row is used.
    fn interpolate(&self, lat: f64, lon: f64, value: impl Fn(f32) -> f64) -> Option<f64> {
        let x = (lon - self.west) / self.step_lon;
        let y = (self.north - lat) / self.step_lat;
        let last_row = (self.height - 1) as f64;
        let y = match (y < 0.0, y > last_row) {
            (true, _) if self.at_top => 0.0,
            (_, true) if self.at_bottom => last_row,
            (false, false) => y,
            _ => return None,
        };
        if x < 0.0 || self.height < 2 {
            return None;
        }
        let (i, j) = (x as usize, (y as usize).min(self.height - 2));
        if i + 1 >= self.width {
            return None;
        }
        let at = |i: usize, j: usize| value(self.value(i, j));
        let (fx, fy) = (x - i as f64, y - j as f64);
        let north = at(i, j) * (1.0 - fx) + at(i + 1, j) * fx;
        let south = at(i, j + 1) * (1.0 - fx) + at(i + 1, j + 1) * fx;
        Some(north * (1.0 - fy) + south * fy)
    }

    /// The value at a point, or `None` where the window does not reach or
    /// any of the surrounding values is missing.
    pub fn at(&self, lat: f64, lon: f64) -> Option<f64> {
        self.interpolate(lat, lon, f64::from).filter(|v| !v.is_nan())
    }

    /// Like `at`, but each of the surrounding four values, missing ones
    /// included, is passed through `value` first.
    pub fn at_with(&self, lat: f64, lon: f64, value: impl Fn(f32) -> f64) -> Option<f64> {
        self.interpolate(lat, lon, value)
    }
}
