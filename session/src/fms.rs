//! The flight management system: it flies the aircraft along a path in
//! time (`flightpath::Path`), a recorded flight for one. It works out what
//! the path asks where the aircraft is and gives it to the autopilot (NAV
//! and VNAV, `autopilot::Guidance`) and the autothrottle (SPD), and it moves
//! the flaps, the gear and the airbrake. It moves no surface itself, and
//! the aircraft is only ever where its controls take it: how far that is
//! from the path is measured (`Off`).
//!
//! `fly` is a pure function of the path, the time and the state. The path
//! is not part of the flight, which holds only how far along it the
//! aircraft is.
//!
//! - **Along**: the aircraft is abeam one point of the path, whose time is
//!   `Fms::along`. It goes forward only, so a path that crosses itself is
//!   flown in its order. The time by the clock less that is how late the
//!   aircraft is.
//! - **Across**: the course wanted leads back to the path, at `INTERCEPT`
//!   at the most, and the ground track turns to it, on top of the turn of
//!   the path itself a little ahead. All of it is over the ground, so the
//!   aircraft crabs into the wind by itself.
//! - **Height**: the climb of the path, and the height it lacks.
//! - **Speed**: the ground speed of the path, up to `CATCH_UP` faster or
//!   slower to be on time, and the airspeed for it in the wind it meets.
//! - **Flaps**: the first detent at which the speed is `APPROACH` times the
//!   stall speed. **Gear**: down when the path lands within `GEAR_BEFORE`.
//!   **Airbrake**: out where idle is too much. Each only within its limit
//!   speed. It moves a lever when what it wants changes, so a lever the
//!   pilot moves stays there until then.
//!
//! Recorded heights have steps of 25 ft and positions the noise of a
//! receiver, so slopes are taken over some seconds (`AROUND`).
//!
//! Where the path asks for more than the aircraft may do (bank, speed,
//! power) it flies what it may, and goes on along the path. It keeps
//! `CLEAR` above the ground. Before a landing, there, and at the path's end,
//! it lets go: the autopilot holds the height and the heading, and the
//! autothrottle the speed.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use flightpath::Path;
use glam::{DVec3, EulerRot};
use serde::{Deserialize, Serialize};
use sim::geodesy::{Geodetic, ned_frame, to_ecef};
use sim::{Aircraft, Controls, Earth, State};

use crate::autopilot::{self, Autopilot, Guidance};
use crate::autothrottle::{self, Autothrottle, Speed, Stop};
use crate::stall;

const KNOT: f64 = 1852.0 / 3600.0;
const FOOT: f64 = 0.3048;
/// Standard gravity, m/s^2.
const G: f64 = sim::atmosphere::G0;

/// How often it looks, s.
const UPDATE: f64 = 0.1;

/// How fast an error across the path is taken out, 1/s, and an error of
/// the course, which has to be faster: each well inside the loop of the
/// bank (`autopilot::K_BANK`).
const K_ACROSS: f64 = 0.1;
const K_COURSE: f64 = 0.4;
/// The most it turns off the path's course to come back to it.
const INTERCEPT: f64 = 45.0 * PI / 180.0;

/// How long either side of a moment slopes of the path are taken over, s:
/// its course, and its climb and speed.
const COURSE_AROUND: f64 = 2.0;
const AROUND: f64 = 5.0;

/// How long it takes to make up a delay, s, and the most it flies faster or
/// slower for that, of the path's speed.
const ON_TIME: f64 = 30.0;
const CATCH_UP: f64 = 0.15;
/// How long the wind is averaged over, s.
const WIND_SMOOTH: f64 = 10.0;

/// The most bank it uses: 35 degrees in a transport ("Normal operational
/// limits are typically 35 degrees in roll", FAA AC 25.1329-1C, 68.b(2)),
/// which is what has a limit load factor under `TRANSPORT` (14 CFR 25.337
/// allows 2.5, 14 CFR 23.337 before 2017 no less than 3.8 in the normal
/// category at these masses); and 45 degrees in the others, a steep turn
/// (FAA-S-ACS-6C, PA.V.A.S3).
const TRANSPORT_BANK: f64 = 35.0 * PI / 180.0;
const STEEP_BANK: f64 = 45.0 * PI / 180.0;
const TRANSPORT: f64 = 3.0;

/// The approach speed over the stall speed (FAA Airplane Flying Handbook,
/// FAA-H-8083-3C, chapter 9), and how much faster it goes before a notch
/// of flaps comes in.
const APPROACH: f64 = 1.3;
const RETRACT_OVER: f64 = 5.0 * KNOT;

