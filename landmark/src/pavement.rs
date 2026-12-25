//! What an airport lays on the ground: its paved areas and the marks of
//! paint on them, as flat shapes in its plan (`crate::plan`).
//! `<name>.pavement.json`, written by `modeller` from the airport's
//! plan (`crate::aerodrome::pavement`), and read by `landmark_paving`,
//! which lays it on the ground as meshes, by `paver`, which cuts it into
//! the tiles of roads with the network (`road::tile`), and by the tests.
//!
//! # Drawn as a mesh
//!
//! An airport whose landmark is paved as a mesh has this laid on the
//! ground by `landmark_paving` and drawn with the landmark; the rest
//! still have it cut into the tiles of roads by `paver`. README,
//! "Airports".
//!
//! # Shapes
//!
//! An area is an outline with holes, of one surface; areas do not
//! overlap. A mark is a convex quadrilateral of one colour of paint,
//! corners anticlockwise seen from above, laid over the areas and over
//! the marks before it. Plan coordinates are metres east and north.

use glam::DVec2;
use serde::{Deserialize, Serialize};

use crate::plan::Plan;

/// What an area is of, or a mark: the numbers of `road::Surface` for
/// pavement and of `road::tile::Paint`, two on, for paint.
pub mod kind {
    pub const ASPHALT: u8 = 0;
    pub const CONCRETE: u8 = 1;
    pub const WHITE: u8 = 2;
    pub const YELLOW: u8 = 3;
    /// Black paint: the border round a marking on light pavement.
    pub const BLACK: u8 = 4;
    /// How many there are.
    pub const COUNT: u8 = 5;

    /// Whether it is pavement and not paint.
    pub fn paved(kind: u8) -> bool {
        kind <= CONCRETE
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Area {
    /// `kind::ASPHALT` or `kind::CONCRETE`.
    pub kind: u8,
    /// Anticlockwise; the holes clockwise. No ring repeats its first
    /// point.
    pub outline: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    /// A colour of paint: `kind::WHITE`, `YELLOW` or `BLACK`.
    pub kind: u8,
    /// Anticlockwise seen from above.
    pub corners: [[f64; 2]; 4],
}

/// How much light new asphalt and concrete send back, the mean of the
/// page's materials for them (materials.wgsl, `MATERIAL_ROAD` and
/// `MATERIAL_CONCRETE`).
pub fn albedo(kind: u8) -> f64 {
    if kind == kind::CONCRETE { 0.30 } else { 0.12 }
}

/// How much light the pavement sends back, place by place, as surveyed: a
/// grid over the plan, row by row from the south, one character a cell.
/// `'0'` and up are `LEVELS` equal steps from none to `MOST`; a space is
/// where nothing is known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tone {
    pub west: f64,
    pub south: f64,
    /// A cell's side, m.
    pub cell: f64,
    pub rows: Vec<String>,
}

impl Tone {
    /// The most a texel can hold: fresh concrete in the sun sends back 0.40
    /// (American Concrete Pavement Association, "Albedo: A Measure of
    /// Pavement Surface Reflectance", R&T Update 3.05, 2002).
    pub const MOST: f64 = 0.5;
    const LEVELS: f64 = 63.0;

    /// The character of a cell.
    pub fn written(albedo: Option<f64>) -> char {
        albedo.map_or(' ', |a| (b'0' + (a / Self::MOST * Self::LEVELS).round().clamp(0.0, Self::LEVELS) as u8) as char)
    }

