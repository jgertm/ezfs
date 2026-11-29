//! Lidar returns sorted into the cells of a plan: what an airport is
//! measured from.

use landmark::plan::Plan;

use crate::lidar::{Return, class};

/// What the returns that fell into one cell say.
/// What a cell holds of the returns sorted into it. Heights are summed
/// in whole `QUANTUM`s and intensities as the integers they are, so that
/// a cell's sums are exact: the same whatever order the returns are
/// added in and however they are grouped first (`Partial`, one tile of
/// a survey at a time). An i64 of millimetres holds the sum of nine
/// thousand million million returns' heights.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    /// Returns classified as ground.
    pub ground: u32,
    /// The sum of their heights above the ellipsoid, `QUANTUM`s, and of
    /// how strongly they came back.
    ground_height: i64,
    ground_intensity: u64,
    /// Returns of every class but noise, and the highest of them, m
    /// above the ellipsoid.
    pub returns: u32,
    pub top: f32,
    /// Returns classified as building.
    pub building: u32,
    /// The sum of the buildings' returns' heights, `QUANTUM`s.
    building_height: i64,
    /// The only returns of their pulses of other than ground and water,
    /// and the sum of their heights, `QUANTUM`s.
    pub nonground_count: u32,
    nonground_height: i64,
    /// Returns from water.
    pub water: u32,
}

/// What a height is summed in, m: a millimetre, a thousandth of the
/// lidar's own vertical error.
pub const QUANTUM: f64 = 0.001;

fn quanta(height: f64) -> i64 {
    (height / QUANTUM).round() as i64
}

impl Cell {
    /// The ground's height above the ellipsoid, m.
    pub fn ground_height(&self) -> Option<f64> {
        (self.ground > 0).then(|| self.ground_height as f64 * QUANTUM / self.ground as f64)
    }

    /// How strongly the ground sends the pulse back, in the survey's units.
    pub fn intensity(&self) -> Option<f64> {
        (self.ground > 0).then(|| self.ground_intensity as f64 / self.ground as f64)
    }

    /// The mean height of the returns from a building, m above the ellipsoid.
    pub fn roof(&self) -> Option<f64> {
        (self.building > 0).then(|| self.building_height as f64 * QUANTUM / self.building as f64)
    }

    /// The mean height of the single returns of other than ground and
    /// water, m above the ellipsoid.
    pub fn nonground_height(&self) -> Option<f64> {
        (self.nonground_count > 0).then(|| self.nonground_height as f64 * QUANTUM / self.nonground_count as f64)
    }

    /// A return sorted in.
    fn add(&mut self, r: &Located) {
        self.top = if self.returns == 0 { r.height as f32 } else { self.top.max(r.height as f32) };
        self.returns += 1;
        if r.single && !matches!(r.class, class::GROUND | class::WATER | 10 | 20) {
            self.nonground_count += 1;
            self.nonground_height += quanta(r.height);
        }
        match r.class {
            class::GROUND => {
                self.ground += 1;
                self.ground_height += quanta(r.height);
                self.ground_intensity += r.intensity as u64;
            }
            class::BUILDING => {
                self.building += 1;
                self.building_height += quanta(r.height);
            }
            class::WATER => self.water += 1,
            _ => {}
        }
    }

    /// Another cell's returns added in: what the two hold together.
    fn merge(&mut self, o: &Cell) {
        if o.returns == 0 {
            return;
        }
        self.top = if self.returns == 0 { o.top } else { self.top.max(o.top) };
        self.returns += o.returns;
        self.ground += o.ground;
        self.ground_height += o.ground_height;
        self.ground_intensity += o.ground_intensity;
        self.building += o.building;
        self.building_height += o.building_height;
        self.nonground_count += o.nonground_count;
        self.nonground_height += o.nonground_height;
        self.water += o.water;
    }
}

/// Square cells in a plan, in rows from south to north.
pub struct Grid {
    /// The south-west corner, plan coordinates, m.
    pub west: f64,
    pub south: f64,
    /// A cell's side, m.
    pub cell: f64,
    pub columns: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
}

