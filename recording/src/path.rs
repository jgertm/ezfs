//! The path of a leg: each report's place in WGS 84, with the height that
//! the recording and the day's weather give it.
//!
//! An aircraft sends two altitudes. The geometric one is the height above
//! the WGS 84 ellipsoid (14 CFR 91.227 (a), "geometric altitude"), which
//! is the height here. The pressure altitude is a pressure, and how high
//! that pressure was is a matter of the day's air. Where a report has no
//! geometric altitude, its height is the one that the weather gives its
//! pressure altitude, moved by as much as the weather's was wrong at the
//! reports beside it that have both.

use flightpath::{Path, Point};
use geodesy::Geodetic;
use sim::atmosphere::{EARTH_RADIUS, Weather, pressure_altitude};

use crate::trace::Report;

/// What the path is worked out with.
pub struct World<'a> {
    pub weather: Weather,
    /// The height of mean sea level above the ellipsoid, m, at a latitude
    /// and longitude, rad.
    pub sea_level: &'a dyn Fn(f64, f64) -> f64,
    /// The height of the ground above the ellipsoid, m, where it is known.
    pub ground: &'a dyn Fn(f64, f64) -> Option<f64>,
}

/// The longest step the height of a pressure is summed in, m.
const STEP: f64 = 100.0;

/// How high above mean sea level, m, the air has the pressure of
/// `altitude`, a pressure altitude, in this weather.
///
/// Air that carries its own weight (the hydrostatic equation) is as much
/// deeper than the standard's between two pressures as it is warmer. From
/// sea level, which has the weather's own pressure, this sums that up.
pub fn height_of(weather: &Weather, altitude: f64) -> f64 {
    let from = pressure_altitude(weather.sea_level_pressure);
    let steps = ((altitude - from).abs() / STEP).ceil().max(1.0);
    let step = (altitude - from) / steps;
    let geometric = |h: f64| EARTH_RADIUS * h / (EARTH_RADIUS - h);
    let height: f64 = (0..steps as usize)
        .map(|n| {
            // The weather has its temperatures by the pressure altitude.
            let at = from + (n as f64 + 0.5) * step;
            step * weather.air(geometric(at - from)).temperature / Weather::STANDARD.air(geometric(at)).temperature
        })
        .sum();
    geometric(height)
}

/// The true airspeed, m/s, of an indicated one at a height above mean sea
/// level: the airspeed indicator's own law, for compressible air
/// ("Aircraft Performance Flight Testing", AFFTC-TIH-99-01, 2000, chapter
/// 3), taking its errors of position and instrument as none.
pub fn true_airspeed(weather: &Weather, indicated: f64, height: f64) -> f64 {
    let (sea, air) = (Weather::STANDARD.air(0.0), weather.air(height));
    let of = |speed: f64, sound: f64| (1.0 + 0.2 * (speed / sound).powi(2)).powf(3.5) - 1.0;
    let ratio = of(indicated, sea.speed_of_sound) * sea.pressure / air.pressure;
    air.speed_of_sound * (5.0 * ((ratio + 1.0).powf(2.0 / 7.0) - 1.0)).sqrt()
}

/// A value at `t` between those known at other times, in order: on the
/// line between its neighbours, and beyond them as the nearest.
fn between(known: &[(f64, f64)], t: f64) -> Option<f64> {
    let after = known.partition_point(|k| k.0 < t);
    match (after.checked_sub(1).map(|i| known[i]), known.get(after)) {
        (Some((t0, a)), Some(&(t1, b))) => Some(a + (b - a) * (t - t0) / (t1 - t0)),
        (Some((_, a)), None) | (None, Some(&(_, a))) => Some(a),
        (None, None) => None,
    }
}

/// How long before and after a position from multilateration others are
/// taken to correct it, s.
const BESIDE: f64 = 30.0;