/// The gear is down this long before the path lands, s: at the usual 700
/// ft/min that is 1,400 ft, and "the airplane should be in the landing
/// configuration by 1,000 feet AGL" (Airplane Flying Handbook, chapter 16).
const GEAR_BEFORE: f64 = 120.0;

/// The airbrake goes out where the aircraft is this much too fast at idle,
/// m/s, and in again at `BRAKE_IN`.
const BRAKE_OUT: f64 = 10.0 * KNOT;
const BRAKE_IN: f64 = 3.0 * KNOT;

/// The least height above the ground it flies at, m: 200 ft, the lowest
/// decision height of a category I approach (AIM 1-1-9).
const CLEAR: f64 = 200.0 * FOOT;

/// The levers it moves, as `Controls` has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Levers {
    flaps: f64,
    gear: f64,
    airbrake: f64,
}

/// How far the aircraft is from the path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Off {
    /// To the right of it, m.
    pub across: f64,
    /// Above it, m.
    pub height: f64,
    /// Behind its time, s.
    pub late: f64,
    /// Its indicated airspeed over the one asked for, m/s.
    pub speed: f64,
}

/// What the path asks for that the aircraft may not do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Beyond {
    pub bank: bool,
    pub speed: bool,
    pub height: bool,
}

/// Its state: plain data, carried in `Flight`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fms {
    pub engaged: bool,
    /// VNAV: the heights, the speeds and the levers too, not NAV alone.
    #[serde(default = "crate::autopilot::yes")]
    pub vertical: bool,
    /// Whether there is a path to fly (`flight::tick_along`).
    #[serde(skip)]
    pub available: bool,
    /// The time of the point of the path that the aircraft is abeam, UTC.
    pub along: f64,
    pub off: Off,
    pub beyond: Beyond,
    levers: Levers,
    /// The wind it meets, north, east and down, m/s, without the gusts.
    wind: Option<DVec3>,
    worked: Option<f64>,
}

/// The angle `to` seen from `from`, the short way, rad.
fn turned(from: f64, to: f64) -> f64 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// The most bank it uses in an aircraft.
fn most_bank(ac: &Aircraft) -> f64 {
    if ac.structure.as_ref().is_some_and(|s| s.load_factor[0] < TRANSPORT) { TRANSPORT_BANK } else { STEEP_BANK }
}

/// The path about one of its times, in the axes there.
struct About<'a> {
    path: &'a Path,
    here: DVec3,
    to_ned: glam::DQuat,
}

impl About<'_> {
    fn new(path: &Path, along: f64) -> (About<'_>, flightpath::At) {
        let at = path.at(along);
        (About { path, here: to_ecef(at.place), to_ned: ned_frame(at.place.lat, at.place.lon).conjugate() }, at)
    }

    /// How a place lies from here, north, east and down, m.
    fn ned(&self, pos: DVec3) -> DVec3 {
        self.to_ned * (pos - self.here)
    }

    /// The mean velocity between two times, north and east, and the mean
    /// climb, m/s. At an end of the path it goes on as it was.
    fn between(&self, from: f64, to: f64) -> DVec3 {
        let (first, last) = self.path.span();
        let length = (to - from).min(last - first);
        let from = from.clamp(first, last - length);
        let (a, b) = (self.path.at(from).place, self.path.at(from + length).place);
        let way = self.ned(to_ecef(Geodetic { height: a.height, ..b })) - self.ned(to_ecef(a));
        DVec3::new(way.x, way.y, b.height - a.height) / length
    }
}

/// The velocity of the path over the ground in each piece of the time from
/// one moment to another, m/s: a turn shortens the mean of them, not each.
fn pieces(about: &About, from: f64, to: f64) -> [DVec3; 5] {
    let piece = (to - from) / 5.0;
    std::array::from_fn(|i| about.between(from + i as f64 * piece, from + (i + 1) as f64 * piece))
}

/// The mean over the pieces of a value of each.
fn mean(pieces: &[DVec3; 5], of: impl Fn(&DVec3) -> f64) -> f64 {
    pieces.iter().map(of).sum::<f64>() / 5.0
}

/// How much later the point abeam `pos` is than `along`, s.
fn ahead(path: &Path, along: f64, pos: DVec3) -> f64 {
    let (about, at) = About::new(path, along);
    let v = at.velocity.truncate();
    if v.length() < 1.0 { 0.0 } else { about.ned(pos).truncate().dot(v) / v.length_squared() }
}

