//! The whole state of a session, and how it advances. Plain data, so a
//! snapshot of `Flight` survives a page reload.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use sim::{Aircraft, Controls, DT, State, step};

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
    /// Lined up at the south end of the runway, facing north.
    pub fn on_runway(ac: &Aircraft) -> Flight {
        Flight {
            state: State::parked(ac, -440.0, 0.0, 0.0),
            controls: Controls::default(),
            camera: Camera::Chase,
            paused: false,
            chase_heading: 0.0,
            leftover: 0.0,
        }
    }

    /// On a long final for the runway at 2000 ft and 90 kt.
    pub fn in_air(ac: &Aircraft) -> Flight {
        Flight {
            state: State {
                pos: glam::DVec3::new(-6000.0, 0.0, -600.0),
                ..State::airborne(600.0, 46.0, 0.0)
            },
            controls: Controls {
                throttle: 0.5,
                ..Controls::default()
            },
            ..Flight::on_runway(ac)
        }
    }
}

pub fn apply(ac: &Aircraft, flight: &Flight, command: Command) -> Flight {
    match command {
        Command::StartOnRunway => Flight {
            camera: flight.camera,
            ..Flight::on_runway(ac)
        },
        Command::StartInAir => Flight {
            camera: flight.camera,
            ..Flight::in_air(ac)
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
        trim: (prev.trim + 0.1 * dt * axis(keys, &["KeyG"], &["KeyT"])).clamp(-0.5, 0.5),
        brake: axis(keys, &["Space"], &[]),
    }
}

/// Shortest signed angle from `from` to `to`.
fn angle_between(from: f64, to: f64) -> f64 {
    (to - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// Advances the session by one rendered frame of `dt` seconds.
pub fn tick(ac: &Aircraft, flight: &Flight, keys: &Keys, dt: f64) -> Flight {
    if flight.paused {
        return *flight;
    }
    let controls = shape(&flight.controls, keys, dt);
    let time = flight.leftover + dt;
    let steps = (time / DT).floor();
    let state = (0..steps as usize).fold(flight.state, |s, _| step(ac, &s, &controls, DT));

    let heading = sim::telemetry(ac, &state).heading;
    let follow = 1.0 - (-3.0 * dt).exp();
    Flight {
        state,
        controls,
        chase_heading: flight.chase_heading
            + follow * angle_between(flight.chase_heading, heading),
        leftover: time - steps * DT,
        ..*flight
    }
}
