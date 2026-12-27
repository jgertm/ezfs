//! The page stores a flight snapshot in each tab’s session storage. A reload can restore that flight.
//! The page writes the snapshot approximately once per second and when the user hides or leaves the tab. See `app/src/resume.rs`.
//!
//! To restore a snapshot, the page checks these values.
//!
//! - The flight settings must match the URL settings that `app/src/start.rs` recognizes.
//! - The aircraft identifier, strip count, and wheel count must match.
//! - The airport runway records must match. A change in runway position can put a restored aircraft off the pavement.
//!
//! The page starts a new flight if it cannot read or use the snapshot.
//!
//! # Format
//!
//! The page stores `Snapshot` as JSON under `KEY`. Numbers retain their values after a round trip.
//! Increase `format` when the meaning of a value changes. The reader rejects an incompatible format.
//! Use `serde(default)` for optional fields in the snapshot, `sim::State`, or `flight::Flight`.

use combat::Combat;
use serde::{Deserialize, Serialize};
use sim::loading::{self, Loading};

use crate::airport::Airport;
use crate::flight::Flight;

/// Where in session storage the snapshot is kept.
pub const KEY: &str = "ezfs.flight";

/// Increase the format version when the meaning of a stored value changes.
pub const FORMAT: u32 = 10;

/// The oldest format the reader accepts. A round of Air Combat in format 8
/// has no armament, and its guns have fewer fields: the defaults replace them.
/// The loads of a flight before format 10 have one station for a pair of tanks.
const OLDEST: u32 = 8;

/// The oldest format whose flight is one of now, but for fields that take
/// their defaults: what a program takes over from another
/// (native/swap/README.md).
const AS_NOW: u32 = 10;

/// Whether a flight written in `format` can be flown on as it is.
pub fn reads(format: u32) -> bool {
    (AS_NOW..=FORMAT).contains(&format)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub format: u32,
    /// The page's settings that define the flight, as `settings` makes
    /// them.
    pub settings: String,
    /// The aircraft's id in the list of aircraft, and how many strips
    /// and wheels its data has.
    pub aircraft: String,
    pub strips: usize,
    pub contacts: usize,
    /// The airport flown from, as its record was.
    pub airport: Airport,
    pub flight: Flight,
    /// The round of Air Combat it flies in, if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combat: Option<Combat>,
}

/// What a snapshot is held to: the page as it now starts.
#[derive(Clone, Copy, Debug)]
pub struct Page<'a> {
    pub settings: &'a str,
    pub aircraft: &'a str,
    pub strips: usize,
    pub contacts: usize,
    pub airport: &'a Airport,
    pub loading: Option<&'a Loading>,
}

/// Why a snapshot is not resumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Unreadable,
    Format,
    Settings,
    Aircraft,
    Shape,
    Airport,
}

/// The settings of a query that define a flight: the pairs of the keys
/// `defining` names, in order, `&` between them. Others (how it is
/// drawn, what is measured, telemetry) do not, and a reload with them
/// changed resumes the flight.
pub fn settings(query: &str, defining: &[&str]) -> String {
    let mut pairs: Vec<&str> = query
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty() && defining.contains(&pair.split('=').next().unwrap_or("")))
        .collect();
    pairs.sort_unstable();
    pairs.join("&")
}

/// The snapshot of a flight on `page`, and of its round of Air Combat.
pub fn save(flight: &Flight, combat: Option<&Combat>, page: &Page) -> Option<String> {
    serde_json::to_string(&Snapshot {
        format: FORMAT,
        settings: page.settings.into(),
        aircraft: page.aircraft.into(),
        strips: page.strips,
        contacts: page.contacts,
        airport: page.airport.clone(),
        flight: *flight,
        combat: combat.cloned(),
    })
    .ok()
}

/// The flight in a snapshot, if it is of the flight `page` would start:
/// the same settings, aircraft and airport.
pub fn restore(json: &str, page: &Page) -> Result<(Flight, Option<Combat>), Refused> {
    #[derive(Deserialize)]
    struct Format {
        format: Option<u32>,
    }
    let format = serde_json::from_str::<Format>(json).map_err(|_| Refused::Unreadable)?.format;
    if !format.is_some_and(|format| (OLDEST..=FORMAT).contains(&format)) {
        return Err(Refused::Format);
    }
    let snapshot: Snapshot = serde_json::from_str(json).map_err(|_| Refused::Unreadable)?;
    if snapshot.settings != page.settings {
        return Err(Refused::Settings);
    }
    if snapshot.aircraft != page.aircraft {
        return Err(Refused::Aircraft);
    }
    if (snapshot.strips, snapshot.contacts) != (page.strips, page.contacts) {
        return Err(Refused::Shape);
    }
    if snapshot.airport != *page.airport {
        return Err(Refused::Airport);
    }
    let older = |loads: loading::Loads| {
        let l = page.loading?;
        let stations = l.stations.iter().filter(|s| !s.halved).count();
        loading::split(l, &loads[..stations]).map(|loads| loading::loads(&loads))
    };
    let loads = if snapshot.format < AS_NOW { snapshot.flight.loads.and_then(older) } else { snapshot.flight.loads };
    Ok((Flight { loads, ..snapshot.flight }, snapshot.combat))
}
