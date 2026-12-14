//! A carve: ground that a landmark's survey knows better than the
//! elevation data, cut into the terrain when its tiles are built
//! (`tiler carve`, terrain/tiles.bzl). An airport's runways, taxiways
//! and aprons on the lidar's ground; a stadium's field on its plane.
//!
//! # The file
//!
//! `<name>.carve.json`, written by the survey of what it carves:
//!
//! ```json
//! {"format": 2, "name": "KSFO", "source": "2025 lidar ...", "level": 13,
//!  "areas": [{"outlines": [[[37.61, -122.39], ...]], "shoulder": 30.0,
//!             "surface": {"kind": "grid", "south": 37.6, "west": -122.4,
//!                         "step": [8.58e-5, 8.58e-5], "columns": 3,
//!                         "rows": 2, "heights": [-31250, null, ...]}}]}
//! ```
//!
//! - `level`: the finest level of terrain its ground needs. A carve
//!   whose level is finer than its set's leaf has tiles of its own at
//!   the levels between, cut from the set's and carved (`tiler fine`),
//!   and is cut into the set's own leaves coarsened to them
//!   (`CarveArea::coarsened`). A grid's nodes are on the lattice of its
//!   level.
//! - `outlines`: closed rings of `[latitude, longitude]`, WGS 84 degrees,
//!   the first point not repeated. A sample inside any of them is
//!   carved; where rings overlap or nest, inside one is inside.
//! - `shoulder`: how far outside the outlines, m, the carve is blended
//!   back into the ground, by a smoothstep of the distance.
//! - `surface`, the heights above the WGS 84 ellipsoid it is cut to:
//!   - `plane`: the height at a point and how it rises a metre east and
//!     north, `{"kind": "plane", "lat", "lon", "height", "east",
//!     "north"}`;
//!   - `grid`: heights at `south + row * step[0]`, `west + column *
//!     step[1]`, in millimetres, row by row from the south, `null` where
//!     there is none; between nodes, bilinear over the nodes there are.
//!   - `nodes`: samples of the lattice of `level`, which must be the
//!     set's leaf: each `x[n]` from the antimeridian and `y[n]` from the
//!     south pole, and `heights[n]` in millimetres. An area of nodes has
//!     no outlines and no shoulder: it carves its samples alone. Every
//!     block of the set reads such a carve, so that a sample on the edge
//!     of two blocks is carved alike in both.
//!
//! A sample of the terrain that is water is not carved, but where an
//! area of nodes raises it: there it is dry land at the node's height.

use serde::{Deserialize, Serialize};

