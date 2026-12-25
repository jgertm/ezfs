//! A flight whose path is known, written down as a receiver does, with
//! its steps and its errors, and read back.

use std::io::Write;

use flightpath::Point;
use recording::legs::{choose, legs, sound};
use recording::link::Wanted;
use recording::path::{World, height_of, path, true_airspeed};
use recording::trace::{Report, read};
use recording::{DAY, FOOT, KNOT};
use serde_json::{Value, json};
use sim::atmosphere::Weather;

/// 2026-06-21 00:00 UTC.
const MIDNIGHT: f64 = 1_782_000_000.0;
/// The weather of the flight: warm air and a low pressure.
const WARM: f64 = 15.0;
const QNH: f64 = 100_000.0;
/// The geoid where it flies, m.
const GEOID: f64 = -32.0;

fn weather() -> Weather {
    Weather { temperature_offset: WARM, sea_level_pressure: QNH, ..Weather::STANDARD }
}

/// How high the pressure altitude `h` (m, below 11 km) is in air `WARM`
/// warmer than standard at every pressure: the hydrostatic equation
/// solved, by hand, for the standard's 288.15 K and 6.5 K/km.
fn by_hand(h: f64, warm: f64) -> f64 {
    let up_to = |h: f64| h - warm / 0.0065 * (1.0 - 0.0065 * h / 288.15).ln();
    let sea = 44_330.77 * (1.0 - (QNH / 101_325.0f64).powf(0.190_263));
    let geopotential = up_to(h) - up_to(sea);
    6_356_766.0 * geopotential / (6_356_766.0 - geopotential)
}

/// Where the aircraft is `t` seconds after it leaves the ground at
/// `from`: it climbs at 10 m/s to 9 km, at 150 m/s to the north-east.
/// Degrees, and the pressure altitude, m.
fn truth(from: (f64, f64), t: f64) -> (f64, f64, f64) {
    let gone = 150.0 * t / 111_000.0;
    (from.0 + gone * 0.5f64.sqrt(), from.1 + gone * 0.5f64.sqrt() / from.0.to_radians().cos(), (10.0 * t).min(9000.0))
}

fn stepped(value: f64, step: f64) -> f64 {
    (value / step).round() * step
}

/// An entry of the file for each 8 s of `length` s, from `start` s into
/// the day. The first two are on the ground.
fn flight(from: (f64, f64), start: f64, length: f64, geometric: impl Fn(usize) -> bool) -> Vec<Value> {
    let ground = (0..2).map(|n| json!([start - 16.0 + 8.0 * n as f64, from.0, from.1 + 1e-5 * n as f64, "ground", 0.5, 45.0, if n == 0 { 3 } else { 0 }, null, null, "adsb_icao", null, null, null, null]));
    let air = (0..(length / 8.0) as usize).map(|n| {
        let t = 8.0 * n as f64;
        let (lat, lon, h) = truth(from, t);
        let up = if h < 9000.0 { 1984 } else { 0 };
        let above = geometric(n).then(|| stepped((by_hand(h, WARM) + GEOID) / FOOT, 25.0));
        json!([start + t, stepped(lat, 1e-6), stepped(lon, 1e-6), stepped(h / FOOT, 25.0), stepped(150.0 / KNOT, 0.1), 45.0, 0, up, null, "adsb_icao", above, above.map(|_| up), 250, -1.5])
    });
    ground.chain(air).collect()
}

fn file(entries: Vec<Value>) -> Vec<u8> {
    json!({"icao": "A1B2C3", "r": "N123EZ", "t": "C172", "timestamp": MIDNIGHT, "trace": entries}).to_string().into_bytes()
}

fn flown(file: &[u8]) -> Vec<Vec<Report>> {
    legs(&sound(&read(file).unwrap()))
}

fn points(reports: &[Report]) -> Vec<Point> {
    path(reports, &World { weather: weather(), sea_level: &|_, _| GEOID, ground: &|_, _| Some(3.0 + GEOID) }).unwrap().points().to_vec()
}

/// How far the path is from the flight, m: along the ground at the most,
/// and in height.
fn error(points: &[Point], from: (f64, f64), start: f64) -> (f64, f64) {
    points.iter().filter(|p| !p.on_ground).fold((0.0, 0.0), |(far, high), p| {
        let (lat, lon, h) = truth(from, p.utc - MIDNIGHT - start);
        let [there, here] = [(lat, lon), (p.lat.to_degrees(), p.lon.to_degrees())].map(|(lat, lon)| geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, 0.0)));
        (f64::max(far, (there - here).length()), f64::max(high, (p.height - by_hand(h, WARM) - GEOID).abs()))
    })
}

const OAKLAND: (f64, f64) = (37.72, -122.22);
const SYDNEY: (f64, f64) = (-33.95, 151.18);

