//! The whole state of a session, and how it advances. Plain data, so a
//! snapshot of `Flight` survives a page reload.

use std::collections::HashSet;
use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};
use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, step};

use crate::airport::Site;

/// Keys currently held, as `KeyboardEvent.code` values. Codes name
/// physical keys, so bindings are the same on every keyboard layout.
pub type Keys = HashSet<String>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Camera {
    Chase,
    Cockpit,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Flight {
    pub state: State,
    pub controls: Controls,
    pub camera: Camera,
    pub paused: bool,
    /// Heading the chase camera looks along; trails the aircraft's.
    pub chase_heading: f64,
    /// Frame time not yet consumed by fixed simulation steps, s.
    pub leftover: f64,
    /// How far the propeller has turned, rad, less whole turns.
    pub propeller: f64,
    /// How far the wheels have rolled along the ground, m.
    pub rolled: f64,
}

/// One-shot actions, triggered on key press.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    StartOnRunway,
    StartInAir,
    ToggleCamera,
    TogglePause,
}

pub fn command(code: &str) -> Option<Command> {
    match code {
        "Backspace" | "Digit1" => Some(Command::StartOnRunway),
        "Digit2" => Some(Command::StartInAir),
        "KeyC" => Some(Command::ToggleCamera),
        "KeyP" => Some(Command::TogglePause),
        _ => None,
    }
}

impl Flight {
    /// Lined up at the start of the runway.
    pub fn on_runway(ac: &Aircraft, earth: &Earth, site: &Site) -> Flight {
        let start = site.on_centreline(30.0 - site.length / 2.0);
        Flight {
            state: State::parked(ac, earth, start.lat, start.lon, site.heading),
            controls: Controls::default(),
            camera: Camera::Chase,
            paused: false,
            chase_heading: site.heading,
            leftover: 0.0,
            propeller: 0.0,
            rolled: 0.0,
        }
    }

    /// On final for the runway: 5 km out, 300 m above the runway, at 90 kt.
    pub fn in_air(ac: &Aircraft, earth: &Earth, site: &Site) -> Flight {
        let threshold = site.on_centreline(-site.length / 2.0);
        let start = Geodetic {
            height: (earth.ground)(threshold.lat, threshold.lon) + 300.0,
            ..site.on_centreline(-5000.0 - site.length / 2.0)
        };
        Flight {
            state: State::at(start, site.heading, 46.0),
            controls: Controls {
                throttle: 0.5,
                ..Controls::default()
            },
            ..Flight::on_runway(ac, earth, site)
        }
    }
}

pub fn apply(
    ac: &Aircraft,
    earth: &Earth,
    site: &Site,
    flight: &Flight,
    command: Command,
) -> Flight {
    match command {
        Command::StartOnRunway => Flight {
            camera: flight.camera,
            ..Flight::on_runway(ac, earth, site)
        },
        Command::StartInAir => Flight {
            camera: flight.camera,
            ..Flight::in_air(ac, earth, site)
        },
        Command::ToggleCamera => Flight {
            camera: match flight.camera {
                Camera::Chase => Camera::Cockpit,
                Camera::Cockpit => Camera::Chase,
            },
            ..*flight
        },
        Command::TogglePause => Flight {
            paused: !flight.paused,
            ..*flight
        },
    }
}

fn axis(keys: &Keys, positive: &[&str], negative: &[&str]) -> f64 {
    let held = |codes: &[&str]| codes.iter().any(|c| keys.contains(*c)) as i32;
    (held(positive) - held(negative)) as f64
}

fn toward(current: f64, target: f64, rate: f64, dt: f64) -> f64 {
    current + (target - current).clamp(-rate * dt, rate * dt)
}

/// How far pitch trim goes either way, as a fraction of the stick's travel.
pub const TRIM_RANGE: f64 = 0.5;

/// Turns held keys into control positions. A key is all or nothing, so
/// the stick travels toward the key at a limited rate and springs back
/// when released; throttle and trim stay where they are left.
pub fn shape(prev: &Controls, keys: &Keys, dt: f64) -> Controls {
    let stick = |current, target: f64| {
        toward(current, target, if target == 0.0 { 3.0 } else { 1.5 }, dt)
    };
    Controls {
        pitch: stick(prev.pitch, axis(keys, &["KeyS", "ArrowDown"], &["KeyW", "ArrowUp"])),
        roll: stick(prev.roll, axis(keys, &["KeyD", "ArrowRight"], &["KeyA", "ArrowLeft"])),
        yaw: stick(prev.yaw, axis(keys, &["KeyE"], &["KeyQ"])),
        throttle: (prev.throttle + 0.5 * dt * axis(keys, &["KeyR", "PageUp"], &["KeyF", "PageDown"]))
            .clamp(0.0, 1.0),
        trim: (prev.trim + 0.1 * dt * axis(keys, &["KeyG"], &["KeyT"])).clamp(-TRIM_RANGE, TRIM_RANGE),
        brake: axis(keys, &["Space"], &[]),
    }
}

/// Shortest signed angle from `from` to `to`.
fn angle_between(from: f64, to: f64) -> f64 {
    (to - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// Advances the session by one rendered frame of `dt` seconds.
pub fn tick(ac: &Aircraft, earth: &Earth, flight: &Flight, keys: &Keys, dt: f64) -> Flight {
    if flight.paused {
        return *flight;
    }
    let controls = shape(&flight.controls, keys, dt);
    let time = flight.leftover + dt;
    let steps = (time / DT).floor();
    let state = (0..steps as usize)
        .fold(flight.state, |s, _| step(ac, earth, &s, &controls, DT));

    let telemetry = sim::telemetry(ac, earth, &state);
    let heading = telemetry.heading;
    let follow = 1.0 - (-3.0 * dt).exp();
    // What turns for show: the propeller with the engine, the wheels with
    // the ground. A wrecked aircraft's engine has stopped.
    let simulated = steps * DT;
    let turning = if state.crashed { 0.0 } else { sim::aero::engine_rpm(ac, controls.throttle) * TAU / 60.0 };
    let rolling = if telemetry.on_ground { (state.att.conjugate() * state.vel).x } else { 0.0 };
    Flight {
        state,
        controls,
        propeller: (flight.propeller + turning * simulated).rem_euclid(TAU),
        rolled: flight.rolled + rolling * simulated,
        chase_heading: flight.chase_heading
            + follow * angle_between(flight.chase_heading, heading),
        leftover: time - steps * DT,
        ..*flight
    }
}
