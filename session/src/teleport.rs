//! A flight taken to another place at once: the map's click (`app`'s
//! `pause.rs`). Pure functions: `ground` says where the ground and what
//! stands on it must be known, `begin` makes the start there, and `arrived`
//! gives it what the flight before keeps.
//!
//! It arrives in the air with the heading, the airspeed and the height above
//! sea level that it had, level and in trim, at the power that holds the
//! speed. It is never lower than `CLEAR` over the highest thing near its way.
//! One that stood on the ground, or flew too slowly to go on with its flaps
//! up, arrives at a start's speed.
//!
//! | What | After the jump |
//! |---|---|
//! | Damage, fuel, loads, weather, time, lights, camera, look | as before |
//! | Gear, flaps, airbrake, reversers, brakes, trims | up, in and off; trimmed |
//! | Engines shut down | still shut down |
//! | Autopilot | on if it was, holding the new height, in HDG if it was |
//! | Autothrottle | on if it was, at its speed |
//! | FMS | off |
//! | Crashed | a new start: a whole aircraft with its fuel |

use sim::geodesy::Geodetic;
use sim::{Aircraft, Controls, Earth, State};

use crate::autopilot::{self, Autopilot};
use crate::autothrottle::{self, Autothrottle};
use crate::flight::{self, Beginning, Flight};

/// How far above the highest obstacle near its way the aircraft arrives, m,
/// at the least, and how far to each side of it obstacles count: 1,000 ft
/// and 2,000 ft, of a flight over a congested area (14 CFR 91.119(b)).
pub const CLEAR: f64 = 1000.0 * 0.3048;
pub const BESIDE: f64 = 2000.0 * 0.3048;

/// How much of its flight ahead must be clear, s, and at least how far, m:
/// a pilot's time to look round and climb. Choices.
const AHEAD: f64 = 30.0;
const LEAST_AHEAD: f64 = 2000.0;

/// How far apart the places are at which the ground is asked for, m.
const APART: f64 = 200.0;

/// How much higher than the ground as a coarse tile has it something may
/// stand, m: the highest building (828 m, Burj Khalifa, CTBUH), the error of
/// that ground, and the geoid's 193 m from its lowest to its highest.
const MAY_STAND: f64 = 1500.0;

/// The least true airspeed that a start in the air has, m/s: a light
/// aircraft's cruise (`app`'s `start.rs`).
const LEAST_SPEED: f64 = 60.0;

/// The equivalent airspeed the flight before had that it goes on with, m/s;
/// None where it takes a start's.
fn kept_speed(ac: &Aircraft, earth: &Earth, before: &Flight) -> Option<f64> {
    let s = &before.state;
    let local = sim::geodesy::local(s.pos);
    let speed = sim::aero::equivalent_airspeed(&sim::aero::air_at(ac, earth, s, &local));
    let flies = !s.crashed && !sim::telemetry(ac, earth, s).on_ground;
    // With a fifth over the stall, as `flight::approach_speed`.
    (flies && speed >= 1.2 * flight::stall_speed(ac)).then_some(speed)
}

/// The true airspeed at `at`, m/s: the one kept, under the airframe's limits
/// in the air there, or a start's.
fn speed(ac: &Aircraft, earth: &Earth, before: &Flight, at: Geodetic) -> f64 {
    let Some(kept) = kept_speed(ac, earth, before) else {
        let least = if ac.helicopter.is_some() { 0.0 } else { LEAST_SPEED };
        return flight::true_airspeed(earth, at, flight::approach_speed(ac)).max(least);
    };
    let wanted = flight::true_airspeed(earth, at, kept);
    let state = State::at(at, 0.0, wanted);
    let state = flight::in_the_wind(earth, state);
    let air = sim::aero::air_at(ac, &earth.steady(state.pos), &state, &sim::geodesy::local(state.pos));
    match autothrottle::limit(ac, 0.0, 1.0, &air) {
        Some(most) => wanted * (most / autothrottle::indicated(&air, wanted)).min(1.0),
        None => wanted,
    }
}

