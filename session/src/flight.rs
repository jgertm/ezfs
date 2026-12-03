//! The whole state of a session, and how it advances. Plain data, so a
//! snapshot of `Flight` survives a page reload.

use std::f64::consts::TAU;

use input::{Command, Inputs};
use serde::{Deserialize, Serialize};
use sim::atmosphere::Weather;
use sim::loading::Loads;
use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, step};

use crate::airport::Site;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Camera {
    Chase,
    Cockpit,
    Observer,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Flight {
    pub state: State,
    pub controls: Controls,
    pub camera: Camera,
    #[serde(default)]
    pub look: crate::look::Look,
    #[serde(skip)]
    pub actions: crate::actions::State,
    #[serde(skip)]
    pub captured: u32,
    #[serde(skip)]
    pub throttle_gesture: input::throttle::Throttle,
    pub paused: bool,
    /// Heading the chase camera looks along; trails the aircraft's.
    pub chase_heading: f64,
    #[serde(default)]
    pub observer: Option<Observer>,
    /// Frame time not yet consumed by fixed simulation steps, s.
    pub leftover: f64,
    /// How far the wheels have rolled along the ground, m.
    pub rolled: f64,
    /// The time, UTC, as seconds since 1970 counted as POSIX does: see
    /// `sky::time`. It runs with the simulation, and stops when it is
    /// paused.
    pub utc: f64,
    /// The weather: see `sim::atmosphere`.
    #[serde(default)]
    pub weather: Weather,
    /// What is loaded at each of the aircraft's stations, kg; None for
    /// its reference loading, as its flight model file describes it.
    #[serde(default)]
    pub loads: Option<Loads>,
    /// Carried, not flown: see `carry`.
    #[serde(default)]
    pub carried: bool,
    /// How fast a carried flight turns, rad/s, to the right seen from
    /// above, about the vertical: see `carry`.
    #[serde(default)]
    pub turn: f64,
    /// How fast a carried flight's propeller speeds up, as e-folds of
    /// its speed a second, or slows down: see `carry`.
    #[serde(default)]
    pub spool: f64,
    /// Whether the parking brake is set: the wheel brakes are held on
    /// whatever the pilot's feet do. A flight that starts on a runway
    /// starts with it set, as an aircraft lined up is held, because a
    /// real runway is not level: the first 80 m of Palo Alto's 31 fall
    /// 0.7%, and a 172 at idle with its brakes off rolls down that. It
    /// comes off for good when the pilot first opens the throttle or
    /// touches the brakes.
    #[serde(default)]
    pub parking_brake: bool,
    /// The aircraft's own lights' switches.
    #[serde(default)]
    pub lights: Switches,
}

/// A stationary ground eye and the trajectory that must pass it before a cut.
/// Stored in ECEF so following the aircraft never drags the observer.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Observer {
    pub eye: [f64; 3],
    pub along: [f64; 3],
    pub since: f64,
}
impl Observer {
    pub fn advance(earth: &Earth, flight: &Flight) -> Self {
        let local = sim::geodesy::local(flight.state.pos);
        let velocity = local.frame.conjugate() * flight.state.vel;
        let speed = velocity.x.hypot(velocity.y);
        if let Some(held) = flight.observer {
            let passed = (flight.state.pos - glam::DVec3::from_array(held.eye))
                .dot(glam::DVec3::from_array(held.along)) > speed.max(5.0);
            if flight.state.time - held.since < 6.0 || !passed || speed < 5.0 {
                return held;
            }
        }
        let heading = if speed >= 5.0 { velocity.y.atan2(velocity.x) } else { flight.chase_heading };
        let forward = glam::DVec3::new(heading.cos(), heading.sin(), 0.0);
        let side = glam::DVec3::new(-heading.sin(), heading.cos(), 0.0);
        let agl = (local.geodetic.height - (earth.ground)(local.geodetic.lat, local.geodetic.lon)).max(0.0);
        let place = local.offset(forward * (speed * 3.0).max(40.0) + side * (agl * 0.2).clamp(30.0, 150.0));
        let eye = sim::geodesy::to_ecef(Geodetic {
            height: (earth.ground)(place.lat, place.lon) + 1.7, ..place
        });
        Self { eye: eye.to_array(), along: (local.frame * forward).to_array(), since: flight.state.time }
    }
}

