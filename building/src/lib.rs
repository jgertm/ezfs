//! Ordinary buildings, by rule, from data: what the build knows of each
//! (`Building`), the rules that fill what the data leaves open (`rules`),
//! the levels of detail the page draws them at (`lod`), the tiles it
//! fetches them in (`tile`) and the triangles it makes of them (`mesh`).
//! README, "Buildings".
//!
//! Positions are latitudes and longitudes in degrees, WGS 84, and
//! heights above its ellipsoid, as everywhere. Shapes are worked out in
//! a plane tangent to the ellipsoid at a building's or a block's middle
//! (`shape::Plane`), metres east and north: a few hundred metres across,
//! that plane is the ellipsoid to well under a millimetre.

pub mod commercial;
pub mod hip;
pub mod house;
pub mod look;
pub mod lod;
pub mod mesh;
pub mod record;
pub mod rules;
pub mod shape;
pub mod tile;

use serde::{Deserialize, Serialize};

/// What a building is, as far as how it looks and how tall it is likely
/// to be: OpenStreetMap's `building=*` folded into a few kinds
/// (`rules::kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    /// A house: `house`, `detached`, `semidetached_house`, `terrace`,
    /// `bungalow`, `cabin`, `static_caravan`, `houseboat`, `farm`.
    House,
    /// Flats: `apartments`, `residential`, `dormitory`.
    Flats,
    /// Shops, offices, hotels: `commercial`, `retail`, `office`, `hotel`, `mixed_use`.
    Commercial,
    /// `industrial`, `warehouse`, `manufacture`, `hangar`.
    Industrial,
    /// Schools, hospitals, churches, government: `school`, `university`,
    /// `college`, `hospital`, `church`, `civic`, `government`, `public`.
    Civic,
    /// Small and unheated: `garage`, `garages`, `carport`, `shed`, `roof`,
    /// `barn`, `greenhouse`, `stable`, `farm_auxiliary`.
    Shed,
    /// Anything else, and `yes`, which says nothing.
    Other,
}

impl Kind {
    pub const ALL: [Kind; 7] = [Kind::House, Kind::Flats, Kind::Commercial, Kind::Industrial, Kind::Civic, Kind::Shed, Kind::Other];

    pub fn code(self) -> u8 {
        Kind::ALL.iter().position(|&k| k == self).expect("every kind is listed") as u8
    }

    pub fn from_code(code: u8) -> Result<Kind, String> {
        Kind::ALL.get(code as usize).copied().ok_or(format!("no kind of building {code}"))
    }
}

/// The shape of a roof as drawn. Others the map names are drawn flat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Roof {
    Flat,
    /// Two slopes meeting at a ridge along the longer side, the short
    /// sides' walls running up to it.
    Gabled,
    /// Four slopes: a ridge along the longer side, the short sides
    /// sloping too.
    Hipped,
    /// Slopes from every side to one point over the middle.
    Pyramidal,
}

impl Roof {
    pub const ALL: [Roof; 4] = [Roof::Flat, Roof::Gabled, Roof::Hipped, Roof::Pyramidal];

    pub fn code(self) -> u8 {
        Roof::ALL.iter().position(|&r| r == self).expect("every roof is listed") as u8
    }

    pub fn from_code(code: u8) -> Result<Roof, String> {
        Roof::ALL.get(code as usize).copied().ok_or(format!("no kind of roof {code}"))
    }
}

/// Where a building's height came from, in the order they are taken
/// (`rules`; README, "Buildings").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Basis {
    /// OpenStreetMap's `height`.
    Map,
    /// An obstacle of the FAA's file, a building, standing inside it and
    /// taller than the map has it.
    Obstacle,
    /// A lidar survey: its roof over the ground beside it, both in the
    /// same survey.
    Lidar,
    /// OpenStreetMap's `building:levels`, times a storey's height.
    Levels,
    /// Microsoft's estimate from imagery, under `rules::TRUSTED`.
    Microsoft,
    /// Microsoft's estimate, over `rules::TRUSTED`, raised to the kind's rule.
    MicrosoftFloor,
    /// The kind's rule, with nothing else to go by.
    Rule,
    /// A height the build's overrides give, each with its source, where
    /// the map's is wrong (`assets/buildings/overrides.json`): first of
    /// all.
    Override,
}

impl Basis {
    pub const ALL: [Basis; 8] = [Basis::Map, Basis::Obstacle, Basis::Lidar, Basis::Levels, Basis::Microsoft, Basis::MicrosoftFloor, Basis::Rule, Basis::Override];

    pub fn code(self) -> u8 {
        Basis::ALL.iter().position(|&b| b == self).expect("every basis is listed") as u8
    }

    pub fn from_code(code: u8) -> Result<Basis, String> {
        Basis::ALL.get(code as usize).copied().ok_or(format!("no basis {code}"))
    }
}

/// Where a footprint came from: its id there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Source {
    Way(i64),
    Relation(i64),
    /// Microsoft's: the quadkey's file and the line in it.
    Microsoft(u32, u32),
    /// A block of buildings merged at a coarse level: its first member's.
    Block(i64),
}

impl Source {
    /// One number for the file: the id shifted left two bits, the low
    /// two saying which.
    pub fn code(self) -> i64 {
        match self {
            Source::Way(id) => id << 2,
            Source::Relation(id) => (id << 2) | 1,
            Source::Microsoft(file, line) => ((((file as i64) << 32) | line as i64) << 2) | 2,
            Source::Block(id) => (id << 2) | 3,
        }
    }

    pub fn from_code(code: i64) -> Source {
        let id = code >> 2;
        match code & 3 {
            0 => Source::Way(id),
            1 => Source::Relation(id),
            2 => Source::Microsoft((id >> 32) as u32, id as u32),
            _ => Source::Block(id),
        }
    }
}

/// A building as the build knows it once its height is settled.
#[derive(Clone, Debug, PartialEq)]
pub struct Building {
    pub source: Source,
    pub kind: Kind,
    pub roof: Roof,
    /// The outline and any courtyards: `[lat, lon]`, degrees, not closed;
    /// the outline anticlockwise seen from above, courtyards clockwise.
    pub rings: Vec<Vec<[f64; 2]>>,
    /// The height of the ground at its foot, the lowest of the finest
    /// terrain under its corners and its middle, above the ellipsoid, m.
    pub base: f64,
    /// From the ground to the top of its walls (the eaves of a pitched
    /// roof, the parapet of a flat one), m.
    pub height: f64,
    /// From the eaves to the ridge of a pitched roof, m; 0 when flat.
    pub rise: f64,
    pub basis: Basis,
    /// The survey allows an inferred commercial profile.
    pub commercial: bool,
    /// What the map says it is made of (`look`).
    pub style: look::Style,
}

impl Building {
    /// The highest point above the ground, m.
    pub fn top(&self) -> f64 {
        self.height + self.rise
    }
}
