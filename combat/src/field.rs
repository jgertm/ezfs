//! Where a round of Air Combat takes place: the start in the air over
//! the runway, and the targets ahead of it and round it. The same at a
//! place each time, so that a player can better a time.

use std::f64::consts::TAU;

use glam::{DQuat, DVec3};
use noise::{COMBAT_FIELD, xxh32};
use sim::geodesy::{self, Geodetic};
use sim::{Aircraft, Earth};

use crate::round::Kind;

/// Where a round starts from: the runway's threshold, and its heading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub lat: f64,
    pub lon: f64,
    /// rad.
    pub heading: f64,
}

/// A start in the air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    pub at: Geodetic,
    pub heading: f64,
    /// True airspeed, m/s.
    pub speed: f64,
}

/// Balloons on the ring round the middle of the field, besides the two
/// ahead of the start.
const RING: usize = 6;

/// How far ahead of the start the middle of the ring is, m.
const MIDDLE: f64 = 3000.0;

/// How near a target's middle comes to the highest ground about it, m,
/// and how much higher it may be: above the tallest building or mast an
/// airport has near it.
const CLEAR: f64 = 400.0;
const SPREAD: f64 = 500.0;

/// How far round a target its ground is looked at, m.
const ABOUT: f64 = 300.0;

/// The share of the wing's lift coefficient range the start flies at: a
/// fighter's cruise.
const LIFT: f64 = 0.2;

/// The world's random numbers for a place, 0 to 1. A place is told from
/// another by its position to about 100 m, and by its heading.
pub(crate) fn seed(place: &Place) -> [u32; 3] {
    let cell = |rad: f64| (rad.to_degrees() * 1000.0).round() as i32 as u32;
    [cell(place.lat), cell(place.lon), (place.heading.rem_euclid(TAU).to_degrees() / 10.0).round() as u32]
}

fn random(place: &Place, target: usize, value: u32) -> f64 {
    let [a, b, c] = seed(place);
    xxh32(COMBAT_FIELD.key().0, &[a, b, c, target as u32, value]) as f64 / 4_294_967_296.0
}

/// A target's kind, where it is from the start (m ahead, m right), its
/// height above what it must clear, m, and its heading, rad.
struct Floats {
    kind: Kind,
    ahead: f64,
    right: f64,
    above: f64,
    heading: f64,
}

fn floats(place: &Place) -> Vec<Floats> {
    // Two balloons and the first zeppelin ahead; the others round the
    // middle of the field, one zeppelin among them.
    let polar = |distance: f64, bearing: f64| (distance * bearing.cos(), distance * bearing.sin());
    let first = [(Kind::Balloon, 1900.0, 0.05), (Kind::Balloon, 3000.0, -0.16), (Kind::Zeppelin, 4300.0, 0.12)];
    let ahead = first.into_iter().map(|(kind, distance, bearing)| (kind, polar(distance, bearing)));
    let ring = (0..=RING).map(|i| {
        let n = i + first.len();
        let kind = if i == RING / 2 { Kind::Zeppelin } else { Kind::Balloon };
        // From the right of the middle, round the back, to its left.
        let bearing = TAU * (0.12 + 0.76 * (i as f64 + 0.5 * random(place, n, 0)) / RING as f64);
        let (ahead, right) = polar(2200.0 + 1900.0 * random(place, n, 1), bearing);
        (kind, (MIDDLE + ahead, right))
    });
    ahead
        .chain(ring)
        .enumerate()
        .map(|(n, (kind, (ahead, right)))| Floats { kind, ahead, right, above: SPREAD * random(place, n, 2), heading: TAU * random(place, n, 3) })
        .collect()
}

/// The point `ahead` and `right` of the place, m, at a height above the
/// ellipsoid.
fn point(place: &Place, ahead: f64, right: f64, height: f64) -> Geodetic {
    let from = geodesy::local(geodesy::to_ecef(Geodetic { lat: place.lat, lon: place.lon, height: 0.0 }));
    let (sin, cos) = place.heading.sin_cos();
    let flat = from.offset(DVec3::new(ahead * cos - right * sin, ahead * sin + right * cos, 0.0));
    Geodetic { height, ..flat }
}

/// The places from a point at which its ground is looked at, m north and
/// east of a runway to the north: in the middle and on a rim round it.
fn looks() -> impl Iterator<Item = (f64, f64)> {
    let rim = (0..6).map(|i| (TAU * i as f64 / 6.0).sin_cos()).map(|(s, c)| (ABOUT * c, ABOUT * s));
    std::iter::once((0.0, 0.0)).chain(rim)
}

/// The way from the start to the first targets, m ahead.
fn way() -> impl Iterator<Item = (f64, f64)> {
    (0..4).map(|i| (1000.0 * i as f64, 0.0))
}

/// Where the ground must be known before a round can start, rad: at the
/// start, on the way to the first targets, and at each target, all that
/// `targets` and `start` look at.
pub fn ground_points(place: &Place) -> Vec<(f64, f64)> {
    way()
        .chain(floats(place).into_iter().map(|f| (f.ahead, f.right)))
        .flat_map(|(ahead, right)| looks().map(move |(a, r)| (ahead + a, right + r)))
        .map(|(ahead, right)| {
            let p = point(place, ahead, right, 0.0);
            (p.lat, p.lon)
        })
        .collect()
}

/// The highest ground within `ABOUT` of a point, above the ellipsoid, m.
fn highest(earth: &Earth, place: &Place, ahead: f64, right: f64) -> f64 {
    looks()
        .map(|(a, r)| {
            let p = point(place, ahead + a, right + r, 0.0);
            (earth.ground)(p.lat, p.lon).max((earth.sea_level)(p.lat, p.lon))
        })
        .fold(f64::NEG_INFINITY, f64::max)
}

/// Each target's kind, middle (ECEF, m) and attitude (its axes forward,
/// right and down to ECEF).
pub fn targets(earth: &Earth, place: &Place) -> Vec<(Kind, DVec3, DQuat)> {
    floats(place)
        .into_iter()
        .map(|f| {
            let height = highest(earth, place, f.ahead, f.right) + CLEAR + f.above;
            let at = point(place, f.ahead, f.right, height);
            (f.kind, geodesy::to_ecef(at), geodesy::ned_frame(at.lat, at.lon) * DQuat::from_rotation_z(f.heading))
        })
        .collect()
}

/// The start: over the runway's threshold, along its heading, at the
/// height of the first target and clear of the ground on the way to it,
/// at a fighter's cruise.
pub fn start(ac: &Aircraft, earth: &Earth, place: &Place) -> Start {
    let way = way().map(|(ahead, right)| highest(earth, place, ahead, right) + CLEAR).fold(f64::NEG_INFINITY, f64::max);
    let first = targets(earth, place).first().map_or(way, |&(_, pos, _)| geodesy::from_ecef(pos).height);
    let at = point(place, 0.0, 0.0, way.max(first));
    let density = earth.weather.air(earth.altitude(at.lat, at.lon, at.height)).density;
    let speed = (2.0 * ac.mass * sim::atmosphere::G0 / (density * ac.wing_area * LIFT)).sqrt();
    Start { at, heading: place.heading, speed }
}
