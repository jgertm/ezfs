//! One airport's record in the airport data of the US Federal Aviation
//! Administration's NASR subscription. `<name>.faa.json`, written by
//! `surveyor faa-airport` from the tables of one 28-day cycle
//! (`third_party/faa_nasr`).
//!
//! The columns are defined by `APT_CSV_DATA_STRUCTURE.csv` and
//! "APT DATA LAYOUT" in the subscription's `APT_CSV.zip`; the names
//! below in capitals are theirs. The file is JSON, a `Facility`: what a
//! model of the airport can use, decoded, and under `items` every
//! column of each source row as it stands.
//!
//! # Datums and units
//!
//! As the source has them, converted to metres and nothing else:
//!
//! - Latitudes and longitudes are degrees in NAD 83. The record does
//!   not say which adjustment. Runway ends and reference points come
//!   from surveys to FAA AC 150/5300-18B, which ties them to the
//!   National Spatial Reference System's current adjustment; they are
//!   read as NAD 83(2011) at epoch 2010.0, the frame `geodesy`
//!   transforms. An older survey in NAD 83(HARN) would be off by a few
//!   centimetres more.
//! - Elevations are above mean sea level in NAVD 88, published in feet
//!   to a tenth and held here in metres (the international foot,
//!   0.3048 m).
//!
//! `surveyor airport` takes both to WGS 84 and heights above its
//! ellipsoid with GEOID18.
//!
//! # What the record does not have
//!
//! Taxiways, aprons, buildings, the positions of any light, the place
//! of the beacon, the wind cone or the segmented circle: it says only
//! that the airport has them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The international foot, m.
pub const FOOT: f64 = 0.3048;

/// A row of a table as the source has it, by column name.
pub type Items = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct End {
    /// `RWY_END_ID`: `31`, `09L`.
    pub id: String,
    /// `LAT_DECIMAL` and `LONG_DECIMAL`, degrees, NAD 83. `None` where
    /// the record has no position for the end.
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// `RWY_END_ELEV`, m above mean sea level.
    pub elevation: Option<f64>,
    /// `TRUE_ALIGNMENT`, whole degrees.
    pub true_alignment: Option<f64>,
    /// `DISPLACED_THR_LEN`, m; 0 where the threshold is at the end.
    pub displaced: f64,
    /// `RWY_MARKING_TYPE_CODE`.
    pub markings: String,
    /// `VGSI_CODE`, `VISUAL_GLIDE_PATH_ANGLE` in degrees and
    /// `THR_CROSSING_HGT` in metres.
    pub glide_slope_indicator: Option<String>,
    pub glide_angle: Option<f64>,
    pub threshold_crossing_height: Option<f64>,
    /// `RWY_END_LGTS_FLAG`: runway end identifier lights.
    pub end_identifier_lights: bool,
    /// `APCH_LGT_SYSTEM_CODE`.
    pub approach_lights: Option<String>,
    /// `RIGHT_HAND_TRAFFIC_PAT_FLAG`.
    pub right_traffic: bool,
    pub items: Items,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Runway {
    /// `RWY_ID`: `13/31`.
    pub id: String,
    /// `RWY_LEN` and `RWY_WIDTH`, m.
    pub length: f64,
    pub width: f64,
    /// `SURFACE_TYPE_CODE`.
    pub surface: String,
    /// `RWY_LGT_CODE`: the intensity of the edge lights.
    pub edge_lights: Option<String>,
    /// In the order of `id`.
    pub ends: Vec<End>,
    pub items: Items,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Facility {
    /// The day the cycle takes effect, `EFF_DATE`: `2026/11/26`.
    pub cycle: String,
    /// `ARPT_ID`, `ICAO_ID`, `ARPT_NAME`, `CITY`, `STATE_CODE`.
    pub ident: String,
    pub icao: Option<String>,
    pub name: String,
    pub city: String,
    pub state: String,
    /// The airport reference point: `LAT_DECIMAL`, `LONG_DECIMAL`,
    /// degrees, NAD 83.
    pub lat: f64,
    pub lon: f64,
    /// `ELEV`, m above mean sea level: the highest point of the usable
    /// runways.
    pub elevation: f64,
    /// `BCN_LENS_COLOR` (`WG`: white and green) and `BCN_LGT_SKED`.
    pub beacon: Option<String>,
    pub beacon_schedule: Option<String>,
    /// `TWR_TYPE_CODE`: `ATCT` for a control tower.
    pub tower: Option<String>,
    /// `SEG_CIRCLE_MKR_FLAG`.
    pub segmented_circle: bool,
    /// `WIND_INDCR_FLAG`: `Y` for a wind indicator, `Y-L` for a lighted one.
    pub wind_indicator: Option<String>,
    pub runways: Vec<Runway>,
    pub items: Items,
}

impl Facility {
    pub fn from_json(json: &str) -> Result<Facility, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }
}