/// The places, rad, near its way from a place (rad) at which it must clear
/// the ground: `BESIDE` to each side, and as far ahead as it soon is. The
/// rows go ahead, each from its first place on.
pub fn ground(ac: &Aircraft, before: &Flight, lat: f64, lon: f64) -> Vec<Vec<Geodetic>> {
    let heading = autopilot::heading(&before.state);
    let ahead = (AHEAD * before.state.vel.length().max(flight::approach_speed(ac))).max(LEAST_AHEAD);
    let here = sim::geodesy::ned_frame(lat, lon);
    let from = sim::geodesy::to_ecef(Geodetic { lat, lon, height: 0.0 });
    let (sin, cos) = heading.sin_cos();
    let (along, across) = (((ahead + BESIDE) / APART).ceil() as usize, (BESIDE / APART).ceil() as i32);
    (-across..=across)
        .map(|j| {
            let side = BESIDE * f64::from(j) / f64::from(across);
            (0..=along)
                .map(|i| {
                    let on = (ahead + BESIDE) * i as f64 / along as f64 - BESIDE;
                    let place = from + here * glam::DVec3::new(on * cos - side * sin, on * sin + side * cos, 0.0);
                    Geodetic { height: 0.0, ..sim::geodesy::from_ecef(place) }
                })
                .collect()
        })
        .collect()
}

/// Those places near its way whose ground, and what stands on it, can lift
/// the arrival: all but those far below the height it keeps. `rough` gives
/// the ground's height at a place, rad, above the ellipsoid, m, as far as it
/// is known. Each has that height.
pub fn low(ac: &Aircraft, before: &Flight, lat: f64, lon: f64, rough: impl Fn(f64, f64) -> Option<f64>) -> Vec<Geodetic> {
    let kept = sim::geodesy::from_ecef(before.state.pos).height;
    let here = Geodetic { lat, lon, height: rough(lat, lon).unwrap_or(0.0) };
    let near = ground(ac, before, lat, lon).into_iter().flatten().filter_map(|p| {
        let height = rough(p.lat, p.lon);
        height.is_none_or(|h| h + CLEAR + MAY_STAND > kept).then_some(Geodetic { height: height.unwrap_or(0.0), ..p })
    });
    std::iter::once(here).chain(near).collect()
}

/// The start at a place, rad, of the flight `before`, nothing solved yet.
/// `highest` is the ellipsoid height, m, of the highest thing that stands
/// near its way, if any does; the ground there is the earth's.
pub fn begin(ac: &Aircraft, earth: &Earth, before: &Flight, lat: f64, lon: f64, highest: Option<f64>) -> Beginning {
    let was = sim::geodesy::from_ecef(before.state.pos);
    let altitude = earth.altitude(was.lat, was.lon, was.height);
    let ground = ground(ac, before, lat, lon).into_iter().flatten().map(|p| (earth.ground)(p.lat, p.lon)).fold(f64::NEG_INFINITY, f64::max);
    let clear = highest.map_or(ground, |top| top.max(ground)) + CLEAR;
    // The same height above sea level: over the geoid there.
    let height = (altitude - earth.altitude(lat, lon, 0.0)).max(clear);
    let at = Geodetic { lat, lon, height };
    let heading = autopilot::heading(&before.state);
    let old = &before.controls;
    let controls = Controls {
        throttle: 0.5,
        gear: if ac.gear_time.is_some() { 1.0 } else { 0.0 },
        cutoff: old.cutoff && !before.state.crashed,
        shut: if before.state.crashed { Default::default() } else { old.shut },
        damper_off: old.damper_off,
        governor_off: old.governor_off,
        by_position: old.by_position,
        ..Controls::default()
    };
    let state = State::at(at, heading, speed(ac, earth, before, at)).airborne(ac, &controls);
    let state = State { time: before.state.time, around: sim::wind::Around::starting(before.state.time), ..state };
    let state = if before.state.crashed { state } else { State { used: before.state.used, damage: before.state.damage, ..state } };
    let state = flight::in_the_wind(earth, state);
    flight::begin_level(ac, earth, Flight { state, controls, parking_brake: false, ..Flight::standing(ac, earth, lat, lon, heading) })
}

/// The flight once `begin` is solved, `made`, with what it keeps of the
/// flight before, and its autopilot and autothrottle on again if they were.
pub fn arrived(ac: &Aircraft, earth: &Earth, before: &Flight, made: Flight) -> Flight {
    let flight = Flight { trim_rate: before.trim_rate, ..flight::started_again(before, made) };
    if before.state.crashed {
        return flight;
    }
    let (s, c) = (&flight.state, &flight.controls);
    let autopilot = match before.autopilot.engaged {
        true => autopilot::engage(ac, earth, s, c).map_or(Autopilot::default(), |on| {
            let turns = before.autopilot.heading.is_some() || before.autopilot.path.is_some();
            Autopilot { heading: turns.then(|| autopilot::heading(s)), ..on }
        }),
        false => Autopilot::default(),
    };
    let idle = Autothrottle { stall: before.autothrottle.stall, ..Autothrottle::default() };
    let autothrottle = if before.autothrottle.engaged() { autothrottle::toggle(ac, earth, &idle, s, c) } else { idle };
    Flight { autopilot, autothrottle, ..flight }
}
