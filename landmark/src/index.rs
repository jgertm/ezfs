//! The landmarks the page can draw: `landmarks.json`, written by
//! `modeller index` from the entry each landmark's generator writes
//! beside its meshes, `<name>.landmark.json`.
//!
//! # Who owns a landmark
//!
//! Not a terrain tile. A bridge of 2.6 km lies across three tiles of
//! the finest level and across a tile edge at every level below 9; a
//! tile that owned it would have to be the one tile loaded whenever any
//! part of the bridge is in sight, and tiles are loaded by what part of
//! the ground is sharp enough, not by what stands on it. So a landmark
//! is a thing of its own, with its own bounds and its own levels of
//! detail, chosen from the same eye by the same measure as the terrain
//! (pixels per metre at the nearest point of its bounds), and fetched as
//! tiles are: under a digest, the coarse levels first.
//!
//! What a landmark shares with the tiles is its address. `tile` is the
//! tile that would list it in an index that is a tree like the
//! terrain's: the deepest tile that holds its centre and is at least
//! twice its radius across both ways (Ulrich's loose quadtree: a thing
//! is filed by its centre at the level its size picks, and never moves
//! up because it straddles an edge). A camera then looks for landmarks
//! in the tiles near it at each level, and no tile's list grows with
//! the world. Today there is one landmark, the list is one file and
//! `tile` is not yet used to find anything.
//!
//! # Which level is drawn
//!
//! A level made to a tolerance of t metres is good while t comes to no
//! more than `FLAT_ENOUGH` pixels at the nearest point of the
//! landmark's box: the measure the terrain thins its triangles by.
//! `level` picks the coarsest that is. Parts thinner than a pixel are
//! not left out when they get small: the page draws them a pixel wide
//! and fainter, and only once a part would cover less than `GONE` of a
//! pixel's width is it faded out altogether (`landmark.wgsl`). A
//! generator may therefore leave a part out of a level of tolerance t
//! if it is no thicker than `GONE * t / FLAT_ENOUGH`: by the time that
//! level is drawn, the part has faded out. `visible` says the same of
//! the whole landmark.

use geodesy::Geodetic;
use glam::DVec3;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use terrain::TileId;

pub const FORMAT: u32 = 1;

/// A level is drawn while its tolerance is no more than this many
/// pixels: `FLAT_ENOUGH` in `app/src/terrain_view.rs`, for the terrain.
pub const FLAT_ENOUGH: f64 = 1.0;

/// A part whose thickness comes to less than this share of a pixel is
/// not drawn. Mirrored in `render/shaders/landmark.wgsl`.
pub const GONE: f64 = 1.0 / 16.0;

/// The thickest a part may be to be left out of a level of `tolerance`.
pub fn left_out(tolerance: f64) -> f64 {
    GONE * tolerance / FLAT_ENOUGH
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    /// How far the shape may be from the finest level's, m.
    pub tolerance: f64,
    /// Where the file is served, from the site's root.
    pub path: String,
    /// The file's size, bytes, and as inflated.
    pub bytes: u64,
    pub inflated: u64,
    /// Of the file: it is asked for as `<path>?v=<digest>` and never
    /// changes at that address.
    pub digest: String,
    pub triangles: u64,
}

/// The lights a landmark has: a `lights::Set`, JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lights {
    /// Where the file is served, its size and its digest, as a level's.
    pub path: String,
    pub bytes: u64,
    pub digest: String,
    pub count: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    /// Notices the page must show while it draws the landmark.
    pub attribution: Vec<String>,
    /// A box that holds every level: its middle, ECEF, m, and three
    /// vectors at right angles from the middle to the middles of three
    /// of its faces.
    pub centre: [f64; 3],
    pub half: [[f64; 3]; 3],
    /// The radius of the sphere about `centre` that holds the box, m.
    pub radius: f64,
    /// How thick its thickest part is, m: when that is `GONE` of a
    /// pixel, nothing of it is drawn.
    pub thickness: f64,
    /// The tile that would list it: level, x, y. See the module's notes.
    pub tile: [u32; 3],
    /// Finest first.
    pub levels: Vec<Level>,
    /// Its lights, if it has any: drawn whenever they are in sight, at
    /// night (README, "Lights").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lights: Option<Lights>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Index {
    pub format: u32,
    pub landmarks: Vec<Entry>,
    /// Sets of lights that belong to no landmark: a region's obstacles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<Lights>,
}

impl Index {
    pub fn from_json(json: &str) -> Result<Index, String> {
        let index: Index = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if index.format != FORMAT {
            return Err(format!("landmark index format {}, not {FORMAT}", index.format));
        }
        Ok(index)
    }
}

