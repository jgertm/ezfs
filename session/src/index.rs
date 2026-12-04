//! The airports a flight can start at, by their four-letter location
//! indicators (ICAO Doc 7910): every airport of the build's aviation
//! data that has one, has a runway with both its ends surveyed, and
//! lies where the build can say where it is exactly and has terrain.
//! The page fetches the index when the pilot asks for an airport, in
//! the menu or with `airport=` in its address (`app/src/start.rs`).
//!
//! # The file
//!
//! `assets/airports/airports.json`, written by `gazetteer` from the
//! FAA's airport data (`//assets/airports:index`). JSON, an `Index`:
//!
//! ```json
//! {
//!   "source": "FAA NASR 2026/11/26",
//!   "airports": [{
//!     "icao": "KSQL",
//!     "ident": "SQL",
//!     "name": "SAN CARLOS",
//!     "runways": [{
//!       "width": 22.86,
//!       "ends": [{"id": "12", "lat": 37.5134617, "lon": -122.2546061, "height": -26.4, "displaced": 0.0},
//!                {"id": "30", "lat": 37.5084867, "lon": -122.2443547, "height": -26.4, "displaced": 0.0}]
//!     }]
//!   }]
//! }
//! ```
//!
//! - `airports` are sorted by `icao`, and no two have the same.
//!   `icao` is four capital letters; `ident` is the aviation
//!   authority's own identifier, which `airport::Airport` carries;
//!   `name` is as the authority writes it.
//! - `lat`, `lon`: degrees in WGS 84 (ITRF2014 at epoch 2010.0), to
//!   1e-7 degrees, a centimetre: the build has taken them there from
//!   the record's datum. `height`: the end's height above the WGS 84
//!   ellipsoid, m, to a centimetre, from the record's elevation above
//!   the national vertical datum and the geoid model that relates it to
//!   the ellipsoid. A start does not use it (the aircraft stands on the
//!   terrain); it is there to check the terrain against.
//! - `width` and `displaced`, how far the end's landing threshold is
//!   from the end, are metres.
//!
//! An airport of the index is an `airport::Airport` (`Index::airport`),
//! and flights start at it as at Palo Alto.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use sim::geodesy::{Geodetic, WGS84};

