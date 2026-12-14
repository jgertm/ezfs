//! Where no tree stands: the decks of the map's bridges and the roads
//! on embankments that run up to them, as `modeller spans` writes them
//! (`<bridges>.clear.json`). A tree is left out where its crown reaches
//! over such a road and higher than its underside.
//!
//! # The file
//!
//! JSON, `{"format": 1, "lines": [{"points": [[lat, lon, under], ...],
//! "half": m}]}`: each line is a road's axis, degrees, with the height
//! above the ellipsoid of its underside at each point, m (the soffit of
//! a deck, the roadway of a road on the ground), and half its width, m.

use std::collections::HashMap;
use std::path::Path;

use glam::DVec2;

pub const FORMAT: u32 = 1;

/// How far under a deck's soffit a crown's top must stay, m: chosen.
const HEADROOM: f64 = 0.5;

/// The side of a cell of the index, degrees: about 110 m.
const CELL: f64 = 0.001;

#[derive(serde::Deserialize)]
struct File {
    format: u32,
    lines: Vec<Line>,
}

#[derive(serde::Deserialize)]
struct Line {
    points: Vec<[f64; 3]>,
    half: f64,
}

/// The lines' segments, by the cells they reach.
pub struct Clear {
    segments: Vec<([f64; 3], [f64; 3], f64)>,
    cells: HashMap<(i64, i64), Vec<usize>>,
}

fn cell(lat: f64, lon: f64) -> (i64, i64) {
    ((lat / CELL).floor() as i64, (lon / CELL).floor() as i64)
}

impl Clear {
    pub fn none() -> Clear {
        Clear { segments: Vec::new(), cells: HashMap::new() }
    }

    pub fn read(path: &Path) -> Result<Clear, String> {
        let file: File = serde_json::from_str(&std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?).map_err(|e| format!("{}: {e}", path.display()))?;
        if file.format != FORMAT {
            return Err(format!("{}: format {}, not {FORMAT}", path.display(), file.format));
        }
        let mut clear = Clear::none();
        for line in &file.lines {
            for pair in line.points.windows(2) {
                let n = clear.segments.len();
                clear.segments.push((pair[0], pair[1], line.half));
                // The cells of the segment's box and a cell more, which
                // the widest road and crown are less than.
                let (a, b) = (cell(pair[0][0], pair[0][1]), cell(pair[1][0], pair[1][1]));
                for y in a.0.min(b.0) - 1..=a.0.max(b.0) + 1 {
                    for x in a.1.min(b.1) - 1..=a.1.max(b.1) + 1 {
                        clear.cells.entry((y, x)).or_default().push(n);
                    }
                }
            }
        }
        Ok(clear)
    }

    /// Whether a tree whose root is at a point, `ground` above the
    /// ellipsoid, with a crown `height` tall and `radius` wide, reaches
    /// into a road's space.
    pub fn blocks(&self, lat: f64, lon: f64, ground: f64, height: f64, radius: f64) -> bool {
        let Some(near) = self.cells.get(&cell(lat, lon)) else { return false };
        let per = road_design::dimensions::metres_per_degree(lat);
        let to = |p: [f64; 3]| DVec2::new((p[1] - lon) * per[0], (p[0] - lat) * per[1]);
        near.iter().any(|&n| {
            let (a, b, half) = self.segments[n];
            let (pa, pb) = (to(a), to(b));
            let ab = pb - pa;
            let t = (-pa).dot(ab) / ab.length_squared().max(1e-9);
            let t = t.clamp(0.0, 1.0);
            let distance = (pa + ab * t).length();
            let under = a[2] + (b[2] - a[2]) * t;
            distance < half + radius && ground + height > under - HEADROOM
        })
    }
}