/// The reports with each position from multilateration, which is off by
/// some hundred metres at random, moved to the straight line that fits the
/// positions beside it best, each as much less as it is further off in
/// time (local linear regression, Cleveland 1979, with his weights).
fn smoothed(reports: &[Report]) -> Vec<Report> {
    let fitted = |r: &Report| {
        let from = reports.partition_point(|b| b.utc <= r.utc - BESIDE);
        let near = reports[from..].iter().take_while(|b| b.utc < r.utc + BESIDE).filter(|b| b.on_ground == r.on_ground);
        // Weights, times, and north and east of here, degrees of latitude.
        let east = r.lat.to_radians().cos();
        let (mut w, mut t, mut tt, mut p, mut pt) = (0.0, 0.0, 0.0, [0.0; 2], [0.0; 2]);
        for b in near {
            let dt = b.utc - r.utc;
            let weight = (1.0 - (dt.abs() / BESIDE).powi(3)).powi(3);
            // Across the date line the short way.
            let across = (b.lon - r.lon + 540.0).rem_euclid(360.0) - 180.0;
            let off = [b.lat - r.lat, across * east];
            (w, t, tt) = (w + weight, t + weight * dt, tt + weight * dt * dt);
            for k in 0..2 {
                (p[k], pt[k]) = (p[k] + weight * off[k], pt[k] + weight * off[k] * dt);
            }
        }
        let det = w * tt - t * t;
        // At the poles east is no direction; alone it stays where it is.
        let at = |k: usize| if det > 1e-9 { (p[k] * tt - pt[k] * t) / det } else { 0.0 };
        Report { lat: (r.lat + at(0)).clamp(-90.0, 90.0), lon: r.lon + if east > 1e-3 { at(1) / east } else { 0.0 }, ..*r }
    };
    reports.iter().map(|r| if r.multilaterated { fitted(r) } else { *r }).collect()
}

/// The path of a leg. A report in the air whose height nothing gives is
/// left out.
pub fn path(reports: &[Report], world: &World) -> Result<Path, String> {
    let reports = &smoothed(reports);
    let sea = |r: &Report| (world.sea_level)(r.lat.to_radians(), r.lon.to_radians());
    let by_pressure: Vec<Option<f64>> = reports.iter().map(|r| r.pressure_altitude.map(|p| height_of(&world.weather, p) + sea(r))).collect();
    // How much higher the aircraft was than the weather has it.
    let off: Vec<(f64, f64)> = reports.iter().zip(&by_pressure).filter_map(|(r, p)| Some((r.utc, r.height? - (*p)?))).collect();
    let aloft = |r: &Report, p: &Option<f64>| r.height.or(p.map(|p| p + between(&off, r.utc).unwrap_or(0.0)));
    let heights: Vec<Option<f64>> = reports.iter().zip(&by_pressure).map(|(r, p)| if r.on_ground { None } else { aloft(r, p) }).collect();
    // On the ground an aircraft sends no altitude: where the ground is not
    // known, that of the flight beside it.
    let flown: Vec<(f64, f64)> = reports.iter().zip(&heights).filter_map(|(r, h)| Some((r.utc, (*h)?))).collect();
    let points = reports
        .iter()
        .zip(&heights)
        .filter_map(|(r, height)| {
            let (lat, lon) = (r.lat.to_radians(), r.lon.to_radians());
            let height = match r.on_ground {
                true => (world.ground)(lat, lon).or_else(|| between(&flown, r.utc))?,
                false => (*height)?,
            };
            let above_sea = height - sea(r);
            Some(Point {
                on_ground: r.on_ground,
                true_airspeed: r.true_airspeed.or_else(|| r.indicated_airspeed.map(|v| true_airspeed(&world.weather, v, above_sea))),
                track: r.track.map(f64::to_radians),
                vertical_speed: r.climb,
                bank: r.bank.map(f64::to_radians),
                ..Point::new(r.utc, Geodetic { lat, lon, height })
            })
        })
        .collect();
    Path::new(points)
}
