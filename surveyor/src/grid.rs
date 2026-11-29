//! Lidar returns sorted into the cells of a plan: what an airport is
//! measured from.

use landmark::plan::Plan;

use crate::lidar::{Return, class};

/// What the returns that fell into one cell say.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cell {
    /// Returns classified as ground.
    pub ground: u32,
    /// The sum of their heights above the ellipsoid, m, and of how
    /// strongly they came back.
    ground_height: f64,
    ground_intensity: f64,
    /// Returns of every class but noise, and the highest of them, m
    /// above the ellipsoid.
    pub returns: u32,
    pub top: f32,
    /// Returns classified as building.
    pub building: u32,
    /// The sum of the buildings' returns' heights, m.
    building_height: f64,
    pub nonground_count: u32,
    pub nonground_sum: f64,
    /// Returns from water.
    pub water: u32,
}

impl Cell {
    /// The ground's height above the ellipsoid, m.
    pub fn ground_height(&self) -> Option<f64> {
        (self.ground > 0).then(|| self.ground_height / self.ground as f64)
    }

    /// How strongly the ground sends the pulse back, in the survey's units.
    pub fn intensity(&self) -> Option<f64> {
        (self.ground > 0).then(|| self.ground_intensity / self.ground as f64)
    }

    /// The mean height of the returns from a building, m above the ellipsoid.
    pub fn roof(&self) -> Option<f64> {
        (self.building > 0).then(|| self.building_height / self.building as f64)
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
            if r.index == u32::MAX || matches!(r.class, class::LOW_NOISE | class::HIGH_NOISE) { continue; }
            let c = &mut self.cells[r.index as usize];
            c.top = if c.returns == 0 { r.height as f32 } else { c.top.max(r.height as f32) };
            c.returns += 1;
            if r.single && !matches!(r.class, class::GROUND | class::WATER | 10 | 20) {
                c.nonground_count += 1;
                c.nonground_sum += r.height;
            }
            match r.class {
                class::GROUND => {
                    c.ground += 1;
                    c.ground_height += r.height;
                    c.ground_intensity += r.intensity as f64;
                }
                class::BUILDING => {
                    c.building += 1;
                    c.building_height += r.height;
                }
                class::WATER => c.water += 1,
                _ => {}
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
