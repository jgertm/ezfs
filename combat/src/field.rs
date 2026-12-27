//! Where a round of Air Combat takes place: the start in the air over
//! the runway, and the targets ahead of it and round it. The same at a
//! place each time, so that a player can better a time.

use std::f64::consts::{FRAC_PI_2, TAU};

use glam::{DQuat, DVec3};
use noise::{COMBAT_FIELD, xxh32};
use sim::geodesy::{self, Geodetic};
use sim::{Aircraft, Earth};

use crate::enemy::{self, Enemy, Post};
use crate::round::Kind;

/// Where a round starts from: the runway's threshold, and its heading.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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

/// The radius of the circle an enemy patrols on, m.
const PATROL: f64 = 1500.0;

/// Enemies that come together: how many, the least and the most skill of
/// one, and how many go after the player at a time.
#[derive(Clone, Copy, Debug)]
pub struct Wave {
    pub enemies: usize,
    pub skill: [f64; 2],
    pub attackers: usize,
}

/// The waves of a round, from beginners to good pilots.
pub const WAVES: [Wave; 5] = [
    Wave { enemies: 2, skill: [0.0, 0.3], attackers: 1 },
    Wave { enemies: 2, skill: [0.2, 0.4], attackers: 1 },
    Wave { enemies: 2, skill: [0.35, 0.5], attackers: 1 },
    Wave { enemies: 3, skill: [0.5, 0.6], attackers: 2 },
    Wave { enemies: 3, skill: [0.6, 0.7], attackers: 2 },
];

/// The posts there are, and so the most enemies of a wave.
const POSTS: usize = 3;

/// The places from which the waves after the first come, how far they are
/// from the middle of the ring, and how far at least from the player, m.
const GATES: usize = 6;
const GATE: f64 = 7000.0;
const UNSEEN: f64 = 5000.0;

/// The share of the wing's lift coefficient range the start flies at: a
/// fighter's cruise.
const LIFT: f64 = 0.2;

/// The world's random numbers for a place, 0 to 1. A place is told from
/// another by its position to about 100 m, and by its heading.
pub fn seed(place: &Place) -> [u32; 3] {
    let cell = |rad: f64| (rad.to_degrees() * 1000.0).round() as i32 as u32;
    [cell(place.lat), cell(place.lon), (place.heading.rem_euclid(TAU).to_degrees() / 10.0).round() as u32]
}

fn random(place: &Place, target: usize, value: u32) -> f64 {
    chance(seed(place), target, value)
}

