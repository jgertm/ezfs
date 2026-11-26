//! One bridge's record in the National Bridge Inventory of the US
//! Federal Highway Administration. `<name>.nbi.json`, written by
//! `surveyor nbi-record` from a state's file of a year.
//!
//! The inventory's items are defined by the "Recording and Coding Guide
//! for the Structure Inventory and Appraisal of the Nation's Bridges",
//! FHWA-PD-96-001, December 1995, with its errata:
//! <https://www.fhwa.dot.gov/bridge/mtguide.pdf>. Item numbers below are
//! the guide's. The file is JSON, a `Record`: the items a model of the
//! bridge can use, decoded, in metres and degrees, and under `items`
//! every column of the source as it stands, by its name there (the
//! item's name and number, `STRUCTURE_LEN_MT_049`).
//!
//! What the numbers mean, and how far to trust them:
//!
//! - Lengths are in metres to a tenth. The inventory was collected in
//!   feet in most states and converted.
//! - `structure_length` (item 49) is measured along the centreline of
//!   the roadway between the backs of the abutments' backwalls, or
//!   between the paving notches. `max_span` (48) is between centres of
//!   bearings.
//! - `main_spans` (45) counts the spans of the main unit, the one of
//!   the main structure type, and `approach_spans` (46) the rest. Which
//!   spans the state counted as which is not recorded.
//! - `navigation_vertical_clearance` (39) is the least clearance over
//!   the navigable channel, above the datum the US Coast Guard's permit
//!   uses: mean high water where there is a tide.
//!   `navigation_horizontal_clearance` (40) is the width of that
//!   channel between fenders or piers.
//! - `lat` and `lon` (16, 17) are "the point of beginning of the bridge
//!   in the direction of the inventory, or another consistent point",
//!   to a hundredth of an arc-second, in no stated datum: good for
//!   finding the bridge, not for placing it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What a part of a bridge is made of, and how: items 43 and 44.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Structure {
    /// Item 43A or 44A, a digit.
    pub material_code: String,
    /// The guide's words for it.
    pub material: String,
    /// Item 43B or 44B, two digits.
    pub design_code: String,
    pub design: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// Where the record is from: the inventory's year.
    pub year: u32,
    /// Item 1: the state's FIPS code, as the file has it.
    pub state: String,
    /// Item 8: the state's own number for the structure, 15 characters
    /// with its blanks.
    pub structure_number: String,
    /// Item 6A: what the bridge crosses.
    pub features_intersected: String,
    /// Item 7: what it carries.
    pub facility_carried: String,
    /// Item 9: where it is, in the state's words.
    pub location: String,
    /// Items 16 and 17, degrees, east positive.
    pub lat: f64,
    pub lon: f64,
    /// Item 27.
    pub year_built: u32,
    /// Item 28A: lanes on the structure.
    pub lanes_on: u32,
    /// Item 28B: lanes under it.
    pub lanes_under: u32,
    /// Item 34: degrees between the piers and a line square to the
    /// roadway. `None` where it varies (coded 99).
    pub skew: Option<f64>,
    /// Item 39, m. `None` where there is no navigation (item 38).
    pub navigation_vertical_clearance: Option<f64>,
    /// Item 40, m.
    pub navigation_horizontal_clearance: Option<f64>,
    /// Item 43: the main spans.
    pub main: Structure,
    /// Item 44: the approach spans. `None` where there are none.
    pub approach: Option<Structure>,
    /// Item 45.
    pub main_spans: u32,
    /// Item 46.
    pub approach_spans: u32,
    /// Item 48, m.
    pub max_span: f64,
    /// Item 49, m.
    pub structure_length: f64,
    /// Items 50A and 50B: the widths of the left and right kerbs or
    /// sidewalks, m, left and right looking along the inventory route.
    pub left_sidewalk: f64,
    pub right_sidewalk: f64,
    /// Item 51: roadway width between kerbs, m. Of both carriageways
    /// where a median is on the structure, the median left out.
    pub roadway_width: f64,
    /// Item 52: deck width, out to out, m.
    pub deck_width: f64,
    /// Item 32: the roadway approaching the bridge, shoulders included, m.
    pub approach_roadway_width: f64,
    /// Item 33: 0 no median, 1 open, 2 closed with a mountable barrier
    /// or none, 3 closed with a barrier that cannot be mounted.
    pub median_code: String,
    /// Every column of the source, by its name there.
    pub items: BTreeMap<String, String>,
}

impl Record {
    pub fn from_json(json: &str) -> Result<Record, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    /// Items 45 and 46 together.
    pub fn spans(&self) -> u32 {
        self.main_spans + self.approach_spans
    }
}

/// Item 43A: kind of material and design. The guide's table.
pub fn material(code: &str) -> Option<&'static str> {
    Some(match code {
        "1" => "concrete",
        "2" => "concrete continuous",
        "3" => "steel",
        "4" => "steel continuous",
        "5" => "prestressed concrete",
        "6" => "prestressed concrete continuous",
        "7" => "wood or timber",
        "8" => "masonry",
        "9" => "aluminum, wrought iron or cast iron",
        "0" => "other",
        _ => return None,
    })
}

/// Item 43B: type of design and construction. The guide's table.
pub fn design(code: &str) -> Option<&'static str> {
    Some(match code {
        "01" => "slab",
        "02" => "stringer, multi-beam or girder",
        "03" => "girder and floorbeam system",
        "04" => "tee beam",
        "05" => "box beam or girders, multiple",
        "06" => "box beam or girders, single or spread",
        "07" => "frame",
        "08" => "orthotropic",
        "09" => "truss, deck",
        "10" => "truss, thru",
        "11" => "arch, deck",
        "12" => "arch, thru",
        "13" => "suspension",
        "14" => "stayed girder",
        "15" => "movable, lift",
        "16" => "movable, bascule",
        "17" => "movable, swing",
        "18" => "tunnel",
        "19" => "culvert",
        "20" => "mixed types",
        "21" => "segmental box girder",
        "22" => "channel beam",
        "00" => "other",
        _ => return None,
    })
}

/// Items 16 and 17: degrees, minutes and seconds to a hundredth run
/// together, `37295694` for 37° 29' 56.94". Longitudes have three
/// digits of degrees and are west.
pub fn degrees(dms: &str) -> Option<f64> {
    let n: u64 = dms.trim().parse().ok()?;
    let (seconds, minutes, degrees) = ((n % 10_000) as f64 / 100.0, n / 10_000 % 100, n / 1_000_000);
    (n > 0 && seconds < 60.0 && minutes < 60)
        .then(|| degrees as f64 + minutes as f64 / 60.0 + seconds / 3600.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_are_degrees_minutes_seconds() {
        assert!((degrees("37295694").unwrap() - (37.0 + 29.0 / 60.0 + 56.94 / 3600.0)).abs() < 1e-12);
        assert!((degrees("122074218").unwrap() - (122.0 + 7.0 / 60.0 + 42.18 / 3600.0)).abs() < 1e-12);
        assert_eq!(degrees("0"), None);
        assert_eq!(degrees("37996000"), None);
    }

    #[test]
    fn codes_have_the_guides_words() {
        assert_eq!(material("4"), Some("steel continuous"));
        assert_eq!(design("05"), Some("box beam or girders, multiple"));
        assert_eq!(design("5"), None);
    }
}
