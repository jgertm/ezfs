//! The trace files of readsb, the program that ADS-B Exchange, adsb.lol
//! and other networks record with: its `README-json.md`, "trace jsons",
//! <https://github.com/wiedehopf/readsb/blob/dev/README-json.md>.
//!
//! A file has an aircraft's address, a time, and a list of entries, each
//! a list itself. By its place in the entry:
//!
//! | Place | Value |
//! |---|---|
//! | 0 | seconds after the file's time |
//! | 1, 2 | latitude and longitude, degrees, WGS 84 |
//! | 3 | pressure altitude, ft, or `"ground"`, or null |
//! | 4 | ground speed, kt, or null |
//! | 5 | true track, degrees; on the ground the true heading; or null |
//! | 6 | flags: 1 a gap in reception came before, 2 a new leg begins, 4 the vertical rate is geometric, 8 the altitude is geometric |
//! | 7 | vertical rate, ft/min, or null |
//! | 8 | more about the aircraft at that time (`aircraft.json`), or null |
//! | 9 | where the position comes from, as `adsb_icao` or `mlat` |
//! | 10 | geometric altitude, ft above the WGS 84 ellipsoid, or null |
//! | 11 | geometric vertical rate, ft/min, or null |
//! | 12 | indicated airspeed, kt, or null |
//! | 13 | roll, degrees, right wing down, or null |
//!
//! Files from before 2022 end at place 8. Flag 1 says that no position
//! came for a while before this one: the position itself is a new one.

use std::io::Read;

use serde_json::Value;

use crate::{FOOT, FOOT_A_MINUTE, KNOT};

/// The most a file may be when it is unpacked, bytes. A day of one
/// aircraft is 1 MB; the longest seen is 6 MB.
pub const MOST: u64 = 64 << 20;

/// What a file says of an aircraft and of its day.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    /// The aircraft's 24-bit ICAO address in hex, small letters. One that
    /// begins with `~` is not from ICAO's list.
    pub icao: String,
    pub registration: Option<String>,
    /// The type designator of ICAO's Doc 8643, as `B738`.
    pub icao_type: Option<String>,
    /// In the order of the file.
    pub reports: Vec<Report>,
}

/// One entry, in SI units. What the aircraft did not send is None.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    /// UTC, POSIX seconds.
    pub utc: f64,
    /// Degrees.
    pub lat: f64,
    pub lon: f64,
    pub on_ground: bool,
    /// m, on the standard atmosphere's scale (geopotential).
    pub pressure_altitude: Option<f64>,
    /// m above the ellipsoid.
    pub height: Option<f64>,
    /// m/s.
    pub ground_speed: Option<f64>,
    /// Degrees true, of the motion over the ground; None on the ground.
    pub track: Option<f64>,
    /// Degrees true, of the nose.
    pub heading: Option<f64>,
    /// m/s, up.
    pub climb: Option<f64>,
    /// m/s.
    pub indicated_airspeed: Option<f64>,
    pub true_airspeed: Option<f64>,
    /// Degrees, right wing down.
    pub bank: Option<f64>,
    /// Where the wind blows from, degrees true, and its speed, m/s.
    pub wind: Option<(f64, f64)>,
    /// The air's temperature, K.
    pub temperature: Option<f64>,
    /// The pressure the crew set on the altimeter, Pa.
    pub qnh: Option<f64>,
    /// The position is worked out from when several receivers heard the
    /// aircraft, not sent by it.
    pub multilaterated: bool,
    /// A new leg begins here.
    pub new_leg: bool,
}

/// The flags of an entry.
const NEW_LEG: u64 = 2;
const GEOMETRIC_ALTITUDE: u64 = 8;

/// 0 °C, K.
const KELVIN: f64 = 273.15;

/// The file's text: a file from an archive is packed with gzip, whatever
/// its name says.
fn text(file: &[u8]) -> Result<Vec<u8>, String> {
    if !file.starts_with(&[0x1f, 0x8b]) {
        return Ok(file.to_vec());
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(file).take(MOST + 1).read_to_end(&mut out).map_err(|e| format!("The program cannot unpack the recording: {e}"))?;
    match out.len() as u64 > MOST {
        true => Err("The recording is too large.".into()),
        false => Ok(out),
    }
}

/// Reads a trace file, packed with gzip or not. An entry without a time
/// or a place is left out.
pub fn read(file: &[u8]) -> Result<Trace, String> {
    let json: Value = serde_json::from_slice(&text(file)?).map_err(|_| "The file is not a recorded flight.".to_string())?;
    let named = |key: &str| json[key].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let (Some(start), Some(entries)) = (json["timestamp"].as_f64(), json["trace"].as_array()) else {
        return Err("The file is not a recorded flight.".into());
    };
    Ok(Trace {
        icao: named("icao").unwrap_or_default().to_ascii_lowercase(),
        registration: named("r"),
        icao_type: named("t").map(|t| t.to_ascii_uppercase()),
        reports: entries.iter().filter_map(|entry| report(start, entry)).collect(),
    })
}

/// One entry of a file that begins at `start`.
fn report(start: f64, entry: &Value) -> Option<Report> {
    let at = |place: usize| entry[place].as_f64();
    let more = |key: &str| entry[8][key].as_f64();
    let flags = entry[6].as_u64().unwrap_or(0);
    let on_ground = entry[3].as_str() == Some("ground");
    let (lat, lon) = (at(1)?, at(2)?);
    let on_earth = lat.abs() <= 90.0 && lon.abs() <= 180.0;
    let geometric = flags & GEOMETRIC_ALTITUDE != 0;
    let (altitude, direction) = (at(3).map(|ft| ft * FOOT), at(5));
    let aloft = |value: Option<f64>| value.filter(|_| !on_ground);
    on_earth.then_some(Report {
        utc: start + at(0)?,
        lat,
        lon,
        on_ground,
        pressure_altitude: altitude.filter(|_| !geometric),
        height: aloft(at(10).or_else(|| more("alt_geom")).map(|ft| ft * FOOT).or(altitude.filter(|_| geometric))),
        ground_speed: at(4).map(|kt| kt * KNOT),
        track: aloft(direction),
        heading: more("true_heading").or(direction.filter(|_| on_ground)),
        climb: aloft(at(11).or_else(|| at(7)).map(|rate| rate * FOOT_A_MINUTE)),
        indicated_airspeed: aloft(at(12).or_else(|| more("ias")).map(|kt| kt * KNOT)),
        true_airspeed: aloft(more("tas").map(|kt| kt * KNOT)),
        bank: aloft(at(13).or_else(|| more("roll"))),
        wind: aloft(more("wd")).zip(more("ws").map(|kt| kt * KNOT)),
        temperature: aloft(more("oat").map(|c| c + KELVIN)),
        qnh: more("nav_qnh").map(|hpa| hpa * 100.0),
        multilaterated: entry[9].as_str().or(entry[8]["type"].as_str()) == Some("mlat"),
        new_leg: flags & NEW_LEG != 0,
    })
}