/// How far off a point of the path is for each second between its time and
/// the clock's, m: of two laps of a circuit the one flown now is meant.
const LAPS: f64 = 10.0;

/// The time of the point of the path to start from: the nearest, of its
/// points and of the clock's. A leg can be hours long.
fn nearest(path: &Path, utc: f64, pos: DVec3) -> f64 {
    let points = path.points().iter().map(|p| (p.utc, to_ecef(Geodetic { lat: p.lat, lon: p.lon, height: p.height })));
    let away = |(t, at): (f64, DVec3)| (at.distance(pos) + LAPS * (t - utc).abs(), t);
    let start = points.chain([(utc, to_ecef(path.at(utc).place))]).map(away).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(utc, |(_, t)| t);
    let (first, last) = path.span();
    (0..8).fold(start.clamp(first, last), |t, _| (t + ahead(path, t, pos).clamp(-60.0, 60.0)).clamp(first, last))
}

/// Engages it, NAV alone or with VNAV (`vertical`), and the autopilot where
/// it is off, and for VNAV the autothrottle; None where the autopilot cannot be engaged or the path is at its end.
pub fn engage(ac: &Aircraft, earth: &Earth, path: &Path, utc: f64, s: &State, c: &Controls, ap: &Autopilot, at: &Autothrottle, vertical: bool) -> Option<(Fms, Autopilot, Autothrottle)> {
    let along = nearest(path, utc, s.pos);
    if along >= path.span().1 {
        return None;
    }
    let ap = if ap.engaged { *ap } else { autopilot::engage(ac, earth, s, c).ok()? };
    let at = if at.engaged() || !vertical { *at } else { autothrottle::toggle(ac, earth, at, s, c) };
    let levers = Levers { flaps: c.flaps, gear: c.gear, airbrake: c.airbrake };
    let ap = if vertical { Autopilot { changing: None, ..ap } } else { ap };
    Some((Fms { engaged: true, vertical, available: true, along, levers, ..Fms::default() }, ap, at))
}

/// Lets go: the autopilot goes on at the heading there, and levels off if
/// VNAV flew it; and the autothrottle at its speed.
pub fn let_go(fms: &Fms, ap: &Autopilot, at: &Autothrottle, s: &State) -> (Fms, Autopilot, Autothrottle) {
    let ap = match ap.path {
        Some(path) => {
            let on = if path.vertical { autopilot::level_off(ap) } else { *ap };
            Autopilot { path: None, heading: Some(autopilot::heading(s)), ..on }
        }
        None => *ap,
    };
    (Fms { engaged: false, ..*fms }, ap, Autothrottle { ahead: 0.0, ..*at })
}