/// The switches of an aircraft's own lights. A 172S has one each for
/// the beacon, the position ("nav") lights, the strobes, the landing and
/// the taxi light; here two stand for them: the lights that show where
/// the aircraft is (position lights and anticollision lights, which 14
/// CFR 91.209 asks to be on from sunset to sunrise, and anticollision
/// lights whenever they are fitted), and the lights it sees by (landing
/// and taxi). Both start on.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Switches {
    pub exterior: bool,
    pub landing: bool,
}

impl Default for Switches {
    fn default() -> Switches {
        Switches { exterior: true, landing: true }
    }
}

/// The controls of an aircraft on its parking brake, as `tick` sets
/// them: brakes full on, throttle closed.
pub const PARKED: Controls = Controls {
    pitch: 0.0,
    roll: 0.0,
    yaw: 0.0,
    throttle: 0.0,
    brake: 1.0,
    trim: 0.0,
    flaps: 0.0,
    cutoff: false,
    gear: 0.0,
    airbrake: 0.0,
    roll_trim: 0.0,
    yaw_trim: 0.0,
    by_position: false,
};

impl Flight {
    /// Lined up at the start of the runway, at rest on its parking
    /// brake.
    pub fn on_runway(ac: &Aircraft, earth: &Earth, site: &Site) -> Flight {
        let start = site.start();
        Flight {
            state: State::at_rest(ac, earth, start.lat, start.lon, site.heading, &PARKED),
            controls: Controls::default(),
            camera: Camera::Chase,
            look: Default::default(), actions: Default::default(), captured: 0,
            throttle_gesture: Default::default(),
            paused: false,
            chase_heading: site.heading,
            observer: None,
            leftover: 0.0,
            rolled: 0.0,
            utc: 0.0,
            weather: Weather::STANDARD,
            loads: None,
            carried: false,
            turn: 0.0,
            spool: 0.0,
            parking_brake: true,
            lights: Switches::default(),
        }
    }

    /// Require fresh flight input after a pause or a menu transition.
    pub fn reset_menu_input(&mut self) {
        self.actions.open = false;
        self.captured = crate::actions::CAPTURE;
        self.throttle_gesture = Default::default();
    }

