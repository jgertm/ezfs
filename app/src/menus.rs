//! Shared settings parsing and unit conversion for the GPU pause draft.

use glam::DVec3;
use sim::loading::{self, Loading, Loads};

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

pub fn read_loads(l: &Loading, fields: &[String]) -> Loads {
    let mut loads = [0.0; loading::MAX_STATIONS];
    for (i, (station, field)) in l.stations.iter().zip(fields).enumerate() {
        let value = field
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
            .max(0.0);
        loads[i] = value
            * station
                .unit
                .as_ref()
                .map_or(l.units.mass_kg, |(_, per)| *per);
    }
    loads
}

fn date_and_time(utc: f64) -> (String, String) {
    let days = (utc / sky::time::DAY).floor();
    let (y, m, d) = sky::time::civil_from_days(days as i64);
    let seconds = (utc - days * sky::time::DAY).round() as i64;
    (
        format!("{y:04}-{m:02}-{d:02}"),
        format!("{:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60),
    )
}

pub fn read_time(date: &str, time: &str) -> Option<f64> {
    let query = format!("date={date}&time={time}");
    let start = crate::start::parse(&query).ok()?;
    Some(crate::start::utc(&start, 0.0))
}

pub fn preset(name: &str, utc: f64, observer: DVec3) -> Option<f64> {
    // The Time screen's rows give each preset, and a frame lays the rows
    // out several times: the last day found is kept.
    thread_local! {
        static LAST: std::cell::Cell<Option<((u64, [u64; 3]), sky::day::SolarDay)>> = const { std::cell::Cell::new(None) };
    }
    let key = (utc.to_bits(), observer.to_array().map(f64::to_bits));
    let day = LAST.with(|last| match last.get() {
        Some((k, day)) if k == key => day,
        _ => {
            let day = sky::day::solar_day(utc, observer);
            last.set(Some((key, day)));
            day
        }
    });
    match name {
        "dawn" => day.sunrise,
        "noon" => Some(day.noon),
        "dusk" => day.sunset,
        "night" => Some(day.midnight),
        _ => None,
    }
}

pub fn fields_for(utc: f64) -> (String, String) {
    date_and_time(utc)
}