/// What it asks for in the next step: the autopilot and the autothrottle
/// with it, and the controls with its levers. `utc` is the clock's time.
pub fn fly(ac: &Aircraft, earth: &Earth, path: &Path, utc: f64, fms: &Fms, ap: &Autopilot, at: &Autothrottle, s: &State, c: &Controls) -> (Fms, Autopilot, Autothrottle, Controls) {
    if !fms.engaged || fms.worked.is_some_and(|t| s.time - t < UPDATE - 1e-9) {
        return (*fms, *ap, *at, *c);
    }
    let released = || {
        let (fms, ap, at) = let_go(fms, ap, at, s);
        (fms, ap, at, *c)
    };
    if !ap.engaged {
        return released();
    }
    let step = fms.worked.map_or(UPDATE, |t| s.time - t);
    // Never backwards, and never far at once: by a loop of the path.
    let along = (fms.along + ahead(path, fms.along, s.pos).clamp(0.0, 5.0 * step)).min(path.span().1);
    let local = sim::geodesy::local(s.pos);
    let ground = (earth.ground)(local.geodetic.lat, local.geodetic.lon);
    let height = local.geodetic.height;
    let lands = path.lands_within(along, GEAR_BEFORE);
    if along >= path.span().1 || (lands && height - ground < CLEAR) {
        return released();
    }
    let air = sim::aero::air_at(ac, earth, s, &local);
    let ias = sim::aero::calibrated_airspeed(&air);
    let vel = local.frame.conjugate() * s.vel;
    let gust = vel - local.frame.conjugate() * (s.att * air.v_body);
    let wind = fms.wind.map_or(gust, |w| w + (gust - w) * (step / WIND_SMOOTH).min(1.0));

    // The path here: its course and turn, climb, speed and acceleration.
    let (about, here) = About::new(path, along);
    let aside = about.ned(s.pos);
    let near = about.between(along - COURSE_AROUND, along + COURSE_AROUND);
    let next = about.between(along + COURSE_AROUND, along + 3.0 * COURSE_AROUND);
    let course = near.y.atan2(near.x);
    let (slow, later) = (pieces(&about, along - AROUND, along + AROUND), pieces(&about, along + AROUND, along + 3.0 * AROUND));
    let speed = mean(&slow, |v| v.truncate().length()).max(1.0);

    // Across: how fast the ground track is to turn.
    let over_ground = vel.truncate().length().max(1.0);
    let pace = over_ground / speed;
    let across = aside.y * course.cos() - aside.x * course.sin();
    let back = (K_ACROSS * across / over_ground).clamp(-INTERCEPT.sin(), INTERCEPT.sin()).asin();
    let lacks = turned(vel.y.atan2(vel.x), course - back);
    let bends = turned(course, next.y.atan2(next.x)) / (2.0 * COURSE_AROUND) * pace;
    let turn = K_COURSE * lacks + if lacks.abs() < FRAC_PI_2 { bends } else { 0.0 };
    // No more bank than leaves the stall margin.
    let mass = sim::mass::properties(ac, s).mass;
    let stall = |flaps: f64| at.stall.speed(ac, mass, flaps).map(|v| autothrottle::indicated(&air, v * (sim::atmosphere::SEA_LEVEL_DENSITY / air.density).sqrt()));
    let bank = stall(s.flap).map_or(most_bank(ac), |v| most_bank(ac).min((1.0 / (ias / (autothrottle::MARGIN * v)).powi(2).max(1.03)).acos()));

    // Height.
    let (climbs, next_climbs) = (mean(&slow, |v| v.z), mean(&later, |v| v.z));
    let climb = (climbs + (next_climbs - climbs) * 0.15) * pace;
    let wanted_height = here.place.height.max(if lands { f64::NEG_INFINITY } else { ground + CLEAR });
    let above = wanted_height - height;

    // Speed: on time, over the ground, and through the air for that.
    let late = utc - along;
    let faster = 1.0 + (late / ON_TIME).clamp(-CATCH_UP, CATCH_UP);
    let through = |path: &[DVec3; 5]| mean(path, |v| (v.truncate() * faster - wind.truncate()).length()).hypot(climb);
    let tas = through(&slow);
    let quickens = (through(&later) - tas) / (2.0 * AROUND) * pace;
    let asked = autothrottle::indicated(&air, tas);
    let altitude = earth.altitude(local.geodetic.lat, local.geodetic.lon, height);
    let (least, most) = autothrottle::range(ac, s, c, &air, &at.stall, 1.0);
    let at = if at.engaged() && fms.vertical {
        let speed = match Speed::now(ac, altitude, &air) {
            Speed::Mach(_) => Speed::Mach(tas / air.air.speed_of_sound),
            Speed::Ias(_) => Speed::Ias(asked),
        };
        Autothrottle { speed: Some(speed), ahead: if (least..=most).contains(&asked) { quickens } else { 0.0 }, ..*at }
    } else {
        *at
    };

    let levers = if fms.vertical { levers(ac, &fms.levers, &air, &at, ias, asked, lands, stall) } else { fms.levers };
    let moved = |now: f64, before: f64, after: f64| if before == after { now } else { after };
    let c = Controls {
        flaps: moved(c.flaps, fms.levers.flaps, levers.flaps),
        gear: moved(c.gear, fms.levers.gear, levers.gear),
        airbrake: moved(c.airbrake, fms.levers.airbrake, levers.airbrake),
        ..*c
    };
    let off = Off { across, height: height - here.place.height, late, speed: ias - asked };
    let beyond = Beyond {
        bank: (turn * over_ground / G).atan().abs() > bank,
        speed: !(least..=most).contains(&asked) || (at.stop.is_some() && off.speed.abs() > BRAKE_OUT),
        height: wanted_height > here.place.height,
    };
    let guidance = Guidance { turn, bank, climb, above, floor: (!lands).then_some(ground + CLEAR - height), vertical: fms.vertical };
    let fms = Fms { along, off, beyond, levers, wind: Some(wind), worked: Some(s.time), ..*fms };
    (fms, Autopilot { path: Some(guidance), ..*ap }, at, c)
}