fn chance([a, b, c]: [u32; 3], target: usize, value: u32) -> f64 {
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

/// The middle of the circle an enemy patrols on, m ahead and right: beyond
/// the first targets, the one to the right and the next to the left, and
/// the third nearer, to the right.
fn post(place: &Place, n: usize) -> (f64, f64) {
    let side = if n % 2 == 0 { 1.0 } else { -1.0 };
    let ahead = if n < 2 { 4800.0 } else { 900.0 };
    (ahead + 1200.0 * random(place, 100 + n, 0), side * (1500.0 + 900.0 * random(place, 100 + n, 1)))
}

/// The places on that circle, from its middle, at which its ground is
/// looked at.
fn circle() -> impl Iterator<Item = (f64, f64)> {
    let rim = (0..8).map(|i| (TAU * i as f64 / 8.0).sin_cos()).map(|(s, c)| (PATROL * c, PATROL * s));
    std::iter::once((0.0, 0.0)).chain(rim)
}

/// The posts, each at a height clear of the ground under its circle.
pub fn posts(earth: &Earth, place: &Place) -> Vec<Post> {
    (0..POSTS)
        .map(|n| {
            let (ahead, right) = post(place, n);
            let under = circle().map(|(a, r)| highest(earth, place, ahead + a, right + r)).fold(f64::NEG_INFINITY, f64::max);
            let height = under + CLEAR + 200.0 + SPREAD * random(place, 100 + n, 2);
            Post { at: geodesy::to_ecef(point(place, ahead, right, height)), radius: PATROL, right: random(place, 100 + n, 3) < 0.5 }
        })
        .collect()
}

/// A gate, m ahead and right.
fn gate(place: &Place, n: usize) -> (f64, f64) {
    let bearing = TAU * (n as f64 + random(place, 200, 0)) / GATES as f64;
    (MIDDLE + GATE * bearing.cos(), GATE * bearing.sin())
}

/// The gates, ECEF, clear of the ground under them.
pub fn gates(earth: &Earth, place: &Place) -> Vec<DVec3> {
    (0..GATES)
        .map(|n| {
            let (ahead, right) = gate(place, n);
            geodesy::to_ecef(point(place, ahead, right, highest(earth, place, ahead, right) + CLEAR + 200.0 + SPREAD * random(place, 200 + n, 1)))
        })
        .collect()
}

/// How good the pilot of the `n`th enemy of a wave is.
fn skill(seed: [u32; 3], wave: usize, n: usize) -> f64 {
    let [least, most] = WAVES[wave].skill;
    least + (most - least) * chance(seed, 100 + 10 * wave + n, 5)
}

/// The first wave at its posts, the first of them the target `first`: each
/// on its circle, at the height of its post, at a fighter's cruise.
pub fn enemies(ac: &Aircraft, earth: &Earth, place: &Place, posts: &[Post], first: usize) -> Vec<Enemy> {
    (0..WAVES[0].enemies)
        .map(|n| {
            let (ahead, right) = post(place, n);
            let bearing = TAU * random(place, 100 + n, 4);
            let height = geodesy::from_ecef(posts[n].at).height;
            let at = point(place, ahead + PATROL * bearing.cos(), right + PATROL * bearing.sin(), height);
            let heading = place.heading + bearing + if posts[n].right { FRAC_PI_2 } else { -FRAC_PI_2 };
            enemy::start(ac, first + n, at, heading, cruise(ac, earth, at), posts[n], skill(seed(place), 0, n))
        })
        .collect()
}

/// A later wave, side by side at the nearest gate that is far enough from
/// the player, on the way to its posts.
#[allow(clippy::too_many_arguments)]
pub fn wave(ac: &Aircraft, earth: &Earth, seed: [u32; 3], posts: &[Post], gates: &[DVec3], wave: usize, first: usize, player: DVec3) -> Vec<Enemy> {
    let far = |g: &DVec3| g.distance(player);
    let near = gates.iter().filter(|g| far(g) >= UNSEEN).min_by(|a, b| far(a).total_cmp(&far(b)));
    let Some(&gate) = near.or_else(|| gates.iter().max_by(|a, b| far(a).total_cmp(&far(b)))) else { return Vec::new() };
    let here = geodesy::local(gate);
    (0..WAVES[wave].enemies)
        .map(|n| {
            let to = here.frame.conjugate() * (posts[n].at - gate);
            let heading = to.y.atan2(to.x);
            let (sin, cos) = heading.sin_cos();
            let aside = 120.0 * (n as f64 - 1.0);
            let at = here.offset(DVec3::new(-sin * aside, cos * aside, 0.0));
            enemy::start(ac, first + n, at, heading, cruise(ac, earth, at), posts[n], skill(seed, wave, n))
        })
        .collect()
}

/// Where the ground must be known before a round can start, rad: at the
/// start, on the way to the first targets, and at each target, all that
/// `targets`, `posts`, `gates` and `start` look at.
pub fn ground_points(place: &Place) -> Vec<(f64, f64)> {
    way()
        .chain(floats(place).into_iter().map(|f| (f.ahead, f.right)))
        .chain((0..POSTS).flat_map(|n| circle().map(move |(a, r)| (post(place, n).0 + a, post(place, n).1 + r))))
        .chain((0..GATES).map(|n| gate(place, n)))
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
    Start { at, heading: place.heading, speed: cruise(ac, earth, at) }
}

/// A fighter's cruise at a place, true airspeed, m/s.
fn cruise(ac: &Aircraft, earth: &Earth, at: Geodetic) -> f64 {
    let density = earth.weather.air(earth.altitude(at.lat, at.lon, at.height)).density;
    (2.0 * ac.mass * sim::atmosphere::G0 / (density * ac.wing_area * LIFT)).sqrt()
}
