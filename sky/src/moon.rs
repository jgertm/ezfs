//! Where the moon is.
//!
//! Meeus, "Astronomical Algorithms", 2nd ed. (1998), chapter 47: the
//! ELP-2000/82 lunar theory of Chapront-Touzé and Chapront truncated to
//! the terms of tables 47.A and 47.B, good to about 10" in longitude and
//! 4" in latitude. The tables below were transcribed from the Go
//! package github.com/soniakeys/meeus (MIT licence, Copyright 2013 Sonia
//! Keys), file v3/moonposition/moonposition.go at commit bfbd9ac2, and
//! are checked here against Meeus's example 47.a and, in `lib.rs`,
//! against JPL Horizons.

use glam::DVec3;

use crate::frames::{Orientation, unit};

/// The moon's apparent geocentric position, in ECEF axes, m: its
/// geocentric longitude with the nutation added, which Meeus calls
/// apparent (light time is in the theory's mean longitude), and its
/// latitude and distance.
pub fn position(orientation: &Orientation) -> DVec3 {
    let (longitude, latitude, distance) = ecliptic(orientation.t);
    orientation.ecliptic_to_ecef() * unit(longitude + orientation.nutation_longitude, latitude) * distance
}

/// The moon's geocentric ecliptic longitude and latitude, rad, referred
/// to the mean equinox of date, and its distance from the earth's
/// centre, m, at `t` Julian centuries of TT from J2000.0.
pub fn ecliptic(t: f64) -> (f64, f64, f64) {
    let (t2, t3, t4) = (t * t, t * t * t, t * t * t * t);
    let mean_longitude = 218.316_447_7 + 481_267.881_234_21 * t - 0.001_578_6 * t2 + t3 / 538_841.0 - t4 / 65_194_000.0;
    let d = 297.850_192_1 + 445_267.111_403_4 * t - 0.001_881_9 * t2 + t3 / 545_868.0 - t4 / 113_065_000.0;
    let m = 357.529_109_2 + 35_999.050_290_9 * t - 0.000_153_5 * t2 + t3 / 24_490_000.0;
    let m1 = 134.963_396_4 + 477_198.867_505_5 * t + 0.008_741_4 * t2 + t3 / 69_699.0 - t4 / 14_712_000.0;
    let f = 93.272_095_0 + 483_202.017_523_3 * t - 0.003_653_9 * t2 - t3 / 3_526_000.0 + t4 / 863_310_000.0;
    let a1 = (119.75 + 131.849 * t).to_radians();
    let a2 = (53.09 + 479_264.290 * t).to_radians();
    let a3 = (313.45 + 481_266.484 * t).to_radians();
    let e = 1.0 - 0.002_516 * t - 0.000_007_4 * t2;
    let (l1, d, m, m1, f) = (
        mean_longitude.to_radians(),
        d.to_radians(),
        m.to_radians(),
        m1.to_radians(),
        f.to_radians(),
    );
    let eccentricity = |k: i8| match k.abs() {
        1 => e,
        2 => e * e,
        _ => 1.0,
    };
    let argument = |kd: i8, km: i8, km1: i8, kf: i8| kd as f64 * d + km as f64 * m + km1 as f64 * m1 + kf as f64 * f;
    let (mut sl, mut sr, mut sb) = (0.0, 0.0, 0.0);
    for (kd, km, km1, kf, cl, cr) in TABLE_47A {
        let a = argument(kd, km, km1, kf);
        sl += cl as f64 * eccentricity(km) * a.sin();
        sr += cr as f64 * eccentricity(km) * a.cos();
    }
    for (kd, km, km1, kf, cb) in TABLE_47B {
        sb += cb as f64 * eccentricity(km) * argument(kd, km, km1, kf).sin();
    }
    sl += 3958.0 * a1.sin() + 1962.0 * (l1 - f).sin() + 318.0 * a2.sin();
    sb += -2235.0 * l1.sin() + 382.0 * a3.sin() + 175.0 * (a1 - f).sin() + 175.0 * (a1 + f).sin()
        + 127.0 * (l1 - m1).sin()
        - 115.0 * (l1 + m1).sin();
    (
        l1 + (sl / 1e6).to_radians(),
        (sb / 1e6).to_radians(),
        (385_000.56 + sr / 1000.0) * 1000.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Meeus example 47.a: 1992 April 12, 0h TD.
    #[test]
    fn the_moon_is_where_meeus_puts_it() {
        let t = (2_448_724.5 - crate::time::J2000) / crate::time::CENTURY;
        let (l, b, d) = ecliptic(t);
        assert!((l.to_degrees().rem_euclid(360.0) - 133.162_655).abs() < 1e-6, "{}", l.to_degrees());
        assert!((b.to_degrees() + 3.229_126).abs() < 1e-6, "{}", b.to_degrees());
        assert!((d / 1000.0 - 368_409.7).abs() < 0.1, "{}", d / 1000.0);
    }
}

/// (D, M, M', F, Σl coefficient [1e-6 deg], Σr coefficient [1e-3 km])
const TABLE_47A: [(i8, i8, i8, i8, i32, i32); 60] = [
    (0, 0, 1, 0, 6288774, -20905355),
    (2, 0, -1, 0, 1274027, -3699111),
    (2, 0, 0, 0, 658314, -2955968),
    (0, 0, 2, 0, 213618, -569925),
    (0, 1, 0, 0, -185116, 48888),
    (0, 0, 0, 2, -114332, -3149),
    (2, 0, -2, 0, 58793, 246158),
    (2, -1, -1, 0, 57066, -152138),
    (2, 0, 1, 0, 53322, -170733),
    (2, -1, 0, 0, 45758, -204586),
    (0, 1, -1, 0, -40923, -129620),
    (1, 0, 0, 0, -34720, 108743),
    (0, 1, 1, 0, -30383, 104755),
    (2, 0, 0, -2, 15327, 10321),
    (0, 0, 1, 2, -12528, 0),
    (0, 0, 1, -2, 10980, 79661),
    (4, 0, -1, 0, 10675, -34782),
    (0, 0, 3, 0, 10034, -23210),
    (4, 0, -2, 0, 8548, -21636),
    (2, 1, -1, 0, -7888, 24208),
    (2, 1, 0, 0, -6766, 30824),
    (1, 0, -1, 0, -5163, -8379),
    (1, 1, 0, 0, 4987, -16675),
    (2, -1, 1, 0, 4036, -12831),
    (2, 0, 2, 0, 3994, -10445),
    (4, 0, 0, 0, 3861, -11650),
    (2, 0, -3, 0, 3665, 14403),
    (0, 1, -2, 0, -2689, -7003),
    (2, 0, -1, 2, -2602, 0),
    (2, -1, -2, 0, 2390, 10056),
    (1, 0, 1, 0, -2348, 6322),
    (2, -2, 0, 0, 2236, -9884),
    (0, 1, 2, 0, -2120, 5751),
    (0, 2, 0, 0, -2069, 0),
    (2, -2, -1, 0, 2048, -4950),
    (2, 0, 1, -2, -1773, 4130),
    (2, 0, 0, 2, -1595, 0),
    (4, -1, -1, 0, 1215, -3958),
    (0, 0, 2, 2, -1110, 0),
    (3, 0, -1, 0, -892, 3258),
    (2, 1, 1, 0, -810, 2616),
    (4, -1, -2, 0, 759, -1897),
    (0, 2, -1, 0, -713, -2117),
    (2, 2, -1, 0, -700, 2354),
    (2, 1, -2, 0, 691, 0),
    (2, -1, 0, -2, 596, 0),
    (4, 0, 1, 0, 549, -1423),
    (0, 0, 4, 0, 537, -1117),
    (4, -1, 0, 0, 520, -1571),
    (1, 0, -2, 0, -487, -1739),
    (2, 1, 0, -2, -399, 0),
    (0, 0, 2, -2, -381, -4421),
    (1, 1, 1, 0, 351, 0),
    (3, 0, -2, 0, -340, 0),
    (4, 0, -3, 0, 330, 0),
    (2, -1, 2, 0, 327, 0),
    (0, 2, 1, 0, -323, 1165),
    (1, 1, -1, 0, 299, 0),
    (2, 0, 3, 0, 294, 0),
    (2, 0, -1, -2, 0, 8752),
];

/// (D, M, M', F, Σb coefficient [1e-6 deg])
const TABLE_47B: [(i8, i8, i8, i8, i32); 60] = [
    (0, 0, 0, 1, 5128122),
    (0, 0, 1, 1, 280602),
    (0, 0, 1, -1, 277693),
    (2, 0, 0, -1, 173237),
    (2, 0, -1, 1, 55413),
    (2, 0, -1, -1, 46271),
    (2, 0, 0, 1, 32573),
    (0, 0, 2, 1, 17198),
    (2, 0, 1, -1, 9266),
    (0, 0, 2, -1, 8822),
    (2, -1, 0, -1, 8216),
    (2, 0, -2, -1, 4324),
    (2, 0, 1, 1, 4200),
    (2, 1, 0, -1, -3359),
    (2, -1, -1, 1, 2463),
    (2, -1, 0, 1, 2211),
    (2, -1, -1, -1, 2065),
    (0, 1, -1, -1, -1870),
    (4, 0, -1, -1, 1828),
    (0, 1, 0, 1, -1794),
    (0, 0, 0, 3, -1749),
    (0, 1, -1, 1, -1565),
    (1, 0, 0, 1, -1491),
    (0, 1, 1, 1, -1475),
    (0, 1, 1, -1, -1410),
    (0, 1, 0, -1, -1344),
    (1, 0, 0, -1, -1335),
    (0, 0, 3, 1, 1107),
    (4, 0, 0, -1, 1021),
    (4, 0, -1, 1, 833),
    (0, 0, 1, -3, 777),
    (4, 0, -2, 1, 671),
    (2, 0, 0, -3, 607),
    (2, 0, 2, -1, 596),
    (2, -1, 1, -1, 491),
    (2, 0, -2, 1, -451),
    (0, 0, 3, -1, 439),
    (2, 0, 2, 1, 422),
    (2, 0, -3, -1, 421),
    (2, 1, -1, 1, -366),
    (2, 1, 0, 1, -351),
    (4, 0, 0, 1, 331),
    (2, -1, 1, 1, 315),
    (2, -2, 0, -1, 302),
    (0, 0, 1, 3, -283),
    (2, 1, 1, -1, -229),
    (1, 1, 0, -1, 223),
    (1, 1, 0, 1, 223),
    (0, 1, -2, -1, -220),
    (2, 1, -1, -1, -220),
    (1, 0, 1, 1, -185),
    (2, -1, -2, -1, 181),
    (0, 1, 2, 1, -177),
    (4, 0, -2, -1, 176),
    (4, -1, -1, -1, 166),
    (1, 0, 1, -1, -164),
    (4, 0, 1, -1, 132),
    (1, 0, -1, -1, -119),
    (4, -1, 0, -1, 115),
    (2, -2, 0, 1, 107),
];