/// Where the levers are to be, from where it last had them.
#[allow(clippy::too_many_arguments)]
fn levers(ac: &Aircraft, now: &Levers, air: &sim::aero::AirData, at: &Autothrottle, ias: f64, asked: f64, lands: bool, stall: impl Fn(f64) -> Option<f64>) -> Levers {
    let up = if ac.gear_time.is_some() { 1.0 } else { 0.0 };
    let allows = |flaps: f64, gear: f64| autothrottle::limit(ac, flaps, gear, air).is_none_or(|v| ias.max(asked) < v);
    // Flaps: a detent at a time, out as the speed asked for needs them.
    let detent = |i: usize| stall::detent(ac, i);
    let off = |i: &usize| (detent(*i) - now.flaps).abs();
    let i = (0..stall::detents(ac)).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(0);
    let slowest = |i: usize| stall(detent(i)).map(|v| APPROACH * v);
    let flaps = if i > 0 && (!allows(detent(i), up) || slowest(i - 1).is_some_and(|v| asked > v + RETRACT_OVER)) {
        detent(i - 1)
    } else if i + 1 < stall::detents(ac) && slowest(i).is_some_and(|v| asked < v) && allows(detent(i + 1), up) {
        detent(i + 1)
    } else {
        now.flaps
    };
    let gear = if ac.gear_time.is_none() {
        now.gear
    } else if !lands {
        1.0
    } else if allows(0.0, 0.0) {
        0.0
    } else {
        now.gear
    };
    let over = ias - asked;
    let airbrake = if ac.airbrake_time.is_none() {
        now.airbrake
    } else if at.stop == Some(Stop::Idle) && over > BRAKE_OUT {
        1.0
    } else if over < BRAKE_IN || at.stop != Some(Stop::Idle) {
        0.0
    } else {
        now.airbrake
    };
    Levers { flaps, gear, airbrake }
}

/// The aircraft on the path at `utc`, flying as it does there, with its
/// flaps, gear and power near what that needs, and the FMS to engage: the
/// trims still to be solved (`flight::begin_on`). None where the path is on
/// the ground then, or over.
pub fn start(ac: &Aircraft, earth: &Earth, path: &Path, utc: f64) -> Option<(State, Controls, stall::Solve)> {
    let (first, last) = path.span();
    let (about, here) = About::new(path, utc);
    if !(first..last).contains(&utc) || here.on_ground {
        return None;
    }
    let v = about.between(utc - AROUND, utc + AROUND);
    let near = about.between(utc - COURSE_AROUND, utc + COURSE_AROUND);
    let next = about.between(utc + COURSE_AROUND, utc + 3.0 * COURSE_AROUND);
    let ground = near.truncate().normalize_or_zero() * v.truncate().length();
    let still = State::at(here.place, 0.0, 0.0);
    let local = sim::geodesy::local(still.pos);
    let wind = local.frame.conjugate() * earth.wind(still.pos);
    let through = DVec3::new(ground.x, ground.y, -v.z) - wind;
    let (heading, climb) = (through.y.atan2(through.x), (-through.z).atan2(through.truncate().length()));
    let bank = (turned(near.y.atan2(near.x), next.y.atan2(next.x)) / (2.0 * COURSE_AROUND) * v.truncate().length() / G).atan().clamp(-most_bank(ac), most_bank(ac));
    let gear = if ac.gear_time.is_some() && !path.lands_within(utc, GEAR_BEFORE) { 1.0 } else { 0.0 };
    // The least flaps that carry it with the margin.
    let air = sim::aero::air_data(&State { vel: local.frame * through, ..still }, earth.weather.air(earth.altitude(here.place.lat, here.place.lon, here.place.height)), DVec3::ZERO);
    let equivalent = sim::aero::equivalent_airspeed(&air);
    let stalls = stall::Solve::all(ac);
    let last = stall::detents(ac) - 1;
    let flaps = (0..last).map(|i| stall::detent(ac, i)).find(|&flaps| stalls.speed(ac, ac.mass, flaps).is_some_and(|v| equivalent >= APPROACH * v)).unwrap_or(stall::detent(ac, last));
    let controls = Controls { flaps, gear, throttle: 0.5, ..Controls::default() };
    let level = State::at(here.place, 0.0, through.length()).airborne(ac, &controls);
    let att = local.frame * glam::DQuat::from_euler(EulerRot::ZYX, heading, climb, bank);
    Some((State { att, vel: local.frame * (through + wind), flap: flaps, ..level }, controls, stalls))
}
