//! Shared settings parsing and unit conversion for the GPU pause draft.

use glam::DVec3;
use sim::atmosphere::{Aerosol, AerosolKind, SEA_LEVEL_TEMPERATURE, Weather};
use sim::loading::{self, Loading, Loads};
pub const KNOT: f64 = 1852.0 / 3600.0;
const KELVIN: f64 = 273.15;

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

fn wind_from(w: &Weather) -> (f64, f64) {
    let speed = w.wind.truncate().length();
    let from = if speed > 1e-9 {
        (-w.wind.y).atan2(-w.wind.x).to_degrees().rem_euclid(360.0)
    } else {
        0.0
    };
    (from, speed / KNOT)
}

pub struct WeatherFields {
    pub wind_from: String,
    pub wind_speed: String,
    pub temperature: String,
    pub pressure: String,
    /// km.
    pub visibility: String,
    /// An `AerosolKind::id`.
    pub aerosol: String,
    /// m.
    pub haze_height: String,
    /// Cloud groups: `clouds::Clouds::parse_layers`.
    pub clouds: String,
    /// The marine layer: empty for none, else as `start::marine`.
    pub marine: String,
}

pub fn read_weather(before: &Weather, f: &WeatherFields) -> Weather {
    let number = |text: &str| text.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    let (from0, speed0) = self::wind_from(before);
    let (from, speed) = (
        number(&f.wind_from).unwrap_or(from0),
        number(&f.wind_speed).unwrap_or(speed0).max(0.0),
    );
    let temperature_offset = number(&f.temperature).map_or(before.temperature_offset, |c| {
        c.clamp(-90.0, 60.0) + KELVIN - SEA_LEVEL_TEMPERATURE
    });
    let sea_level_pressure = number(&f.pressure).map_or(before.sea_level_pressure, |hpa| {
        (hpa * 100.0).clamp(85_000.0, 110_000.0)
    });
    let visibility = number(&f.visibility).map_or(before.aerosol.visibility, |km| {
        km.clamp(crate::start::MIN_VISIBILITY, crate::start::MAX_VISIBILITY) * 1000.0
    });
    let scale_height = number(&f.haze_height).map_or(before.aerosol.scale_height, |m| {
        m.clamp(crate::start::MIN_HAZE_HEIGHT, crate::start::MAX_HAZE_HEIGHT)
    });
    let layers = clouds::Clouds::parse_layers(&f.clouds).unwrap_or(before.clouds.layers);
    let marine = match f.marine.trim() {
        "" | "none" => None,
        text => crate::start::marine(text).or(before.clouds.marine),
    };
    Weather {
        clouds: clouds::Clouds { layers, marine },
        temperature_offset,
        sea_level_pressure,
        wind: Weather::wind_from(from.to_radians(), speed * KNOT),
        aerosol: Aerosol {
            visibility,
            scale_height,
            kind: AerosolKind::from_id(f.aerosol.trim()).unwrap_or(before.aerosol.kind),
        },
    }
}

pub fn preset(name: &str, utc: f64, observer: DVec3) -> Option<f64> {
    let day = sky::day::solar_day(utc, observer);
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