/// A return assigned to a cell; its geographic coordinates are no
/// longer needed once its chunk has been read.
pub struct Located {
    height: f64,
    index: u32,
    class: u8,
    intensity: u16,
    /// The only return of its pulse (`Return::single`).
    single: bool,
}

impl Grid {
    /// The cells of `cell` metres that cover plan coordinates from
    /// `(west, south)` to `(east, north)`, with `returns` sorted in.
    pub fn new(plan: Plan, [west, south, east, north]: [f64; 4], cell: f64, returns: &[Return]) -> Grid {
        let grid = Self::layout([west, south, east, north], cell);
        let located = returns.iter().filter_map(|r| grid.locate(&plan, [west,south,east,north], *r)).collect::<Vec<_>>();
        grid.filled(&located)
    }

    pub fn layout([west, south, east, north]: [f64; 4], cell: f64) -> Self {
        let columns = ((east - west) / cell).ceil() as usize;
        let rows = ((north - south) / cell).ceil() as usize;
        assert!(columns.checked_mul(rows).is_some_and(|n| n < u32::MAX as usize));
        Self { west, south, cell, columns, rows, cells: Vec::new() }
    }

    pub fn locate(&self, plan: &Plan, [west, south, east, north]: [f64; 4], r: Return) -> Option<Located> {
        let p = plan.of(geodesy::to_ecef(geodesy::Geodetic { lat: r.lat, lon: r.lon, height: r.height }));
        if !(west..=east).contains(&p.x) || !(south..=north).contains(&p.y) { return None; }
        // The closed survey rectangle includes its north and east edges,
        // even when they lie outside the last half-open grid cell.
        let index = self.index(p.x, p.y).map_or(u32::MAX, |n| n as u32);
        Some(Located { index, height: r.height, class: r.class, intensity: r.intensity, single: r.single })
    }

    pub fn filled(mut self, returns: &[Located]) -> Grid {
        self.cells.resize(self.columns * self.rows, Cell::default());
        for r in returns {
            if r.index == u32::MAX || matches!(r.class, class::LOW_NOISE | class::HIGH_NOISE) {
                continue;
            }
            self.cells[r.index as usize].add(r);
        }
        self
    }

    /// The cells of `returns`, sorted in, those with any: what one tile
    /// of a survey gives an airport's grid (`Partial`).
    pub fn partial(&self, returns: &[Located]) -> Vec<(u32, Cell)> {
        let mut cells: std::collections::BTreeMap<u32, Cell> = std::collections::BTreeMap::new();
        for r in returns {
            if r.index == u32::MAX || matches!(r.class, class::LOW_NOISE | class::HIGH_NOISE) {
                continue;
            }
            cells.entry(r.index).or_default().add(r);
        }
        cells.into_iter().collect()
    }

    /// The grid of the tiles' partials, added: exactly what every
    /// return sorted in at once gives, in any order.
    pub fn merged(mut self, partials: &[Partial]) -> Grid {
        self.cells.resize(self.columns * self.rows, Cell::default());
        for partial in partials {
            for (n, cell) in &partial.cells {
                self.cells[*n as usize].merge(cell);
            }
        }
        self
    }

    pub fn index(&self, x: f64, y: f64) -> Option<usize> {
        let (column, row) = (((x - self.west) / self.cell).floor(), ((y - self.south) / self.cell).floor());
        (column >= 0.0 && row >= 0.0 && (column as usize) < self.columns && (row as usize) < self.rows).then(|| row as usize * self.columns + column as usize)
    }

    pub fn at(&self, x: f64, y: f64) -> Option<&Cell> {
        self.index(x, y).map(|n| &self.cells[n])
    }

    /// The middle of a cell, plan coordinates.
    pub fn middle(&self, column: usize, row: usize) -> (f64, f64) {
        (self.west + (column as f64 + 0.5) * self.cell, self.south + (row as f64 + 0.5) * self.cell)
    }
}

