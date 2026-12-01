//! A flight carried across a reload of the page.
//!
//! A reload of the page, by the browser's own reload or by the page
//! when its build has been replaced, fetches the page's files afresh
//! and flies on from where the flight was: the page keeps a snapshot of
//! it in the tab's session storage (`app/src/resume.rs`), written about
//! once a second and when the tab is hidden or left, and reads it as it
//! starts. Session storage is the tab's own: it survives a reload and
//! goes with the tab. Not local storage, which every tab of the site
//! shares (two tabs would overwrite each other's flight) and which
//! outlives the tab (a week-old flight would resume by surprise); not
//! the address, which the pilot reads and types, and which a flight's
//! whole state would swamp.
//!
//! A snapshot resumes only the flight it was taken of:
//!
//! - **The same settings.** It records the page's settings that define
//!   a flight (`settings`, of the keys `app/src/start.rs` names), and an
//!   address with others (another airport, aircraft, time or weather,
//!   typed by hand) is a new start with what it says.
//! - **The same aircraft**, by its id in the list, and of the same shape:
//!   the state has a value for each of the aircraft's strips and wheels,
//!   which mean nothing for an aircraft whose data now has others.
//! - **The same airport**: the whole record of its runways. A flight
//!   standing where a runway used to be is not carried onto a build that
//!   has moved it: when Palo Alto's runway came from the FAA's record
//!   instead of OurAirports, a tab open since went on starting 30 m off
//!   the new centreline, on the grass.
//!
//! A snapshot that cannot be read, or is of another flight, is dropped,
//! and the page starts as it would without one.
//!
//! # The format
//!
//! JSON under the key `KEY`, a `Snapshot`. `format` is raised for a
//! change to what the state means, and a snapshot of another format is
//! dropped. Fields added later, to the snapshot, the flight or the
//! aircraft's state, have `serde(default)`: a snapshot of a build before
//! them still resumes, with their defaults (`sim::State`,
//! `flight::Flight`). Numbers are written so as to be read back exactly:
//! a resumed flight flies on as it would have.

use serde::{Deserialize, Serialize};

use crate::airport::Airport;
use crate::flight::Flight;

/// Where in session storage the snapshot is kept.
pub const KEY: &str = "flightsim.flight";

/// The format: 8, the first with the settings and the aircraft. Raised
/// for a change to what the state means.
pub const FORMAT: u32 = 8;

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
}

/// What a snapshot is held to: the page as it now starts.
#[derive(Clone, Copy, Debug)]
pub struct Page<'a> {
    pub settings: &'a str,
    pub aircraft: &'a str,
    pub strips: usize,
    pub contacts: usize,
    pub airport: &'a Airport,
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

/// The snapshot of a flight on `page`.
pub fn save(flight: &Flight, page: &Page) -> Option<String> {
    serde_json::to_string(&Snapshot {
        format: FORMAT,
        settings: page.settings.into(),
        aircraft: page.aircraft.into(),
        strips: page.strips,
        contacts: page.contacts,
        airport: page.airport.clone(),
        flight: *flight,
    })
    .ok()
}

/// The flight in a snapshot, if it is of the flight `page` would start:
/// the same settings, aircraft and airport.
pub fn restore(json: &str, page: &Page) -> Result<Flight, Refused> {
    #[derive(Deserialize)]
    struct Format {
        format: Option<u32>,
    }
    let format = serde_json::from_str::<Format>(json).map_err(|_| Refused::Unreadable)?.format;
    if format != Some(FORMAT) {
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
    Ok(snapshot.flight)
}
