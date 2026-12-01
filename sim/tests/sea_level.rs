//! Altitude, for the flight, the scene and the sky alike
//! (`Earth::altitude`), is above mean sea level, the geoid, not the
//! ellipsoid: held where the two are furthest apart, so that a datum
//! taken for the other shows. Around the Bay Area they are only 32 m
//! apart.
//!
//! EGM2008's lowest undulation is -106.2 m, south of India, and its
//! highest +85.8 m, in New Guinea (Pavlis, Holmes, Kenyon and Factor,
//! "The development and evaluation of the Earth Gravitational Model 2008
//! (EGM2008)", Journal of Geophysical Research 117, B04406, 2012,
//! section 7). The build's grid (//assets/geoid:egm2008, thinned to 5
//! arc-minutes and checked to within half a metre of the source) is
//! searched for them in each region.

use sim::Earth;
use sim::atmosphere::Weather;

fn geoid() -> terrain::Geoid {
    let path = std::env::var("GEOID").expect("the path in the environment");
    terrain::Geoid::decode(&std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).expect("the geoid")
}

/// The lowest or highest undulation in a box of latitudes and
/// longitudes, degrees, on a grid of 0.05 degrees, and where it is.
fn extreme(geoid: &terrain::Geoid, lat: (f64, f64), lon: (f64, f64), sign: f64) -> (f64, f64, f64) {
    let mut best = (f64::NEG_INFINITY, 0.0, 0.0);
    let steps = |(a, b): (f64, f64)| ((b - a) / 0.05) as usize;
    for i in 0..=steps(lat) {
        for j in 0..=steps(lon) {
            let (la, lo) = (lat.0 + 0.05 * i as f64, lon.0 + 0.05 * j as f64);
            let n = sign * geoid.height(la, lo);
            if n > best.0 {
                best = (n, la, lo);
            }
        }
    }
    (sign * best.0, best.1, best.2)
}

#[test]
fn altitude_is_above_mean_sea_level() {
    let geoid = geoid();
    let sea_level = |lat: f64, lon: f64| geoid.height(lat.to_degrees(), lon.to_degrees());
    let earth = Earth { sea_level: &sea_level, ..Earth::SMOOTH };
    for (what, lat, lon, sign, published) in [("south of India", (0.0, 10.0), (75.0, 85.0), -1.0, -106.2), ("New Guinea", (-10.0, 0.0), (140.0, 150.0), 1.0, 85.8)] {
        let (n, la, lo) = extreme(&geoid, lat, lon, sign);
        println!("{what}: {n:.1} m at {la:.2}, {lo:.2}");
        assert!((n - published).abs() < 1.0, "{what}: {n:.1} m, EGM2008's {published}");
        // A point 1000 m above the ellipsoid there is 1000 - N above the
        // sea, and in air as dense as at that height.
        let altitude = earth.altitude(la.to_radians(), lo.to_radians(), 1000.0);
        assert!((altitude - (1000.0 - n)).abs() < 1e-9, "{what}: {altitude}");
        let air = Weather::STANDARD.air(altitude);
        assert!((air.density / Weather::STANDARD.air(1000.0 - published).density - 1.0).abs() < 1e-3, "{what}");
        assert!((air.density / Weather::STANDARD.air(1000.0).density - 1.0).abs() > 5e-3, "{what}: the datum shows");
    }
}
