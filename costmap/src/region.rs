//! The region a cost map covers and the grid of places sampled in it.
//!
//! The region is the box of the site's building tiles: where the world is
//! built in detail. Nothing here is of one region; the box comes from the
//! site's index of tars, or from the command line.

use std::collections::BTreeSet;

/// Metres in a degree of latitude, near enough for a grid.
const DEGREE: f64 = 111_320.0;

/// A box, degrees: south, west, north, east.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bounds {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

impl Bounds {
    pub fn parse(text: &str) -> Result<Bounds, String> {
        let v: Vec<f64> = text.split(',').map(|p| p.trim().parse::<f64>().map_err(|_| format!("{text}: south,west,north,east in degrees"))).collect::<Result<_, _>>()?;
        match v[..] {
            [south, west, north, east] if south < north && west < east => Ok(Bounds { south, west, north, east }),
            _ => Err(format!("{text}: south,west,north,east in degrees, south below north and west of east")),
        }
    }

    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        (self.south..=self.north).contains(&lat) && (self.west..=self.east).contains(&lon)
    }

    pub fn union(self, o: Bounds) -> Bounds {
        Bounds { south: self.south.min(o.south), west: self.west.min(o.west), north: self.north.max(o.north), east: self.east.max(o.east) }
    }
}

/// The box of a tile of the terrain's quadtree: level, x, y, each side
/// 180 / 2^level degrees, x from 180 W and y from 90 S.
pub fn tile(level: u32, x: u32, y: u32) -> Bounds {
    let size = 180.0 / f64::from(1u32 << level);
    Bounds { south: f64::from(y) * size - 90.0, west: f64::from(x) * size - 180.0, north: f64::from(y + 1) * size - 90.0, east: f64::from(x + 1) * size - 180.0 }
}

/// The box of the building tiles that the site's index of tars names:
/// lines as `tar assets/buildings/<region>/<level>_<x>_<y>.<...>.tar`.
pub fn built(index: &str) -> Option<Bounds> {
    let tiles: BTreeSet<(u32, u32, u32)> = index
        .lines()
        .filter_map(|line| line.split_whitespace().last())
        .filter_map(|path| path.strip_prefix("assets/buildings/"))
        .filter_map(|rest| rest.split('/').nth(1))
        .filter_map(|name| {
            let first = name.split('.').next()?;
            let mut parts = first.split('_').map(|p| p.parse::<u32>().ok());
            Some((parts.next()??, parts.next()??, parts.next()??))
        })
        .collect();
    tiles.into_iter().map(|(level, x, y)| tile(level, x, y)).reduce(Bounds::union)
}

/// A cell of the grid: its middle and its box.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cell {
    pub lat: f64,
    pub lon: f64,
    pub cell: Bounds,
}

/// Cells of about `spacing` metres a side over `bounds`, rows from the south.
pub fn grid(bounds: Bounds, spacing: f64) -> Vec<Cell> {
    let middle = (bounds.south + bounds.north) / 2.0;
    let dlat = spacing / DEGREE;
    let dlon = spacing / (DEGREE * middle.to_radians().cos());
    let rows = ((bounds.north - bounds.south) / dlat).ceil().max(1.0) as usize;
    let columns = ((bounds.east - bounds.west) / dlon).ceil().max(1.0) as usize;
    let mut cells = Vec::with_capacity(rows * columns);
    for j in 0..rows {
        for i in 0..columns {
            let (south, west) = (bounds.south + j as f64 * dlat, bounds.west + i as f64 * dlon);
            let cell = Bounds { south, west, north: south + dlat, east: west + dlon };
            cells.push(Cell { lat: south + dlat / 2.0, lon: west + dlon / 2.0, cell });
        }
    }
    cells
}

/// A cell divided into `n` by `n` cells.
pub fn divide(cell: &Cell, n: usize) -> Vec<Cell> {
    let (dlat, dlon) = ((cell.cell.north - cell.cell.south) / n as f64, (cell.cell.east - cell.cell.west) / n as f64);
    (0..n * n)
        .map(|k| {
            let (i, j) = (k % n, k / n);
            let (south, west) = (cell.cell.south + j as f64 * dlat, cell.cell.west + i as f64 * dlon);
            Cell { lat: south + dlat / 2.0, lon: west + dlon / 2.0, cell: Bounds { south, west, north: south + dlat, east: west + dlon } }
        })
        .collect()
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of days since 1970-01-01.
pub fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The UTC date and time, as the address writes them, of a local mean
/// solar time, hours, on `date` at longitude `lon`, degrees east.
pub fn utc(date: &str, solar: f64, lon: f64) -> Result<(String, String), String> {
    let parts: Vec<i64> = date.split('-').map(|p| p.parse::<i64>().map_err(|_| format!("{date}: YYYY-MM-DD"))).collect::<Result<_, _>>()?;
    let [y, m, d] = parts[..] else { return Err(format!("{date}: YYYY-MM-DD")) };
    let minutes = ((solar - lon / 15.0) * 60.0).round() as i64;
    let day = days(y, m, d) + minutes.div_euclid(24 * 60);
    let (y, m, d) = civil(day);
    let minutes = minutes.rem_euclid(24 * 60);
    Ok((format!("{y:04}-{m:02}-{d:02}"), format!("{:02}:{:02}", minutes / 60, minutes % 60)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_is_the_building_tiles() {
        let index = "tar assets/buildings/bay_area/10_324_720.11_648_1440.tar\ntar assets/buildings/bay_area/10_335_731.x.tar\ntar web/other.tar\n";
        let b = built(index).unwrap();
        assert!((b.west - (324.0 * 180.0 / 1024.0 - 180.0)).abs() < 1e-9);
        assert!((b.north - (732.0 * 180.0 / 1024.0 - 90.0)).abs() < 1e-9);
    }

    #[test]
    fn solar_noon_west_of_greenwich_is_later_in_utc() {
        assert_eq!(utc("2026-06-15", 12.0, -122.4).unwrap(), ("2026-06-15".into(), "20:10".into()));
        assert_eq!(utc("2026-06-15", 0.0, -122.4).unwrap(), ("2026-06-15".into(), "08:10".into()));
        assert_eq!(utc("2026-06-15", 0.0, 135.0).unwrap(), ("2026-06-14".into(), "15:00".into()));
        assert_eq!(utc("2026-12-31", 23.0, -30.0).unwrap(), ("2027-01-01".into(), "01:00".into()));
    }

    #[test]
    fn a_grid_covers_its_box() {
        let b = Bounds { south: 37.0, west: -122.5, north: 37.5, east: -122.0 };
        let cells = grid(b, 5000.0);
        assert!(cells.iter().all(|c| b.contains(c.lat, c.lon) || c.cell.north > b.north || c.cell.east > b.east));
        assert_eq!(divide(&cells[0], 3).len(), 9);
    }
}