/// A file's digest: the first eight bytes of its SHA-256, in hex.
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// The tile that lists a landmark of this centre and radius: the
/// deepest that holds the centre and is at least `2 * radius` across,
/// from west to east at the centre's latitude and from south to north.
pub fn owner(centre: DVec3, radius: f64) -> TileId {
    let g = geodesy::from_ecef(centre);
    let (lat, lon) = (g.lat.to_degrees(), g.lon.to_degrees());
    let foot = |lat: f64, lon: f64| geodesy::to_ecef(Geodetic::from_degrees(lat, lon, 0.0));
    let fits = |level: u8| {
        let id = TileId::containing(level, lat, lon);
        let (south, west, size) = (id.south(), id.west(), id.size());
        // Its width where the landmark is, and its height.
        let across = foot(lat, west).distance(foot(lat, west + size));
        let up = foot(south, west).distance(foot(south + size, west));
        across.min(up) >= 2.0 * radius
    };
    let level = (1..=24).take_while(|&level| fits(level)).last().unwrap_or(0);
    TileId::containing(level, lat, lon)
}

impl Entry {
    pub fn centre(&self) -> DVec3 {
        DVec3::from_array(self.centre)
    }

    /// How far a point is from the box, m: 0 inside it.
    pub fn distance(&self, point: DVec3) -> f64 {
        let from_centre = point - self.centre();
        self.half
            .iter()
            .map(|&half| {
                let half = DVec3::from_array(half);
                let length = half.length();
                (from_centre.dot(half / length).abs() - length).max(0.0)
            })
            .fold(0.0, |sum: f64, d| sum + d * d)
            .sqrt()
    }

    /// Whether anything of it is drawn where a metre is
    /// `pixels_per_metre` pixels.
    pub fn visible(&self, pixels_per_metre: f64) -> bool {
        self.thickness * pixels_per_metre >= GONE
    }

    /// The level to draw where a metre is `pixels_per_metre` pixels at
    /// the nearest point of the box: the coarsest that is close enough,
    /// or the finest there is.
    pub fn level(&self, pixels_per_metre: f64) -> usize {
        (0..self.levels.len())
            .rev()
            .find(|&n| self.levels[n].tolerance * pixels_per_metre <= FLAT_ENOUGH)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Entry {
        let centre = geodesy::to_ecef(Geodetic::from_degrees(37.5, -122.1, 0.0));
        let local = geodesy::local(centre);
        let axis = |ned: DVec3| (local.frame * ned).to_array();
        Entry {
            name: "A bridge".into(),
            attribution: Vec::new(),
            centre: centre.to_array(),
            half: [axis(DVec3::new(0.0, 1300.0, 0.0)), axis(DVec3::new(15.0, 0.0, 0.0)), axis(DVec3::new(0.0, 0.0, 30.0))],
            radius: 1301.0,
            thickness: 26.0,
            tile: [0, 0, 0],
            lights: None,
            levels: [0.1, 0.4, 1.6, 6.4, 25.6]
                .iter()
                .map(|&tolerance| Level { tolerance, path: String::new(), bytes: 0, inflated: 0, digest: String::new(), triangles: 0 })
                .collect(),
        }
    }

    #[test]
    fn the_level_follows_the_distance() {
        let entry = entry();
        // 720 pixels of 55 degrees: a metre a kilometre away is 0.69 pixels.
        let per_metre = |distance: f64| 720.0 / (2.0 * (55f64.to_radians() / 2.0).tan()) / distance;
        assert_eq!(entry.level(per_metre(20.0)), 0);
        assert_eq!(entry.level(per_metre(200.0)), 0);
        assert_eq!(entry.level(per_metre(300.0)), 1);
        assert_eq!(entry.level(per_metre(1500.0)), 2);
        assert_eq!(entry.level(per_metre(5000.0)), 3);
        assert_eq!(entry.level(per_metre(20_000.0)), 4);
        assert_eq!(entry.level(per_metre(2_000_000.0)), 4);
        // A deck 26 m wide is a sixteenth of a pixel 288 km away.
        assert!(entry.visible(per_metre(280_000.0)) && !entry.visible(per_metre(290_000.0)));
    }

    #[test]
    fn distance_is_to_the_box_not_its_sphere() {
        let entry = entry();
        let local = geodesy::local(entry.centre());
        let at = |north: f64, east: f64, up: f64| entry.centre() + local.frame * DVec3::new(north, east, -up);
        assert_eq!(entry.distance(at(0.0, 900.0, 10.0)), 0.0);
        assert!((entry.distance(at(515.0, 900.0, 0.0)) - 500.0).abs() < 1e-6);
        assert!((entry.distance(at(0.0, 1600.0, 430.0)) - 500.0).abs() < 1e-6);
    }

    #[test]
    fn a_landmark_is_filed_by_its_size() {
        let centre = geodesy::to_ecef(Geodetic::from_degrees(37.507, -122.117, 0.0));
        // Level 12's tiles are 4.9 km from south to north and 3.9 km
        // across here; level 13's half that.
        assert_eq!(owner(centre, 1330.0).level, 12);
        assert_eq!(owner(centre, 900.0).level, 13);
        assert_eq!(owner(centre, 25.0).level, 18);
        assert_eq!(owner(centre, 1330.0), TileId::containing(12, 37.507, -122.117));
        assert_eq!(digest(b"abc"), "ba7816bf8f01cfea");
    }
}