use crate::airport::{self, Airport};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct End {
    pub id: String,
    pub lat: f64,
    pub lon: f64,
    pub height: f64,
    pub displaced: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Runway {
    pub width: f64,
    pub ends: [End; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub icao: String,
    pub ident: String,
    pub name: String,
    pub runways: Vec<Runway>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Index {
    /// Which data, of which cycle, the index was made from.
    pub source: String,
    pub airports: Vec<Entry>,
}

/// A location indicator as typed: four letters, of any case, with no
/// space inside; in capitals.
pub fn code(text: &str) -> Option<String> {
    let text = text.trim();
    (text.len() == 4 && text.chars().all(|c| c.is_ascii_alphabetic())).then(|| text.to_ascii_uppercase())
}

impl Index {
    /// Reads the index, and refuses one out of order: `entry` looks
    /// airports up by halves.
    pub fn from_json(json: &str) -> Result<Index, String> {
        let index: Index = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if let Some(pair) = index.airports.windows(2).find(|pair| pair[0].icao >= pair[1].icao) {
            return Err(format!("{} before {}: not in order", pair[0].icao, pair[1].icao));
        }
        Ok(index)
    }

    /// The airport whose location indicator is `code`, in capitals.
    pub fn entry(&self, code: &str) -> Option<&Entry> {
        self.airports.binary_search_by(|entry| entry.icao.as_str().cmp(code)).ok().map(|n| &self.airports[n])
    }

    /// The airport whose location indicator is `code`, in capitals, as
    /// flights start at it.
    pub fn airport(&self, code: &str) -> Option<Airport> {
        self.entry(code).map(Entry::airport)
    }

    /// Airports within the given horizontal radius in nautical miles, nearest first.
    /// The catalog has runway ends, so use their centre for each airport.
    pub fn within_radius_nm(&self, from: Geodetic, radius_nm: f64) -> Vec<(&Entry, f64)> {
        let direction = |lat: f64, lon: f64| {
            let (sin_lat, cos_lat) = lat.sin_cos();
            let (sin_lon, cos_lon) = lon.sin_cos();
            DVec3::new(cos_lat * cos_lon, cos_lat * sin_lon, sin_lat)
        };
        let origin = direction(from.lat, from.lon);
        // Great-circle distance using the mean WGS 84 radius (2a + b) / 3.
        let earth_radius_nm = WGS84.a * (1.0 - WGS84.f / 3.0) / 1852.0;
        let mut airports = self
            .airports
            .iter()
            .filter(|entry| !entry.runways.is_empty())
            .map(|entry| {
                let centre: DVec3 = entry
                    .runways
                    .iter()
                    .flat_map(|runway| &runway.ends)
                    .map(|end| direction(end.lat.to_radians(), end.lon.to_radians()))
                    .sum();
                let angle = origin.cross(centre).length().atan2(origin.dot(centre));
                (entry, angle * earth_radius_nm)
            })
            .filter(|(_, distance_nm)| *distance_nm <= radius_nm)
            .collect::<Vec<_>>();
        // The index is in ICAO order, which the stable sort preserves on ties.
        airports.sort_by(|a, b| a.1.total_cmp(&b.1));
        airports
    }
}

impl Entry {
    /// The airport as flights start at it.
    pub fn airport(&self) -> Airport {
        let end = |e: &End| airport::End { id: e.id.clone(), lat: e.lat, lon: e.lon, displaced: e.displaced };
        Airport {
            name: self.name.clone(),
            ident: self.ident.clone(),
            runways: self.runways.iter().map(|r| airport::Runway { width: r.width, ends: [end(&r.ends[0]), end(&r.ends[1])] }).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::atmosphere::Weather;

    const KNOT: f64 = 1852.0 / 3600.0;

    fn end(id: &str, lat: f64, lon: f64, displaced: f64) -> End {
        End { id: id.into(), lat, lon, height: 0.0, displaced }
    }

    /// San Francisco's four runways, roughly where they are: two pairs
    /// of parallels, 10/28 the longer.
    fn sfo() -> Entry {
        let runway = |width, a: End, b: End| Runway { width, ends: [a, b] };
        Entry {
            icao: "KSFO".into(),
            ident: "SFO".into(),
            name: "SAN FRANCISCO INTL".into(),
            runways: vec![
                runway(61.0, end("01L", 37.6077, -122.3826, 0.0), end("19R", 37.6280, -122.3672, 0.0)),
                runway(61.0, end("01R", 37.6063, -122.3811, 0.0), end("19L", 37.6266, -122.3657, 0.0)),
                runway(61.0, end("10L", 37.6287, -122.3934, 0.0), end("28R", 37.6135, -122.3571, 150.0)),
                runway(61.0, end("10R", 37.6266, -122.3934, 0.0), end("28L", 37.6118, -122.3578, 0.0)),
            ],
        }
    }

    #[test]
    fn nearby_uses_the_inclusive_unrounded_distance() {
        let index = Index { source: "test".into(), airports: vec![sfo()] };
        let from = Geodetic::from_degrees(37.2, -122.4, 3_000.0);
        let distance = index.within_radius_nm(from, 100.0)[0].1;
        assert_eq!(index.within_radius_nm(from, distance).len(), 1);
        assert!(index.within_radius_nm(from, distance - 0.001).is_empty());
    }

    #[test]
    fn a_code_is_four_letters_of_either_case() {
        assert_eq!(code("ksql"), Some("KSQL".into()));
        assert_eq!(code(" KsFo "), Some("KSFO".into()));
        assert_eq!(code("EGLL"), Some("EGLL".into()));
        for wrong in ["", "SQL", "KSQLX", "K SQ", "K5QL", "KSQ-", "ÄSQL"] {
            assert_eq!(code(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn airports_are_found_by_code_and_the_index_must_be_in_order() {
        let other = Entry { icao: "KOAK".into(), ident: "OAK".into(), ..sfo() };
        let index = Index { source: "test".into(), airports: vec![other.clone(), sfo()] };
        let json = serde_json::to_string(&index).unwrap();
        let read = Index::from_json(&json).unwrap();
        assert_eq!(read.entry("KSFO").map(|e| e.ident.as_str()), Some("SFO"));
        assert_eq!(read.entry("KOAK").map(|e| e.ident.as_str()), Some("OAK"));
        assert!(read.entry("KSQL").is_none());
        assert!(read.entry("ksfo").is_none(), "codes are looked up in capitals");
        let backwards = Index { source: "test".into(), airports: vec![sfo(), other] };
        assert!(Index::from_json(&serde_json::to_string(&backwards).unwrap()).is_err());
    }

    #[test]
    fn the_runway_is_the_one_most_into_the_wind() {
        let airport = sfo().airport();
        let wind = |from: f64, kt: f64| Weather::wind_from(from.to_radians(), kt * KNOT);
        let chosen = |w: DVec3| airport.into_wind(w).map(|e| e.id.clone()).unwrap_or_default();
        // The sea breeze from the west: 28, of which 28R is the longer.
        assert_eq!(chosen(wind(290.0, 15.0)), "28R");
        // From the south-east: 10L, the longer of 10.
        assert_eq!(chosen(wind(120.0, 8.0)), "10L");
        // From the north: 01, both as long as each other, the first listed.
        assert_eq!(chosen(wind(20.0, 10.0)), "01L");
        // From the south: 19.
        assert_eq!(chosen(wind(200.0, 10.0)), "19R");
        // Calm: the longest runway, from its first end.
        assert_eq!(chosen(DVec3::ZERO), "10L");
        // A breath of air across 10/28 hardly favours an end of 01/19:
        // within half a knot, the longest runway wins.
        assert_eq!(chosen(wind(20.0, 0.3)), "10L");
    }

    #[test]
    fn a_flight_starts_at_the_end_whatever_its_displaced_threshold() {
        let airport = sfo().airport();
        for (id, displaced) in [("28R", 150.0), ("10L", 0.0)] {
            let site = airport.takeoff(id).unwrap();
            assert_eq!(site.displaced, displaced);
            let start = site.start();
            let end = airport.takeoff(id).map(|s| s.on_centreline(-s.length / 2.0)).unwrap();
            let apart = sim::geodesy::to_ecef(start).distance(sim::geodesy::to_ecef(end));
            assert!((apart - airport::DOWN_THE_RUNWAY).abs() < 1e-3, "{id}: {apart} m from the end");
        }
        assert!(airport.takeoff("28C").is_none());
        assert_eq!(airport.site("28C").map(|s| s.heading), airport.takeoff("01L").map(|s| s.heading));
    }
}