pub const CARVE_FORMAT: u32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Carve {
    pub format: u32,
    /// What is carved, for messages.
    pub name: String,
    /// Where its heights come from: notices that go with it.
    pub source: String,
    /// The finest level of terrain its ground needs.
    pub level: u8,
    pub areas: Vec<CarveArea>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CarveArea {
    pub outlines: Vec<Vec<[f64; 2]>>,
    pub shoulder: f64,
    pub surface: CarveSurface,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CarveSurface {
    Plane { lat: f64, lon: f64, height: f64, east: f64, north: f64 },
    Grid { south: f64, west: f64, step: [f64; 2], columns: usize, rows: usize, heights: Vec<Option<i32>> },
    Nodes { level: u8, x: Vec<i64>, y: Vec<i64>, heights: Vec<i32> },
}

/// Metres along a degree of latitude and of longitude at `lat`, on the
/// WGS 84 ellipsoid (NIMA TR8350.2, the meridian and prime vertical
/// radii of curvature).
pub fn metres_per_degree(lat: f64) -> (f64, f64) {
    const A: f64 = 6_378_137.0;
    const F: f64 = 1.0 / 298.257_223_563;
    let e2 = F * (2.0 - F);
    let s = lat.to_radians().sin();
    let w = (1.0 - e2 * s * s).sqrt();
    let meridian = A * (1.0 - e2) / (w * w * w);
    let prime = A / w;
    (meridian.to_radians(), (prime * lat.to_radians().cos()).to_radians())
}

impl Carve {
    pub fn from_json(text: &str) -> Result<Carve, String> {
        let carve: Carve = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if carve.format != CARVE_FORMAT {
            return Err(format!("carve format {}, not {CARVE_FORMAT}", carve.format));
        }
        for area in &carve.areas {
            if let CarveSurface::Grid { columns, rows, heights, .. } = &area.surface
                && heights.len() != columns * rows
            {
                return Err(format!("{}: a grid of {columns} by {rows} with {} heights", carve.name, heights.len()));
            }
            if let CarveSurface::Nodes { x, y, heights, .. } = &area.surface
                && (x.len() != y.len() || x.len() != heights.len())
            {
                return Err(format!("{}: nodes of {} columns, {} rows and {} heights", carve.name, x.len(), y.len(), heights.len()));
            }
            if area.outlines.iter().any(|ring| ring.len() < 3) || !(area.shoulder >= 0.0) {
                return Err(format!("{}: an outline of fewer than three points, or a negative shoulder", carve.name));
            }
        }
        Ok(carve)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a carve is JSON")
    }
}

impl CarveArea {
    /// South, west, north and east edges of the outlines with the
    /// shoulder, degrees.
    pub fn bounds(&self) -> [f64; 4] {
        if let CarveSurface::Nodes { level, x, y, .. } = &self.surface {
            let step = crate::TileId::size_at(*level) / (crate::GRID - 1) as f64;
            let (x0, x1) = (x.iter().min().copied().unwrap_or(0), x.iter().max().copied().unwrap_or(0));
            let (y0, y1) = (y.iter().min().copied().unwrap_or(0), y.iter().max().copied().unwrap_or(0));
            return [y0 as f64 * step - 90.0, x0 as f64 * step - 180.0, y1 as f64 * step - 90.0, x1 as f64 * step - 180.0];
        }
        let points = self.outlines.iter().flatten();
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in points {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        let (north, east) = metres_per_degree(0.5 * (b[0] + b[2]));
        let (dlat, dlon) = (self.shoulder / north, self.shoulder / east);
        [b[0] - dlat, b[1] - dlon, b[2] + dlat, b[3] + dlon]
    }

    /// Where a parallel of latitude `lat` is inside each ring: spans of
    /// longitude `[from, to)`, a point inside when `from <= lon < to`, as
    /// `inside` has it. Spans of different rings may overlap.
    pub fn spans(&self, lat: f64) -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        for ring in &self.outlines {
            let mut crossings: Vec<f64> = ring
                .iter()
                .zip(ring.iter().cycle().skip(1))
                .filter(|(a, b)| (a[0] > lat) != (b[0] > lat))
                .map(|(a, b)| a[1] + (lat - a[0]) / (b[0] - a[0]) * (b[1] - a[1]))
                .collect();
            crossings.sort_unstable_by(f64::total_cmp);
            out.extend(crossings.chunks_exact(2).map(|pair| [pair[0], pair[1]]));
        }
        out
    }

    /// The area as a level `levels` coarser than its own draws it: a
    /// grid's nodes on that level's lattice, every `2^levels`-th, each
    /// the 1, 2, 1 blend of the 3 by 3 nodes about it a level finer,
    /// as `raster::halve` makes a coarser level of tiles, over the
    /// nodes there are; a plane as it is. The grid's nodes must be on
    /// a lattice of a power of two of its step from 0 degrees south and
    /// west of the antimeridian, as a level's are.
    pub fn coarsened(&self, levels: u8) -> CarveArea {
        let mut surface = self.surface.clone();
        for _ in 0..levels {
            surface = match surface {
                CarveSurface::Grid { south, west, step, columns, rows, heights } => {
                    // Lattice indices of the first node, from the south
                    // pole and the antimeridian.
                    let (x0, y0) = (((west + 180.0) / step[1]).round() as i64, ((south + 90.0) / step[0]).round() as i64);
                    let (cx0, cy0) = (x0.div_euclid(2) + (x0.rem_euclid(2) != 0) as i64, y0.div_euclid(2) + (y0.rem_euclid(2) != 0) as i64);
                    let (cx1, cy1) = ((x0 + columns as i64 - 1).div_euclid(2), (y0 + rows as i64 - 1).div_euclid(2));
                    let (cc, cr) = ((cx1 - cx0 + 1).max(0) as usize, (cy1 - cy0 + 1).max(0) as usize);
                    let at = |x: i64, y: i64| {
                        let (c, r) = (x - x0, y - y0);
                        (c >= 0 && r >= 0 && (c as usize) < columns && (r as usize) < rows).then(|| heights[r as usize * columns + c as usize]).flatten()
                    };
                    let mut coarse = Vec::with_capacity(cc * cr);
                    for r in 0..cr as i64 {
                        for c in 0..cc as i64 {
                            let (x, y) = (2 * (cx0 + c), 2 * (cy0 + r));
                            let (mut sum, mut weights) = (0.0, 0.0);
                            for dy in -1i64..=1 {
                                for dx in -1i64..=1 {
                                    if let Some(mm) = at(x + dx, y + dy) {
                                        let w = ((2 - dx.abs()) * (2 - dy.abs())) as f64;
                                        sum += w * mm as f64;
                                        weights += w;
                                    }
                                }
                            }
                            coarse.push((at(x, y).is_some() && weights > 0.0).then(|| (sum / weights).round() as i32));
                        }
                    }
                    let step = [2.0 * step[0], 2.0 * step[1]];
                    CarveSurface::Grid { south: cy0 as f64 * step[0] - 90.0, west: cx0 as f64 * step[1] - 180.0, step, columns: cc, rows: cr, heights: coarse }
                }
                other => other,
            };
        }
        CarveArea { surface, ..self.clone() }
    }

    /// Whether a point is inside the outlines.
    pub fn inside(&self, lat: f64, lon: f64) -> bool {
        self.outlines.iter().any(|ring| {
            let mut inside = false;
            for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                if (a[0] > lat) != (b[0] > lat) && lon < a[1] + (lat - a[0]) / (b[0] - a[0]) * (b[1] - a[1]) {
                    inside = !inside;
                }
            }
            inside
        })
    }
}

impl CarveSurface {
    /// The height above the ellipsoid at a point, m, if the surface has
    /// one there.
    pub fn height(&self, lat: f64, lon: f64) -> Option<f64> {
        match self {
            CarveSurface::Plane { lat: at_lat, lon: at_lon, height, east, north } => {
                let (n, e) = metres_per_degree(*at_lat);
                Some(height + (lon - at_lon) * e * east + (lat - at_lat) * n * north)
            }
            CarveSurface::Nodes { .. } => None,
            CarveSurface::Grid { south, west, step, columns, rows, heights } => {
                let (u, v) = ((lon - west) / step[1], (lat - south) / step[0]);
                // A millionth of a step past an edge is on it.
                let (last_u, last_v) = ((*columns - 1) as f64, (*rows - 1) as f64);
                if u < -1e-6 || v < -1e-6 || u > last_u + 1e-6 || v > last_v + 1e-6 {
                    return None;
                }
                let (u, v) = (u.clamp(0.0, last_u), v.clamp(0.0, last_v));
                let (c, r) = ((u.floor() as usize).min(columns - 2), (v.floor() as usize).min(rows - 2));
                let (fu, fv) = (u - c as f64, v - r as f64);
                // A node within a millionth of a step is the sample.
                let near = |f: f64| f < 1e-6 || f > 1.0 - 1e-6;
                if near(fu) && near(fv) {
                    let (c, r) = (c + fu.round() as usize, r + fv.round() as usize);
                    return heights[r * columns + c].map(|mm| mm as f64 / 1000.0);
                }
                let mut sum = 0.0;
                let mut weights = 0.0;
                for (dc, dr, w) in [(0, 0, (1.0 - fu) * (1.0 - fv)), (1, 0, fu * (1.0 - fv)), (0, 1, (1.0 - fu) * fv), (1, 1, fu * fv)] {
                    if let Some(mm) = heights[(r + dr) * columns + c + dc] {
                        sum += w * mm as f64 / 1000.0;
                        weights += w;
                    }
                }
                (weights > 1e-9).then(|| sum / weights)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_is_its_nodes_and_bilinear_between() {
        let s = CarveSurface::Grid { south: 37.0, west: -122.0, step: [0.001, 0.001], columns: 2, rows: 2, heights: vec![Some(1000), Some(2000), Some(3000), None] };
        assert_eq!(s.height(37.0, -122.0), Some(1.0));
        assert_eq!(s.height(37.0, -121.999), Some(2.0));
        assert!((s.height(37.0, -121.9995).unwrap() - 1.5).abs() < 1e-9);
        assert_eq!(s.height(37.001, -121.999), None);
        assert_eq!(s.height(36.999, -122.0), None);
    }

    #[test]
    fn a_coarsened_grid_is_the_blend_of_the_finer_nodes() {
        // Nodes on the lattice of a step of 2^-10 degrees, from lattice
        // column 101 and row 51: the coarse lattice's nodes are the even
        // ones, 102 to 104 and 52 to 54.
        let step = 1.0 / 1024.0;
        let (columns, rows) = (5, 5);
        let heights: Vec<Option<i32>> = (0..rows * columns).map(|n| Some(if n == 2 * columns + 1 { 16000 } else { 0 })).collect();
        let area = CarveArea {
            outlines: vec![],
            shoulder: 0.0,
            surface: CarveSurface::Grid { south: 51.0 * step - 90.0, west: 101.0 * step - 180.0, step: [step, step], columns, rows, heights },
        };
        let CarveSurface::Grid { south, west, step: coarse, columns, rows, heights } = area.coarsened(1).surface else { panic!() };
        assert_eq!((columns, rows), (2, 2));
        assert_eq!((((west + 180.0) / coarse[1]).round(), ((south + 90.0) / coarse[0]).round()), (51.0, 26.0));
        // The lone 16 m node, fine column 1 and row 2 (lattice 102, 53),
        // is beside the coarse node at lattice 102, 52 and 102, 54, a
        // weight of 2 in 16: 2 m.
        assert_eq!(heights, vec![Some(2000), Some(0), Some(2000), Some(0)]);
    }

    #[test]
    fn a_plane_rises_by_its_slopes() {
        let s = CarveSurface::Plane { lat: 37.0, lon: -122.0, height: 10.0, east: 0.01, north: 0.0 };
        let (_, e) = metres_per_degree(37.0);
        assert!((s.height(37.0, -122.0 + 100.0 / e).unwrap() - 11.0).abs() < 1e-9);
    }

    #[test]
    fn a_degree_is_as_the_ellipsoid_has_it() {
        // Against the series for the lengths of a degree on WGS 84,
        // 111,132.954 - 559.822 cos 2φ + 1.175 cos 4φ of latitude and
        // 111,412.84 cos φ - 93.5 cos 3φ + 0.118 cos 5φ of longitude,
        // good to a metre.
        for lat in [0.0f64, 37.0, 60.0] {
            let p = lat.to_radians();
            let series_n = 111_132.954 - 559.822 * (2.0 * p).cos() + 1.175 * (4.0 * p).cos();
            let series_e = 111_412.84 * p.cos() - 93.5 * (3.0 * p).cos() + 0.118 * (5.0 * p).cos();
            let (n, e) = metres_per_degree(lat);
            assert!((n - series_n).abs() < 1.0, "{lat}: {n} against {series_n}");
            assert!((e - series_e).abs() < 1.0, "{lat}: {e} against {series_e}");
        }
    }

    #[test]
    fn a_file_reads_back() {
        let carve = Carve {
            format: CARVE_FORMAT,
            name: "test".into(),
            source: "made up".into(),
            level: 13,
            areas: vec![CarveArea { outlines: vec![vec![[37.0, -122.0], [37.0, -121.9], [37.1, -121.9]]], shoulder: 5.0, surface: CarveSurface::Plane { lat: 37.0, lon: -122.0, height: 1.0, east: 0.0, north: 0.0 } }],
        };
        assert_eq!(Carve::from_json(&carve.to_json()).unwrap(), carve);
        assert!(carve.areas[0].inside(37.01, -121.95));
        assert!(!carve.areas[0].inside(37.09, -121.95));
    }
}