    /// On final for the runway: 5 km out, 300 m above the runway, at 90
    /// kt or, for an aircraft whose wing is too heavily loaded for that,
    /// at the speed where it flies at a lift coefficient of 0.9, well
    /// short of any wing's stall.
    pub fn in_air(ac: &Aircraft, earth: &Earth, site: &Site) -> Flight {
        let threshold = site.on_centreline(-site.length / 2.0);
        let start = Geodetic {
            height: (earth.ground)(threshold.lat, threshold.lon) + 300.0,
            ..site.on_centreline(-5000.0 - site.length / 2.0)
        };
        let mut controls = Controls { throttle: 0.5, ..Controls::default() };
        let mut speed = approach_speed(ac);
        let jet = matches!(ac.engine, sim::propulsion::Engine::Turbojet(_));
        if jet {
            // Gear down, landing flaps and a three-degree path to the threshold.
            speed *= 1.13;
            controls.flaps = 1.0;
            controls.throttle = 0.2;
        }
        let mut state = State::at(start, site.heading, speed).airborne(ac, &controls);
        if jet {
            state.flap = controls.flaps;
            state.vel = state.att * glam::DQuat::from_rotation_y(-3f64.to_radians()) * glam::DVec3::X * speed;
            if let Some(trim) = crate::level_trim::tab(ac, earth, &state, controls) {
                controls.trim = trim;
            }
        }
        Flight {
            state,
            controls,
            parking_brake: false,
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
    if flight.paused && matches!(command, Command::ToggleActions | Command::RecenterLook) { return *flight; }
    if matches!(command, Command::FlapsUp) && flight.captured & (1 << 14) != 0 { return *flight; }
    if matches!(command, Command::FlapsDown) && flight.captured & (1 << 15) != 0 { return *flight; }
    // D-pad flap presses belong to the live list while it captures input.
    if flight.actions.open && matches!(command, Command::FlapsDown | Command::FlapsUp) { return *flight; }
    match command {
        Command::ToggleActions => Flight { actions: crate::actions::State { open: !flight.actions.open, ..flight.actions }, ..*flight },
        Command::RecenterLook => { let mut f = *flight; f.look.recenter(f.camera); f },
        Command::LevelTrim => {
            let mut next = *flight;
            if let Some(trim) = crate::level_trim::tab(ac, earth, &flight.state, flight.controls) {
                next.controls.trim = trim;
            }
            next
        }
        Command::StartOnRunway => Flight {
            camera: flight.camera,
            look: flight.look,
            utc: flight.utc,
            weather: flight.weather,
            loads: flight.loads,
            lights: flight.lights,
            ..Flight::on_runway(ac, earth, site)
        },
        Command::StartInAir => Flight {
            camera: flight.camera,
            look: flight.look,
            utc: flight.utc,
            weather: flight.weather,
            loads: flight.loads,
            lights: flight.lights,
            ..Flight::in_air(ac, earth, site)
        },
        Command::ToggleCamera => Flight {
            observer: None,
            camera: match flight.camera {
                Camera::Chase => Camera::Cockpit,
                Camera::Cockpit => Camera::Observer,
                Camera::Observer => Camera::Chase,
            },
            ..*flight
        },
        Command::TogglePause => {
            let mut next = *flight;
            next.paused = !flight.paused;
            next.reset_menu_input();
            next
        },
        // The help panel, the menus and the gamepad setup belong to the page.
        Command::ToggleHelp | Command::SetUpPad | Command::ToggleSound | Command::Menu(_) => *flight,
        Command::FlapsDown => with_flap_lever(flight, 1.0),
        Command::FlapsUp => with_flap_lever(flight, -1.0),
        Command::ToggleFuel => Flight {
            controls: Controls { cutoff: !flight.controls.cutoff, ..flight.controls },
            ..*flight
        },
        Command::ToggleGear if ac.gear_time.is_none() => *flight,
        Command::ToggleGear => Flight {
            controls: Controls { gear: if flight.controls.gear > 0.5 { 0.0 } else { 1.0 }, ..flight.controls },
            ..*flight
        },
        Command::ToggleAirbrake if ac.airbrake_time.is_none() => *flight,
        Command::ToggleAirbrake => Flight {
            controls: Controls { airbrake: if flight.controls.airbrake > 0.5 { 0.0 } else { 1.0 }, ..flight.controls },
            ..*flight
        },
        Command::ToggleExteriorLights => Flight { lights: Switches { exterior: !flight.lights.exterior, ..flight.lights }, ..*flight },
        Command::ToggleLandingLights => Flight { lights: Switches { landing: !flight.lights.landing, ..flight.lights }, ..*flight },
    }
}

/// The speed a start in the air flies at, m/s.
fn approach_speed(ac: &Aircraft) -> f64 {
    let weight = ac.mass * 9.806_65;
    let lift = 0.5 * sim::atmosphere::SEA_LEVEL_DENSITY * ac.wing_area * 0.9;
    (weight / lift).sqrt().max(46.0)
}

/// The flap lever moves a notch at a time.
pub const FLAP_NOTCHES: f64 = 3.0;

fn with_flap_lever(flight: &Flight, notches: f64) -> Flight {
    let lever = ((flight.controls.flaps * FLAP_NOTCHES).round() + notches).clamp(0.0, FLAP_NOTCHES);
    Flight {
        controls: Controls { flaps: lever / FLAP_NOTCHES, ..flight.controls },
        ..*flight
    }
}

/// Shortest signed angle from `from` to `to`.
fn angle_between(from: f64, to: f64) -> f64 {
    (to - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// Advances the session by one rendered frame of `dt` seconds.
pub fn tick(ac: &Aircraft, earth: &Earth, flight: &Flight, inputs: &Inputs, dt: f64) -> Flight {
    if flight.paused {
        return Flight { actions: crate::actions::State { open: false, ..flight.actions }, captured: crate::actions::CAPTURE, throttle_gesture: Default::default(), ..*flight };
    }
    let mut prepared = *flight;
    if prepared.camera == Camera::Observer {
        prepared.observer = Some(Observer::advance(earth, &prepared));
    }
    let flight = &prepared;
    if flight.carried {
        let mut next = carry(ac, earth, flight, dt);
        next.look.advance(next.camera, inputs.pad, dt);
        return next;
    }
    let mut next = *flight;
    let filtered = crate::actions::input(ac, &mut next, inputs);
    let inputs = &Inputs::new(inputs.keys, &filtered);
    next.look.advance(next.camera, inputs.pad, dt);
    let mut controls = input::controls(&next.controls, inputs, dt);
    controls.throttle = next.throttle_gesture.advance(controls.throttle, inputs.pad, inputs.pad_before, dt);
    // The parking brake holds until the pilot opens the throttle or
    // touches the brakes, and is then off.
    let parking_brake = flight.parking_brake && controls.throttle <= 0.0 && controls.brake <= 0.0;
    let controls = Controls { brake: if parking_brake { 1.0 } else { controls.brake }, ..controls };
    let time = flight.leftover + dt;
    let steps = (time / DT).floor();
    let state = (0..steps as usize)
        .fold(flight.state, |s, _| step(ac, earth, &s, &controls, DT));

    let telemetry = sim::telemetry(ac, earth, &state);
    let heading = telemetry.heading;
    let follow = 1.0 - (-3.0 * dt).exp();
    // What turns for show: the wheels with the ground. The propeller
    // turns in the simulation (`State::propeller_angle`).
    let simulated = steps * DT;
    let rolling = if telemetry.on_ground { (state.att.conjugate() * state.vel).x } else { 0.0 };
    Flight {
        state,
        controls,
        rolled: flight.rolled + rolling * simulated,
        chase_heading: flight.chase_heading
            + follow * angle_between(flight.chase_heading, heading),
        leftover: time - steps * DT,
        utc: flight.utc + simulated,
        parking_brake,
        ..next
    }
}

/// Carries the aircraft `dt` seconds on, for a flight that is `carried`
/// rather than flown: a camera on rails, for looking at how the picture
/// holds up in motion (the gallery's clips).
///
/// It goes where the level part of its velocity points, at that speed,
/// and nothing else about it changes: in the air it keeps its height
/// above the ellipsoid and its attitude in the local axes, whatever
/// that attitude is, so a scene that looks down goes on looking down; on
/// the ground it stands on its wheels wherever it has got to
/// (`State::parked`), its wheels turning. No force acts on it and the
/// controls are not read, so where it is after n calls depends on the
/// start, n and `dt` alone. The time runs and the propeller turns, at a
/// speed that grows by `spool` e-folds a second (or falls): for a clip of
/// a propeller spooling up or down, each tenfold of speed taking as long.
pub fn carry(ac: &Aircraft, earth: &Earth, flight: &Flight, dt: f64) -> Flight {
    let state = &flight.state;
    let here = sim::geodesy::local(state.pos);
    let from_local = here.frame.conjugate();
    // Turned about the local vertical, down in north, east and down:
    // its way, and its attitude with it.
    let yaw = glam::DQuat::from_rotation_z(flight.turn * dt);
    let velocity = yaw * (from_local * state.vel);
    let level = glam::DVec3::new(velocity.x, velocity.y, 0.0);
    let there = sim::geodesy::Geodetic {
        height: here.geodetic.height,
        ..here.offset(level * dt)
    };
    let frame = sim::geodesy::ned_frame(there.lat, there.lon);
    let airborne = sim::State {
        pos: sim::geodesy::to_ecef(there),
        att: frame * (yaw * (from_local * state.att)),
        vel: frame * level,
        time: state.time + dt,
        engine_speed: state.engine_speed * (flight.spool * dt).exp(),
        propeller_angle: (state.propeller_angle + state.propeller_speed() * dt).rem_euclid(TAU),
        ..*state
    };
    let on_ground = sim::telemetry(ac, earth, state).on_ground;
    let state = if on_ground && level.length() > 0.0 {
        let standing = State::parked(ac, earth, there.lat, there.lon, level.y.atan2(level.x));
        sim::State { pos: standing.pos, att: standing.att, ..airborne }
    } else {
        airborne
    };
    Flight {
        state,
        rolled: flight.rolled + if on_ground { level.length() * dt } else { 0.0 },
        utc: flight.utc + dt,
        ..*flight
    }
}