#[test]
fn the_path_is_the_flight() {
    // Heights as sent; as the pressure altitude and the weather give them;
    // and from the pressure altitude where most reports have no height.
    // A height is sent in steps of 25 ft, so it is half a step off.
    for (geometric, allowed) in [((|_| true) as fn(usize) -> bool, 3.9), (|_| false, 4.5), (|n| n % 10 == 0, 8.0)] {
        for from in [OAKLAND, SYDNEY] {
            let legs = flown(&file(flight(from, 3600.0, 2000.0, geometric)));
            assert_eq!(legs.len(), 1);
            let points = points(&legs[0]);
            assert_eq!(points.len(), 252);
            assert!(points[0].on_ground && points[0].height == 3.0 + GEOID, "{:?}", points[0]);
            let (far, high) = error(&points, from, 3600.0);
            assert!(far < 0.2 && high < allowed, "{far} m along, {high} m in height, of {allowed}");
            let p = points[100];
            assert!((p.track.unwrap() - 45f64.to_radians()).abs() < 1e-9 && (p.bank.unwrap() + 1.5f64.to_radians()).abs() < 1e-9);
            assert!((p.vertical_speed.unwrap() - 10.08).abs() < 0.01);
        }
    }
}

#[test]
fn a_file_from_the_archive_is_packed() {
    let plain = file(flight(OAKLAND, 3600.0, 400.0, |_| true));
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(&plain).unwrap();
    let got = read(&packed.finish().unwrap()).unwrap();
    assert_eq!(got, read(&plain).unwrap());
    assert_eq!((got.icao.as_str(), got.icao_type.as_deref(), got.registration.as_deref()), ("a1b2c3", Some("C172"), Some("N123EZ")));
}

#[test]
fn what_is_no_recording_is_refused() {
    for bad in [&b""[..], b"{}", b"[1,2]", b"\x1f\x8bjunk", br#"{"timestamp": 1, "trace": 5}"#, br#"{"trace": []}"#] {
        assert!(read(bad).is_err(), "{:?}", String::from_utf8_lossy(bad));
    }
    // Entries that say nothing are left out, whatever is in them.
    let odd = json!({"timestamp": 1.0, "trace": [null, [], [1], [1, 2, null], [1, 95.0, 3.0], [1, 2.0, 3.0], "x", [2, 2.0, 3.0, "ground"]]});
    assert_eq!(read(odd.to_string().as_bytes()).unwrap().reports.len(), 2);
}

/// Wrong positions and altitudes, repeated and late reports among the
/// right ones change nothing of the path.
#[test]
fn wrong_reports_are_taken_out() {
    let clean = flight(OAKLAND, 3600.0, 2000.0, |_| true);
    let mut entries = clean.clone();
    for (n, change) in [(20usize, 0usize), (21, 0), (60, 1), (90, 2), (91, 2), (130, 3), (200, 4)] {
        match change {
            // Another place, twice the same: a decoding error.
            0 => entries[n][1] = json!(39.0),
            1 => entries[n][3] = json!(41_000),
            2 => entries[n][10] = json!(-1000),
            // The time goes back.
            3 => entries[n][0] = json!(3600.0),
            _ => (entries[n][1], entries[n][2]) = (json!(0.0), json!(0.0)),
        }
    }
    // The last position again, later: the aircraft has gone on.
    let mut old = entries[150].clone();
    old[0] = json!(old[0].as_f64().unwrap() + 4.0);
    entries.insert(151, old);
    let legs = flown(&file(entries));
    assert_eq!(legs.len(), 1);
    let points = points(&legs[0]);
    assert_eq!(points.len(), 252 - 4, "four are at a wrong place or time");
    let (far, high) = error(&points, OAKLAND, 3600.0);
    assert!(far < 0.2 && high < 8.0, "{far} {high}");
}

/// Positions from multilateration, each 200 m off or less, make a path
/// that is much less off, also across the date line.
#[test]
fn a_path_from_multilateration_is_smooth() {
    let from = (52.0, 179.9);
    let mut entries = flight(from, 3600.0, 2000.0, |_| true);
    for (n, e) in entries.iter_mut().enumerate().skip(2) {
        let off = |k: u32| 200.0 / 111_000.0 * (noise::xxh32(7, &[n as u32, k]) as f64 / u32::MAX as f64 * 2.0 - 1.0);
        let lon = e[2].as_f64().unwrap() + off(1) / from.0.to_radians().cos();
        (e[1], e[2]) = (json!(e[1].as_f64().unwrap() + off(0)), json!((lon + 540.0).rem_euclid(360.0) - 180.0));
        e[9] = json!("mlat");
    }
    let legs = flown(&file(entries));
    let points = points(&legs[0]);
    assert_eq!(points.len(), 252);
    let (far, _) = error(&points, from, 3600.0);
    assert!(far < 200.0, "{far}");
    let mean = points[2..].iter().map(|&p| error(&[p], from, 3600.0).0).sum::<f64>() / 250.0;
    assert!(mean < 70.0, "{mean}");
}

