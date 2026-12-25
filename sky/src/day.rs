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

/// The least light a clear sky sheds on level ground near the sea, lx,
/// with the sun `elevation` rad up: a bound under the scattering model
/// in clear air and in haze, held to it by //sky:spectral_test.
pub fn least_sky_light(elevation: f64) -> f64 {
    300.0 * elevation.to_degrees().clamp(0.0, 10.0)
}

/// The light of the sun or the moon on level ground under a clear sky, as a
/// share of what it is outside the air: with it `elevation` rad up, or down,
/// in twilight. Janiczek and DeYoung, "Computer Programs for Sun and Moon
/// Illuminance", U.S. Naval Observatory Circular 171, 1987. The first term
/// is the beam's, over a path through a shell of air, and the second the
/// sky's.
fn through_air(elevation: f64) -> f64 {
    const EARTH: f64 = 753.66156;
    let u = elevation.sin();
    let s = (EARTH * elevation.cos() / (EARTH + 1.0)).asin();
    let path = EARTH * (s.cos() - u) + s.cos();
    (-0.21 * path).exp() * u + 0.0289 * (-0.042 * path).exp() * (1.0 + (elevation.to_degrees() + 90.0) * u / 57.295_779_51)
}

/// The circular's light of the sun outside the air, and of a night without
/// a moon, lx.
const SUN: f64 = 133_775.0;
const NIGHT: f64 = 0.0005;

/// The moon this far down gives no light, rad.
const MOON_DOWN: f64 = -10.0 * std::f64::consts::PI / 180.0;

/// The share of the light of a moon that is up that comes from the sky and
/// not from its disc: an estimate, the share of a clear day's.
const FROM_SKY: f64 = 0.15;

/// The mean luminance of a clear sky far from any town at `utc`, seen from
/// `observer` (ECEF, m), cd/m^2, and the sun's elevation, rad. The sky is
/// taken as uniform, so that it is the light it sheds over pi; by day, with
/// the sun's own light in it, it is too bright.
pub fn sky_luminance(utc: f64, observer: DVec3) -> (f64, f64) {
    let up = geodesy::local(observer).frame * DVec3::NEG_Z;
    let sky = crate::sky(utc, observer);
    let elevation = |to: DVec3| to.dot(up).clamp(-1.0, 1.0).asin();
    let (sun, moon) = (elevation(sky.sun), elevation(sky.moon));
    let sunlight = SUN * through_air(sun.max(-0.5));
    let moonlight = if moon > MOON_DOWN { crate::moon_illuminance(sky.moon_phase_angle, sky.moon_distance) * through_air(moon) } else { 0.0 };
    ((sunlight + FROM_SKY * moonlight + NIGHT) / std::f64::consts::PI, sun)
}

/// The local solar hour at `observer` (ECEF, m), 0 to 24, with the sun
/// in the direction `sun` (ECEF): 12 when it is highest, so that
/// sunrise and sunset are as long before 12 as after it, and 0 midway
/// between sunset and sunrise.
pub fn solar_hour(observer: DVec3, sun: DVec3) -> f64 {
    let east = observer.y.atan2(observer.x) - sun.y.atan2(sun.x);
    (12.0 + east.to_degrees() / 15.0).rem_euclid(24.0)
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

    /// The closed form holds to the circular's other one, its table's
    /// polynomials in the elevation over 90 degrees.
    #[test]
    fn the_light_of_twilight_is_the_circulars() {
        let table = [(20.0, [3.74, 3.97, -4.07, 1.47]), (5.0, [3.05, 13.28, -45.98, 64.33]), (-0.8, [2.88, 22.26, -207.64, 1034.30]), (-5.0, [2.88, 21.81, -258.11, -858.36]), (-12.0, [2.70, 12.17, -431.69, -1899.83]), (-18.0, [13.84, 262.72, 1447.42, 2797.93])];
        for degrees in [60.0f64, 30.0, 10.0, 3.0, 0.0, -3.0, -6.0, -9.0, -12.0] {
            let (_, c) = table.iter().find(|(from, _)| degrees >= *from).unwrap();
            let x = degrees / 90.0;
            let lux = 10f64.powf(c[0] + x * (c[1] + x * (c[2] + x * c[3])));
            let ours = SUN * through_air(degrees.to_radians());
            println!("sun {degrees:5}: {ours:.3e} lx, and {lux:.3e}");
            assert!((ours / lux).log10().abs() < 0.3, "{degrees}: {ours} for {lux}");
        }
    }

    #[test]
    fn a_full_moon_lights_the_night() {
        // 2026-04-02 and 2026-04-17 at midnight in California, near full and new.
        let here = place(37.5, -122.0);
        let sky = |day: f64| sky_luminance(1_775_116_800.0 + day * DAY, here).0;
        let (full, new) = (sky(0.0), sky(15.0));
        println!("full {full:.2e} cd/m^2, new {new:.2e}");
        assert!((0.004..0.03).contains(&full) && (1e-4..3e-4).contains(&new));
    }

    fn hours(t: f64) -> f64 {
        (t / 3600.0).rem_euclid(24.0)
    }

    /// All round the world and the year, the solar hour is 12 at the
    /// day's noon, 0 at its midnight, and the same time from noon at
    /// sunrise as at sunset.
    #[test]
    fn the_solar_hour_follows_sunrise_and_sunset_everywhere() {
        let from = |hour: f64, to: f64| (hour - to + 12.0).rem_euclid(24.0) - 12.0;
        for (lat, lon) in [(37.46, -122.11), (51.5, 0.0), (35.7, 139.7), (-33.9, 151.2), (0.0, 179.9), (-54.8, -68.3)] {
            for month in [3, 6, 9, 12] {
                let observer = place(lat, lon);
                let day = solar_day(crate::time::utc(2026, month, 21, 17, 0, 0.0), observer);
                let hour = |t: f64| solar_hour(observer, crate::sky(t, observer).sun);
                let (rise, set) = (hour(day.sunrise.unwrap()), hour(day.sunset.unwrap()));
                assert!(from(hour(day.noon), 12.0).abs() < 0.02, "{lat}, {lon}, month {month}: noon at {}", hour(day.noon));
                assert!(from(hour(day.midnight), 0.0).abs() < 0.02, "{lat}, {lon}, month {month}: midnight at {}", hour(day.midnight));
                assert!((rise + set - 24.0).abs() < 0.03, "{lat}, {lon}, month {month}: the sun up from {rise} to {set}");
            }
        }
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