/// What one tile of a survey gives an airport's grid: the cells its
/// returns fall in, with what they hold, and what the survey is. Made by
/// `surveyor airport-tile` for each file of a survey, a build step each,
/// and added together by `surveyor airport` (`Grid::merged`).
///
/// It is of one airport's frame: its plan and box, and `airport::CELL`.
/// Another airport over the same tile makes its own.
///
/// The file, little-endian: `ARPT`, then deflated (RFC 1951): the CRS's
/// length, u32, and the CRS, UTF-8; whether it is NAD 83(2011), u8;
/// the returns located, u64; the grid's columns and rows, u32
/// each; the number of cells, u32; and each cell: its index, u32;
/// ground, u32; ground's height, i64 `QUANTUM`s; ground's intensity,
/// u64; returns, u32; top, f32; building, u32; building's height, i64;
/// nonground count, u32; nonground height, i64; water, u32.
pub struct Partial {
    pub crs: String,
    /// Whether the survey is in NAD 83(2011) (`datum::Nad83`), the only
    /// frame an airport is placed by: 1 if it is.
    pub adjustment: u8,
    /// Every return the frame took, as `lidar::covering` gives them.
    pub located: u64,
    pub columns: u32,
    pub rows: u32,
    pub cells: Vec<(u32, Cell)>,
}

const PARTIAL_MAGIC: &[u8; 4] = b"ARPT";

impl Partial {
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend((self.crs.len() as u32).to_le_bytes());
        b.extend(self.crs.as_bytes());
        b.push(self.adjustment);
        b.extend(self.located.to_le_bytes());
        b.extend(self.columns.to_le_bytes());
        b.extend(self.rows.to_le_bytes());
        b.extend((self.cells.len() as u32).to_le_bytes());
        for (n, c) in &self.cells {
            b.extend(n.to_le_bytes());
            b.extend(c.ground.to_le_bytes());
            b.extend(c.ground_height.to_le_bytes());
            b.extend(c.ground_intensity.to_le_bytes());
            b.extend(c.returns.to_le_bytes());
            b.extend(c.top.to_le_bytes());
            b.extend(c.building.to_le_bytes());
            b.extend(c.building_height.to_le_bytes());
            b.extend(c.nonground_count.to_le_bytes());
            b.extend(c.nonground_height.to_le_bytes());
            b.extend(c.water.to_le_bytes());
        }
        let mut out = PARTIAL_MAGIC.to_vec();
        out.extend(miniz_oxide::deflate::compress_to_vec(&b, 1));
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Partial, String> {
        if bytes.len() < 4 || &bytes[..4] != PARTIAL_MAGIC {
            return Err("not an airport's partial grid".into());
        }
        let b = miniz_oxide::inflate::decompress_to_vec(&bytes[4..]).map_err(|e| format!("inflating: {e:?}"))?;
        let mut at = 0usize;
        let mut take = |n: usize| -> Result<&[u8], String> {
            let s = b.get(at..at + n).ok_or("the partial grid ends early")?;
            at += n;
            Ok(s)
        };
        let u32_ = |s: &[u8]| u32::from_le_bytes(s.try_into().unwrap());
        let len = u32_(take(4)?) as usize;
        let crs = String::from_utf8(take(len)?.to_vec()).map_err(|e| e.to_string())?;
        let adjustment = take(1)?[0];
        let located = u64::from_le_bytes(take(8)?.try_into().unwrap());
        let (columns, rows, count) = (u32_(take(4)?), u32_(take(4)?), u32_(take(4)?) as usize);
        let mut cells = Vec::with_capacity(count.min(1 << 24));
        for _ in 0..count {
            let n = u32_(take(4)?);
            let i64_ = |s: &[u8]| i64::from_le_bytes(s.try_into().unwrap());
            let c = Cell {
                ground: u32_(take(4)?),
                ground_height: i64_(take(8)?),
                ground_intensity: u64::from_le_bytes(take(8)?.try_into().unwrap()),
                returns: u32_(take(4)?),
                top: f32::from_le_bytes(take(4)?.try_into().unwrap()),
                building: u32_(take(4)?),
                building_height: i64_(take(8)?),
                nonground_count: u32_(take(4)?),
                nonground_height: i64_(take(8)?),
                water: u32_(take(4)?),
            };
            cells.push((n, c));
        }
        Ok(Partial { crs, adjustment, located, columns, rows, cells })
    }
}
