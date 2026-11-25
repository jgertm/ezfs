//! When the sun rises, stands highest, sets and stands lowest on a day,
//! seen from one place: for the times of day a pilot picks.
//!
//! Sunrise and sunset are when the sun's centre is 0.833 degrees below
//! the level, the almanacs' convention: 34 arcminutes of refraction at
//! the horizon and 16 of the sun's radius. The day is the local mean
//! solar day, midnight to midnight by the longitude, that holds the time
//! given, so its noon is that place's noon whatever the UTC date.

use glam::DVec3;

use crate::time::DAY;

/// The sun's elevation at sunrise and sunset, rad.
pub const SUNRISE_ELEVATION: f64 = -0.833 * std::f64::consts::PI / 180.0;

/// UTC POSIX seconds, of one day at one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolarDay {
    /// None where the sun does not rise, or does not set, that day.
    pub sunrise: Option<f64>,
    pub noon: f64,
    pub sunset: Option<f64>,
    /// When the sun is lowest in the night after the noon: that
    /// evening's night, which ends the next day.
    pub midnight: f64,
}

/// The sun's elevation above the level at `observer` (ECEF, m) at `utc`,
/// rad, without refraction.
pub fn sun_elevation(utc: f64, observer: DVec3) -> f64 {
    let up = geodesy::local(observer).frame * DVec3::NEG_Z;
    crate::sky(utc, observer).sun.dot(up).clamp(-1.0, 1.0).asin()
}

/// The local mean solar day holding `utc`, at `observer`.
pub fn solar_day(utc: f64, observer: DVec3) -> SolarDay {
    let lon = geodesy::local(observer).geodetic.lon;
    let offset = lon / std::f64::consts::TAU * DAY;
    let start = ((utc + offset) / DAY).floor() * DAY - offset;
    let elevation = |t: f64| sun_elevation(t, observer);

    // Ten-minute samples, then each event found within its interval.
    const STEP: f64 = 600.0;
    let times: Vec<f64> = (0..=(DAY / STEP) as usize).map(|i| start + i as f64 * STEP).collect();
    let heights: Vec<f64> = times.iter().map(|&t| elevation(t)).collect();
    // Golden-section search for the highest or lowest sun in [a, b].
    let extreme = |highest: bool, (mut a, mut b): (f64, f64)| {
        let better = |a: f64, b: f64| if highest { a > b } else { a < b };
        let r = (5f64.sqrt() - 1.0) / 2.0;
        for _ in 0..40 {
            let (c, d) = (b - r * (b - a), a + r * (b - a));
            if better(elevation(c), elevation(d)) {
                b = d;
            } else {
                a = c;
            }
        }
        0.5 * (a + b)
    };
    let highest = (0..heights.len()).fold(0, |best, i| if heights[i] > heights[best] { i } else { best });
    let noon = extreme(true, (times[highest] - STEP, times[highest] + STEP));
    let crossing = |rising: bool| {
        let i = (1..times.len()).find(|&i| {
            let (before, after) = (heights[i - 1] - SUNRISE_ELEVATION, heights[i] - SUNRISE_ELEVATION);
            if rising { before < 0.0 && after >= 0.0 } else { before >= 0.0 && after < 0.0 }
        })?;
        let (mut a, mut b) = (times[i - 1], times[i]);
        for _ in 0..40 {
            let m = 0.5 * (a + b);
            if (elevation(m) >= SUNRISE_ELEVATION) == rising {
                b = m;
            } else {
                a = m;
            }
        }
        Some(0.5 * (a + b))
    };
    SolarDay {
        sunrise: crossing(true),
        noon,
        sunset: crossing(false),
        midnight: extreme(false, (noon + 11.0 * 3600.0, noon + 13.0 * 3600.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geodesy::{Geodetic, to_ecef};

    fn place(lat: f64, lon: f64) -> DVec3 {
        to_ecef(Geodetic::from_degrees(lat, lon, 0.0))
    }

    fn hours(t: f64) -> f64 {
        (t / 3600.0).rem_euclid(24.0)
    }

    #[test]
    fn palo_alto_at_the_june_solstice() {
        let observer = place(37.4585, -122.1120);
        // Mid-morning, local time, on 21 June 2026.
        let day = solar_day(crate::time::utc(2026, 6, 21, 17, 0, 0.0), observer);
        // Noon is 12:00 local mean time, 8 h 8.4 min behind UTC at this
        // longitude, plus the equation of time, -1.8 minutes that day
        // (The Astronomical Almanac): 20:10.2 UTC.
        assert!((hours(day.noon) - (20.0 + 10.2 / 60.0)).abs() < 1.0 / 60.0, "noon at {} h UTC", hours(day.noon));
        // Half a day of light is the hour angle at which the sun's centre
        // is 0.833 degrees down, for declination 23.44 degrees and
        // latitude 37.46: cos H = (sin(-0.833) - sin(lat) sin(dec)) /
        // (cos(lat) cos(dec)), H = 110.6 degrees, 7 h 22.5 min.
        let (rise, set) = (day.sunrise.unwrap(), day.sunset.unwrap());
        let half = 7.0 + 22.5 / 60.0;
        assert!(((day.noon - rise) / 3600.0 - half).abs() < 2.0 / 60.0, "rose {} h before noon", (day.noon - rise) / 3600.0);
        assert!(((set - day.noon) / 3600.0 - half).abs() < 2.0 / 60.0, "set {} h after noon", (set - day.noon) / 3600.0);
        // Midnight is about twelve hours after noon, the sun 90 - 37.46 -
        // 23.44 degrees below the level then.
        assert!(((day.midnight - day.noon) / 3600.0 - 12.0).abs() < 0.1);
        let lowest = sun_elevation(day.midnight, observer).to_degrees();
        assert!((lowest + (90.0 - 37.46 - 23.44)).abs() < 0.2, "{lowest} degrees");
        // The day holds the time it was asked about, whichever UTC date
        // its events fall on.
        assert!(rise < crate::time::utc(2026, 6, 21, 17, 0, 0.0) && set > day.noon);
    }

    #[test]
    fn no_sunset_north_of_the_arctic_circle_in_june() {
        // Tromsø, 69.65 N.
        let day = solar_day(crate::time::utc(2026, 6, 21, 12, 0, 0.0), place(69.65, 18.96));
        assert_eq!((day.sunrise, day.sunset), (None, None));
        let day = solar_day(crate::time::utc(2026, 12, 21, 12, 0, 0.0), place(69.65, 18.96));
        assert_eq!((day.sunrise, day.sunset), (None, None));
    }
}