/// A supersonic aircraft is not an error.
#[test]
fn a_fast_flight_is_whole() {
    let entries: Vec<Value> = (0..200).map(|n| json!([5.0 * n as f64, 37.0 + 0.04 * n as f64, -122.0, 80_000, 1726.0, 0.0, 0, 0, null, "adsb_icao", 81_000, 0, null, null])).collect();
    assert_eq!(flown(&file(entries))[0].len(), 200);
}

/// A night at the gate ends a leg that the file does not end.
#[test]
fn a_long_stop_ends_a_leg() {
    let mut entries = flight(OAKLAND, 3600.0, 800.0, |_| true);
    let (lat, lon, _) = truth(OAKLAND, 800.0);
    entries.push(json!([4410.0, lat, lon, "ground", 10.0, 45.0, 0]));
    let mut next = flight((lat, lon), 40_000.0, 800.0, |_| true);
    next[0][6] = json!(0);
    entries.extend(next);
    assert_eq!(flown(&file(entries)).iter().map(Vec::len).collect::<Vec<_>>(), [103, 102]);
}

#[test]
fn the_leg_and_the_start_are_the_ones_asked_for() {
    // A day of three flights; the first two are elsewhere.
    let day = [(SYDNEY, 3600.0), (SYDNEY, 20_000.0), ((37.0, -122.9), 40_000.0)];
    let entries = day.iter().flat_map(|&(from, start)| flight(from, start, 1200.0, |_| true)).collect();
    let legs = flown(&file(entries));
    assert_eq!(legs.len(), 3);
    let area = |lat: f64, lon: f64| (37.2..38.2).contains(&lat) && (-122.9..-121.6).contains(&lon);
    let start = |wanted: Wanted| choose(&legs, &wanted, area).map(|c| (c.reports.len(), c.start - MIDNIGHT));
    // By itself: where the third comes into the area.
    let (count, at) = start(Wanted::default()).unwrap();
    let (lat, lon, _) = truth(day[2].0, at - 40_000.0);
    assert!(count == 152 && at > 40_100.0 && area(lat, lon) && !area(lat - 0.01, lon - 0.01), "{at}: {lat} {lon}");
    // Nowhere in the area: the first, from a minute after the ground.
    assert_eq!(choose(&legs, &Wanted::default(), |_, _| false).unwrap().start, MIDNIGHT + 3656.0);
    // Asked for on the ground, it is in the air as well.
    assert_eq!(start(Wanted { at: Some(MIDNIGHT + 3590.0), ..Wanted::default() }).unwrap().1, 3656.0);
    assert_eq!(start(Wanted { at: Some(MIDNIGHT + 20_403.0), ..Wanted::default() }), Some((152, 20_400.0)));
    let wanted = Wanted { from: Some(MIDNIGHT + 20_100.0), to: Some(MIDNIGHT + 20_200.0), at: None };
    assert_eq!(start(wanted), Some((13, 20_104.0)));
    assert_eq!(start(Wanted { from: Some(MIDNIGHT + DAY), ..Wanted::default() }), None);
}

/// The rule of pilots: 4% higher than the altimeter says for each 10 °C
/// that the air is warmer (ICAO Doc 8168, volume I, "Temperature
/// correction", for cold air 4% lower).
#[test]
fn a_pressure_is_higher_in_warm_air() {
    let cold = Weather { temperature_offset: -30.0, ..Weather::STANDARD };
    let off = height_of(&cold, 1500.0) / height_of(&Weather::STANDARD, 1500.0);
    assert!((off - 0.88).abs() < 0.02, "{off}");
    // Below sea level and in a jet's cruise as well.
    for h in [-300.0, 0.0, 500.0, 5000.0, 10_900.0] {
        let (got, want) = (height_of(&weather(), h), by_hand(h, WARM));
        assert!((got - want).abs() < 0.5, "{h}: {got}, not {want}");
    }
}

/// 250 kt calibrated at 10,000 ft is 289 kt true, and 300 kt is Mach 0.78
/// at 29,314 ft, where jets change from the one to the other: in the
/// standard atmosphere, as flight computers have them.
#[test]
fn an_indicated_speed_is_faster_high_up() {
    let mach = 0.78 * Weather::STANDARD.air(29_314.0 * FOOT).speed_of_sound / KNOT;
    for (indicated, feet, wanted) in [(250.0, 10_000.0, 289.0), (300.0, 29_314.0, mach), (100.0, 0.0, 100.0)] {
        let got = true_airspeed(&Weather::STANDARD, indicated * KNOT, feet * FOOT) / KNOT;
        assert!((got - wanted).abs() < 0.5, "{indicated} kt at {feet} ft: {got}, not {wanted}");
    }
}
