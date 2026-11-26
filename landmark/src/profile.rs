//! The height of a bridge's deck in a second survey, for checking the
//! survey it was measured from. `<name>.profile.json`, written by
//! `surveyor profile` from a `Bridge` and lidar that need not be
//! classified.
//!
//! JSON, a `Profile`. At each of the bridge's sections that the survey
//! reaches, it gives the median height above the WGS 84 ellipsoid of
//! the survey's returns in a strip of the roadway either side of the
//! axis, between the offsets `strip`. A median, so that the few returns
//! from vehicles and barriers do not count; on a deck with an even
//! crossfall it is the deck's height in the middle of the strip.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub station: f64,
    /// Median height in the strip left of the axis, m, and how many
    /// returns it is of. `None` with fewer than `MIN_RETURNS`.
    pub left: Option<f64>,
    pub left_returns: u32,
    pub right: Option<f64>,
    pub right_returns: u32,
}

/// A median of fewer returns than this is not given.
pub const MIN_RETURNS: u32 = 12;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// The survey's name in the build, and the coordinate system its
    /// files name.
    pub survey: String,
    pub crs: String,
    /// The strip's near and far edge, as distances from the axis, m.
    pub strip: [f64; 2],
    /// By station: the bridge's own sections.
    pub samples: Vec<Sample>,
}

impl Profile {
    pub fn from_json(json: &str) -> Result<Profile, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }
}