    pub fn at(&self, p: DVec2) -> Option<f64> {
        let (column, row) = (((p.x - self.west) / self.cell).floor(), ((p.y - self.south) / self.cell).floor());
        let cell = (column >= 0.0 && row >= 0.0).then(|| self.rows.get(row as usize)?.as_bytes().get(column as usize).copied()).flatten()?;
        (cell != b' ').then(|| (cell - b'0') as f64 / Self::LEVELS * Self::MOST)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pavement {
    pub plan: Plan,
    /// The ground's height above the ellipsoid, m: a point of the plan
    /// is on the ground where the vertical through the plan's origin
    /// puts it at that height (`Plan::on_ellipsoid`). An airport is
    /// level enough that a metre of height moves a point by under a
    /// millimetre.
    pub height: f64,
    pub areas: Vec<Area>,
    /// Individual runway, taxiway and apron footprints and their effective
    /// widths in metres. The paver can resolve them by width before the
    /// finest tile supplies the joined, surveyed surface.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub footprints: Vec<(f64, Area)>,
    /// In the order they are laid down.
    pub marks: Vec<Mark>,
    /// What the survey says of its tone; without one an area has its
    /// kind's (`albedo`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
}

/// Twice the area a ring encloses, positive anticlockwise.
pub fn twice_area(ring: &[[f64; 2]]) -> f64 {
    (0..ring.len()).map(|n| {
        let (a, b) = (ring[n], ring[(n + 1) % ring.len()]);
        a[0] * b[1] - b[0] * a[1]
    }).sum()
}

/// Whether a point is inside rings, by the parity of the sides a ray
/// eastwards from it crosses.
pub fn inside(rings: &[&Vec<[f64; 2]>], p: DVec2) -> bool {
    let mut odd = false;
    for ring in rings {
        for n in 0..ring.len() {
            let (a, b) = (ring[n], ring[(n + 1) % ring.len()]);
            if (a[1] > p.y) != (b[1] > p.y) && a[0] + (p.y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) > p.x {
                odd = !odd;
            }
        }
    }
    odd
}

impl Area {
    pub fn rings(&self) -> Vec<&Vec<[f64; 2]>> {
        std::iter::once(&self.outline).chain(&self.holes).collect()
    }

    pub fn contains(&self, p: DVec2) -> bool {
        inside(&self.rings(), p)
    }

    /// Its area, m².
    pub fn area(&self) -> f64 {
        self.rings().iter().map(|ring| twice_area(ring)).sum::<f64>() / 2.0
    }
}

impl Mark {
    pub fn contains(&self, p: DVec2) -> bool {
        (0..4).all(|n| {
            let (a, b) = (DVec2::from_array(self.corners[n]), DVec2::from_array(self.corners[(n + 1) % 4]));
            (b - a).perp_dot(p - a) >= 0.0
        })
    }

    pub fn middle(&self) -> DVec2 {
        self.corners.iter().fold(DVec2::ZERO, |sum, c| sum + DVec2::from_array(*c)) / 4.0
    }

    /// The longer of its first two sides, m: its length, for a stripe.
    pub fn longer(&self) -> f64 {
        let c = self.corners.map(DVec2::from_array);
        (c[1] - c[0]).length().max((c[2] - c[1]).length())
    }
}

impl Pavement {
    pub fn from_json(json: &str) -> Result<Pavement, String> {
        let pavement: Pavement = serde_json::from_str(json).map_err(|e| e.to_string())?;
        for area in &pavement.areas {
            if !kind::paved(area.kind) || area.outline.len() < 3 || twice_area(&area.outline) <= 0.0 || area.holes.iter().any(|hole| hole.len() < 3 || twice_area(hole) >= 0.0) {
                return Err("an area is not pavement, or its outline does not run anticlockwise and its holes clockwise".into());
            }
        }
        for mark in &pavement.marks {
            if kind::paved(mark.kind) || mark.kind >= kind::COUNT || twice_area(&mark.corners) <= 0.0 {
                return Err(format!("a mark of kind {} is not paint, or runs clockwise", mark.kind));
            }
        }
        Ok(pavement)
    }

    /// West, south, east and north of everything, m.
    pub fn bounds(&self) -> [f64; 4] {
        let points = self.areas.iter().flat_map(|area| area.outline.iter()).chain(self.marks.iter().flat_map(|mark| mark.corners.iter()));
        points.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
    }

    /// What pavement, if any, is at a point, whatever is painted on it.
    pub fn paved(&self, p: DVec2) -> Option<u8> {
        self.areas.iter().find(|area| area.contains(p)).map(|area| area.kind)
    }

    /// What is uppermost at a point: the last mark there, or the
    /// pavement.
    pub fn at(&self, p: DVec2) -> Option<u8> {
        self.marks.iter().rev().find(|mark| mark.contains(p)).map(|mark| mark.kind).or_else(|| self.paved(p))
    }

    /// Latitude and longitude of plan coordinates on the ground, degrees.
    pub fn geodetic(&self, p: DVec2) -> (f64, f64) {
        let at = geodesy::from_ecef(self.plan.on_ellipsoid(p, self.height));
        (at.lat.to_degrees(), at.lon.to_degrees())
    }

    /// The plan coordinates of a position.
    pub fn plan_of(&self, ecef: glam::DVec3) -> DVec2 {
        self.plan.of(ecef).truncate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geodesy::Geodetic;

    #[test]
    fn a_point_is_paved_inside_an_outline_and_not_in_its_holes() {
        let pavement = Pavement {
            plan: Plan::at(Geodetic::from_degrees(37.46, -122.11, 0.0)),
            height: -30.0,
            areas: vec![Area {
                kind: kind::ASPHALT,
                outline: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]],
                holes: vec![vec![[10.0, 10.0], [10.0, 20.0], [20.0, 20.0], [20.0, 10.0]]],
            }],
            footprints: Vec::new(),
            marks: vec![Mark { kind: kind::WHITE, corners: [[5.0, 29.85], [35.0, 29.85], [35.0, 30.15], [5.0, 30.15]] }],
            tone: Some(Tone { west: 0.0, south: 0.0, cell: 20.0, rows: vec!["o ".into(), "  ".into()] }),
        };
        let json = serde_json::to_string(&pavement).unwrap();
        assert_eq!(Pavement::from_json(&json).unwrap(), pavement);
        assert_eq!(pavement.paved(DVec2::new(30.0, 5.0)), Some(kind::ASPHALT));
        assert_eq!(pavement.paved(DVec2::new(15.0, 15.0)), None);
        assert_eq!(pavement.at(DVec2::new(20.0, 30.0)), Some(kind::WHITE));
        assert_eq!(pavement.at(DVec2::new(50.0, 30.0)), None);
        assert!((pavement.areas[0].area() - 1500.0).abs() < 1e-9);
        assert_eq!(pavement.bounds(), [0.0, 0.0, 40.0, 40.0]);
        let mut clockwise = pavement.clone();
        clockwise.areas[0].outline.reverse();
        assert!(Pavement::from_json(&serde_json::to_string(&clockwise).unwrap()).is_err());
    }
}
