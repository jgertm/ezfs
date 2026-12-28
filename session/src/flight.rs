//! The whole state of a session, and how it advances. Plain data, so a
//! snapshot of `Flight` survives a page reload.

use std::f64::consts::TAU;

use glam::{DMat3, DQuat, DVec3};
use input::{Command, Inputs};
use serde::{Deserialize, Serialize};
use sim::atmosphere::Weather;
use sim::loading::Loads;
use sim::{Aircraft, Controls, DT, Earth, Geodetic, State, step};

use flightpath::Path;

use crate::airport::Site;
use crate::level_trim::Outcome;
use crate::observer::Observer;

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
    /// The guns' trigger is held (`input::trigger`).
    #[serde(skip)]
    pub trigger: bool,
    /// It does nothing until it is let go: it was held as the flight came
    /// from another program (native/swap/README.md).
    #[serde(default)]
    pub trigger_safe: bool,
    #[serde(skip)]
    pub throttle_gesture: input::throttle::Throttle,
    /// The keys and buttons of a helicopter's collective, and its cyclic
    /// while the stick goes back to its rest (`rotorcraft`).
    #[serde(skip)]
    pub collective: input::throttle::Collective,
    #[serde(skip)]
    pub rests: crate::rotorcraft::Rests,
    /// The throttle lever, if a device has one (`input::lever`).
    #[serde(skip)]
    pub lever: input::lever::Lever,
    /// How long each trim's input has been held (`input::trim`).
    #[serde(skip)]
    pub trim_holds: input::trim::Holds,
    #[serde(default)]
    pub hand: crate::stops::Hand,
    /// A trim for level flight being solved, a speed a frame
    /// (`level_trim::Solve`).
    #[serde(skip)]
    pub leveling: Option<crate::level_trim::Solve>,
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
    /// How fast a carried flight pitches up and banks right, rad/s,
    /// about its own y and x axes: see `carry`.
    #[serde(default)]
    pub sway: [f64; 2],
    /// How fast a carried flight's propeller speeds up, as e-folds of
    /// its speed a second, or slows down: see `carry`.
    #[serde(default)]
    pub spool: f64,
    /// How fast the pitch trim moves at this speed, over its rate in slow
    /// flight (`sim::controls::Channel::trim_rate`), as of the last frame.
    #[serde(default = "full_rate")]
    pub trim_rate: f64,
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
    /// The autopilot (`autopilot`).
    #[serde(default)]
    pub autopilot: crate::autopilot::Autopilot,
    /// What it remembers for the cause of a crash.
    #[serde(default)]
    pub past: crate::cause::Past,
    /// Its crash, as it is shown (`ending::after`).
    #[serde(default)]
    pub wreck: Option<crate::ending::Wreck>,
    /// The pilot's eyes under load (`eyes`).
    #[serde(default)]
    pub eyes: crate::eyes::Eyes,
    /// Whether the button that closes the throttle has been let go on the
    /// ground at idle: its next press pulls the reverse levers (`reverse`).
    #[serde(default)]
    pub idle_released: bool,
    /// The autothrottle (`autothrottle`).
    #[serde(default)]
    pub autothrottle: crate::autothrottle::Autothrottle,
    /// The automatic rudder (`auto_rudder`).
    #[serde(default)]
    pub auto_rudder: crate::auto_rudder::AutoRudder,
    /// The FMS, while there is a path to fly (`fms`).
    #[serde(default)]
    pub fms: crate::fms::Fms,
    /// Which of `actions::MAP_RANGES` the cockpit's map has.
    #[serde(default = "map_range")]
    pub map_range: u8,
}

fn map_range() -> u8 {
    crate::actions::MAP_RANGE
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
    shut: [false; sim::jet::MAX_JETS],
    gear: 0.0,
    airbrake: 0.0,
    spoilers_armed: false,
    autobrake: 0,
    reverse: 0.0,
    roll_trim: 0.0,
    yaw_trim: 0.0,
    damper_off: false,
    governor_off: false,
    grip: None,
    by_position: false,
};

/// `PARKED`, with the flaps and the trims set for a take-off.
fn ready(ac: &Aircraft) -> Controls {
    let trims = &ac.takeoff_trim;
    Controls { flaps: ac.takeoff_flaps, trim: trims.pitch, roll_trim: trims.roll.unwrap_or(0.0), yaw_trim: trims.yaw.unwrap_or(0.0), ..PARKED }
}

impl Flight {
    /// Lined up at the start of the runway, at rest on its parking
    /// brake.
    pub fn on_runway(ac: &Aircraft, earth: &Earth, site: &Site) -> Flight {
        let start = site.start();
        Flight::parked(ac, earth, start.lat, start.lon, site.heading)
    }

    /// At rest on its parking brake at a place (radians) and a heading.
    /// The earth must have the place's terrain and geoid.
    pub fn parked(ac: &Aircraft, earth: &Earth, lat: f64, lon: f64, heading: f64) -> Flight {
        Flight { state: State::at_rest(ac, earth, lat, lon, heading, &ready(ac)), ..Flight::standing(ac, earth, lat, lon, heading) }
    }

    /// As `parked`, but as on level ground, its rest not solved. Its flaps
    /// and its trims are set for a take-off.
    pub fn standing(ac: &Aircraft, earth: &Earth, lat: f64, lon: f64, heading: f64) -> Flight {
        Flight {
            state: State { flap: ac.takeoff_flaps, ..State::parked(ac, earth, lat, lon, heading) },
            controls: Controls { brake: 0.0, ..ready(ac) },
            camera: Camera::Chase,
            look: Default::default(), actions: Default::default(), captured: 0, trigger: false, trigger_safe: false,
            throttle_gesture: Default::default(),
            collective: Default::default(),
            rests: Default::default(),
            lever: Default::default(),
            trim_holds: Default::default(),
            hand: Default::default(),
            leveling: None,
            paused: false,
            chase_heading: heading,
            observer: None,
            leftover: 0.0,
            rolled: 0.0,
            utc: 0.0,
            weather: Weather::STANDARD,
            loads: None,
            carried: false,
            turn: 0.0,
            sway: [0.0; 2],
            spool: 0.0,
            trim_rate: 1.0,
            parking_brake: true,
            lights: Switches::default(),
            autopilot: Default::default(),
            autothrottle: Default::default(),
            auto_rudder: Default::default(),
            past: Default::default(),
            eyes: Default::default(),
            wreck: None,
            idle_released: false,
            fms: Default::default(),
            map_range: map_range(),
        }
    }

    /// Whether a command from a pad's button is held back: the button is
    /// still captured from a menu or the Aircraft Actions list
    /// (`actions::CAPTURE`) and has not been let go since. Only the pads'
    /// commands: a key's command is the key's, whatever a pad's button
    /// is doing, and the capture is cleared only as the flight is flown,
    /// which a pause or terrain still arriving holds (`tick`).
    pub fn captures(&self, command: Command, pad: Option<&input::Pad>) -> bool {
        let captured = |f: &input::Function| input::function::MENU.iter().position(|m| m == f).is_some_and(|i| self.captured & (1 << i) != 0);
        pad.is_some_and(|pad| {
            let gives = |c: &&&input::device::Control| c.does.iter().any(|f| f.command() == Some(command));
            pad.own.buttons().iter().find(gives).is_some_and(|c| c.does.iter().any(captured))
        })
    }

    /// Require fresh flight input after a pause or a menu transition.
    pub fn reset_menu_input(&mut self) {
        self.actions.open = false;
        self.actions.press = Default::default();
        self.captured = crate::actions::CAPTURE;
        self.throttle_gesture = Default::default();
    }

    /// The flight as another program takes it up: what the pilot holds down
    /// does nothing until it is let go.
    pub fn taken_up(self) -> Flight {
        Flight { captured: crate::actions::CAPTURE, trigger_safe: true, trigger: false, ..self }
    }

    /// On final for the runway: 5 km out on its centreline, 300 m above
    /// the runway or higher where the ground on the way is, at
    /// `approach_speed`, tracking the runway with its nose into the wind, in
    /// level flight at the power of that speed.
    pub fn in_air(ac: &Aircraft, earth: &Earth, site: &Site) -> Flight {
        begin(ac, earth, site, Runway::Final).solved(ac, earth)
    }

    /// As `in_air`, the power and the trims not yet those of level flight: to
    /// solve them at once takes the time of several frames (`level_trim`).
    fn in_air_untrimmed(ac: &Aircraft, earth: &Earth, site: &Site) -> Flight {
        let ground = |at: Geodetic| (earth.ground)(at.lat, at.lon);
        let threshold = site.on_centreline(-site.length / 2.0);
        let highest = final_approach(site).map(ground).fold(f64::NEG_INFINITY, f64::max);
        let start = Geodetic {
            height: (ground(threshold) + 300.0).max(highest + CLEAR_ON_FINAL),
            ..site.on_centreline(-FINAL - site.length / 2.0)
        };
        let controls = Controls { throttle: 0.5, ..Controls::default() };
        let speed = true_airspeed(earth, start, approach_speed(ac));
        let controls = if ac.helicopter.is_some() { ready(ac) } else { controls };
        let controls = Controls { brake: 0.0, ..controls };
        // Into the wind by as much as the wind across the runway asks.
        let wind = earth.steady(sim::geodesy::to_ecef(start)).weather.wind;
        let across = wind.y * site.heading.cos() - wind.x * site.heading.sin();
        let heading = site.heading - (across / speed).clamp(-1.0, 1.0).asin();
        Flight {
            state: in_the_wind(earth, State::at(start, heading, speed).airborne(ac, &controls)),
            controls,
            parking_brake: false,
            ..Flight::standing(ac, earth, start.lat, start.lon, site.heading)
        }
    }
}

/// How far from the runway's end a start on final is, m.
const FINAL: f64 = 5000.0;

/// How far above the highest ground on the way to the runway a start on
/// final is, m, at the least.
const CLEAR_ON_FINAL: f64 = 150.0;

/// The way of a start on final to the runway's end, a point each 250 m:
/// where the ground must be known before the start is made.
pub fn final_approach(site: &Site) -> impl Iterator<Item = Geodetic> {
    let (site, points) = (*site, (FINAL / 250.0) as usize);
    (0..=points).map(move |n| site.on_centreline(-250.0 * n as f64 - site.length / 2.0))
}

/// An equivalent airspeed at a place as the true one there, m/s.
pub(crate) fn true_airspeed(earth: &Earth, at: Geodetic, equivalent: f64) -> f64 {
    let density = earth.weather.air(earth.altitude(at.lat, at.lon, at.height)).density;
    equivalent * (sim::atmosphere::SEA_LEVEL_DENSITY / density).sqrt()
}

/// `state`, made in still air, in air that moves with the mean wind where
/// it is.
pub(crate) fn in_the_wind(earth: &Earth, state: State) -> State {
    State { vel: state.vel + earth.wind(state.pos), ..state }
}

/// Where a start at a runway is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runway {
    /// Lined up on it (`Flight::on_runway`).
    LinedUp,
    /// On final for it (`Flight::in_air`).
    Final,
}

/// A start being made: plain data, so that a page can solve a part of it
/// in each frame (`advance`). To solve it at once takes the time of
/// several frames.
#[derive(Clone, Copy, Debug)]
pub struct Beginning {
    /// The flight with nothing solved: lined up as on level ground, or in
    /// the air out of trim.
    pub flight: Flight,
    left: Left,
}

/// What a start at the power or the trims of its speed keeps as it was put.
/// With the wings level a propeller aircraft flies in a slip of some degrees.
#[derive(Clone, Copy, Debug)]
enum Keeps {
    /// Its nose, on its heading.
    Nose,
    /// Its way through the air.
    Way,
}

/// What of a start is still solved.
#[derive(Clone, Copy, Debug)]
enum Left {
    Nothing,
    Rest(sim::state::Rest),
    Trim(crate::level_trim::Solve),
    /// The trim, then the balance of the flight trimmed.
    TrimThenBalance(crate::level_trim::Solve),
    Balance(Balance),
    /// The power and the trims of the speed; without any, the balance.
    Power(crate::level_trim::Power, Keeps),
    /// A helicopter's level flight.
    Steady(sim::steady::Search),
}

/// A start at a runway, nothing solved yet.
pub fn begin(ac: &Aircraft, earth: &Earth, site: &Site, runway: Runway) -> Beginning {
    match runway {
        Runway::LinedUp => {
            let start = site.start();
            begin_at_rest(ac, earth, start.lat, start.lon, site.heading)
        }
        Runway::Final => {
            // Its way is the runway's, and its nose off that by the slip.
            match begin_level(ac, earth, Flight::in_air_untrimmed(ac, earth, site)) {
                Beginning { flight, left: Left::Power(solve, _) } => Beginning { flight, left: Left::Power(solve, Keeps::Way) },
                helicopter => helicopter,
            }
        }
    }
}

/// A start on the parking brake at a place, rad, and a heading, its rest on
/// its wheels not solved yet.
pub fn begin_at_rest(ac: &Aircraft, earth: &Earth, lat: f64, lon: f64, heading: f64) -> Beginning {
    Beginning {
        flight: Flight::standing(ac, earth, lat, lon, heading),
        left: Left::Rest(sim::state::Rest::start(ac, earth, lat, lon, heading, &ready(ac))),
    }
}

/// A start as `flight`, in the air, its attitude, its way and its power as they
/// are put, as an address has them, with the trims for level flight at about
/// its speed: the trims not solved yet.
pub fn begin_as_put(ac: &Aircraft, earth: &Earth, flight: Flight) -> Beginning {
    if ac.helicopter.is_some() {
        return begin_steady(flight);
    }
    Beginning { flight, left: Left::Trim(crate::level_trim::start(ac, earth, &flight.state, flight.controls)) }
}

/// A start in the air at a place, nothing solved yet: level, at a true
/// airspeed, m/s, its gear up and its throttle well open, as a round of Air
/// Combat starts. Its trims hold that speed: with power to spare it climbs.
pub fn begin_aloft(ac: &Aircraft, earth: &Earth, at: Geodetic, heading: f64, speed: f64) -> Beginning {
    let gear = if ac.gear_time.is_some() { 1.0 } else { 0.0 };
    let controls = Controls { throttle: 0.85, gear, ..Controls::default() };
    let state = in_the_wind(earth, State::at(at, heading, speed).airborne(ac, &controls));
    let flight = Flight { state, controls, parking_brake: false, ..Flight::standing(ac, earth, at.lat, at.lon, heading) };
    if ac.helicopter.is_some() {
        return begin_steady(flight);
    }
    Beginning { flight, left: Left::Power(crate::level_trim::trims(ac, earth, &state, controls), Keeps::Nose) }
}

/// A start as `flight`, in the air in the wind there, with the power that
/// holds its speed in level flight, as far as its engines give it, and its
/// trims where they hold it so: nothing solved yet.
pub fn begin_level(ac: &Aircraft, earth: &Earth, flight: Flight) -> Beginning {
    if ac.helicopter.is_some() {
        return begin_steady(flight);
    }
    Beginning { flight, left: Left::Power(crate::level_trim::power(ac, earth, &flight.state, flight.controls), Keeps::Nose) }
}

/// A start as `flight`, a helicopter's level flight at its speed over the
/// earth, nothing solved yet. Without power it autorotates.
fn begin_steady(flight: Flight) -> Beginning {
    let s = &flight.state;
    let local = sim::geodesy::local(s.pos);
    let over = local.frame.conjugate() * s.vel;
    let (sin, cos) = crate::autopilot::heading(s).sin_cos();
    let speed = [over.x * cos + over.y * sin, over.y * cos - over.x * sin];
    let hold = if flight.controls.cutoff { sim::steady::Hold::Collective(0.05) } else { sim::steady::Hold::Climb(0.0) };
    Beginning { flight, left: Left::Steady(sim::steady::Search::start(s, &flight.controls, speed, hold)) }
}

/// A start in the air on a path at `utc`, nothing solved yet: flying as the
/// path does there, the FMS engaged. None where the path is on the ground
/// then, or over, and for an aircraft without an autopilot. The clock of the
/// flight is set to `utc`.
pub fn begin_on(ac: &Aircraft, earth: &Earth, path: &Path, utc: f64) -> Option<Beginning> {
    if !crate::autopilot::fitted(ac) {
        return None;
    }
    let (state, controls, stall) = crate::fms::start(ac, earth, path, utc)?;
    let g = sim::geodesy::local(state.pos).geodetic;
    let heading = crate::autopilot::heading(&state);
    let autothrottle = crate::autothrottle::Autothrottle { stall, ..Default::default() };
    let flight = Flight { state, controls, utc, autothrottle, parking_brake: false, ..Flight::standing(ac, earth, g.lat, g.lon, heading) };
    let (fms, autopilot, autothrottle) = crate::fms::engage(ac, earth, path, utc, &state, &controls, &flight.autopilot, &autothrottle, true)?;
    let flight = Flight { fms, autopilot, autothrottle, ..flight };
    Some(Beginning { flight, left: Left::TrimThenBalance(crate::level_trim::start(ac, earth, &state, controls)) })
}

impl Beginning {
    /// A start as `flight`, with nothing to solve.
    pub fn made(flight: Flight) -> Beginning {
        Beginning { flight, left: Left::Nothing }
    }

    /// The flight, solved at once.
    pub fn solved(mut self, ac: &Aircraft, earth: &Earth) -> Flight {
        loop {
            if let Some(flight) = self.outcome() {
                return flight;
            }
            self = self.advance(ac, earth);
        }
    }

    /// The start one part further on.
    pub fn advance(self, ac: &Aircraft, earth: &Earth) -> Beginning {
        let left = match self.left {
            Left::Nothing => Left::Nothing,
            Left::Rest(rest) => Left::Rest(rest.advance(ac, earth)),
            Left::Trim(solve) => Left::Trim(crate::level_trim::advance(ac, earth, &solve)),
            Left::TrimThenBalance(solve) => {
                let solve = crate::level_trim::advance(ac, earth, &solve);
                match solve.outcome() {
                    Some(level) => Left::Balance(Balance::start(trimmed(self.flight, level))),
                    None => Left::TrimThenBalance(solve),
                }
            }
            Left::Balance(balance) => Left::Balance(balance.advance(ac, earth)),
            Left::Steady(search) => Left::Steady(search.advance(ac, earth)),
            Left::Power(solve, keeps) => {
                let solve = solve.advance(ac, earth);
                let Some(found) = solve.outcome() else { return Beginning { left: Left::Power(solve, keeps), ..self } };
                let Some((throttle, level, flown)) = found else {
                    return Beginning { left: Left::Balance(Balance::start(self.flight)), ..self };
                };
                let controls = Controls { throttle, ..level.set(self.flight.controls) };
                let down = sim::geodesy::local(flown.pos).frame * DVec3::Z;
                let turn = match keeps {
                    Keeps::Nose => DQuat::from_axis_angle(down, level.beta),
                    Keeps::Way => DQuat::IDENTITY,
                };
                let wind = earth.wind(flown.pos);
                let state = State { vel: turn * (self.flight.state.vel - wind) + wind, att: turn * flown.att, ..flown };
                // The trims found are the autopilot's to hold.
                let autopilot = self.flight.autopilot.over(&controls);
                return Beginning::made(Flight { state, controls, autopilot, ..self.flight });
            }
        };
        Beginning { left, ..self }
    }

    /// The flight, once it is solved.
    pub fn outcome(&self) -> Option<Flight> {
        let flight = self.flight;
        match self.left {
            Left::Nothing => Some(flight),
            Left::Rest(rest) => rest.outcome().map(|state| Flight { state, ..flight }),
            Left::Trim(solve) => solve.outcome().map(|level| trimmed(flight, level)),
            Left::TrimThenBalance(_) | Left::Power(..) => None,
            Left::Steady(search) => search.outcome().map(|found| crate::rotorcraft::settled(flight, found)),
            // The trims found are the autopilot's to hold.
            Left::Balance(balance) => balance.solved.map(|f| Flight { autopilot: f.autopilot.over(&f.controls), ..f }),
        }
    }
}

/// `flight` with the trims of the level flight found for it, if there is one.
fn trimmed(flight: Flight, level: Option<crate::level_trim::Level>) -> Flight {
    let controls = level.map_or(flight.controls, |level| level.set(flight.controls));
    Flight { controls, ..flight }
}

/// The start `made` with what a start keeps of the flight before. It keeps the
/// view, but not the ground observer's: from there nobody can fly a take-off.
pub fn started_again(before: &Flight, made: Flight) -> Flight {
    let camera = before.wreck.map_or(before.camera, |wreck| wreck.camera);
    Flight {
        camera: if camera == Camera::Observer { Camera::Chase } else { camera },
        look: before.look,
        utc: before.utc,
        weather: before.weather,
        loads: before.loads,
        lights: before.lights,
        auto_rudder: before.auto_rudder.off(),
        ..made
    }
}

/// A start in the air being brought to the angle of attack that carries the
/// weight, with the aileron's and the rudder's trims against the propeller,
/// its blades where they hold the governor's speed, wings level: Newton's
/// method on the accelerations up, in roll and in yaw, a step at a time,
/// the aerodynamic states run to their steady values, as `level_trim` does.
#[derive(Clone, Copy, Debug)]
struct Balance {
    /// The flight in trim, not balanced.
    from: Flight,
    /// The roll trim, the yaw trim, and the turn nose up, rad, so far.
    x: DVec3,
    steps: u32,
    /// The flight balanced, once `NEWTON` steps are made.
    solved: Option<Flight>,
}

/// The steps of Newton's method a balance takes.
const NEWTON: u32 = 4;

impl Balance {
    fn start(from: Flight) -> Balance {
        Balance { from, x: DVec3::ZERO, steps: 0, solved: None }
    }

    /// One step further on.
    fn advance(self, ac: &Aircraft, earth: &Earth) -> Balance {
        let at = |x| balance_at(ac, earth, &self.from, x);
        if self.steps == NEWTON {
            return Balance { solved: Some(at(self.x).0), ..self };
        }
        let steps = self.steps + 1;
        let off = at(self.x).1;
        let slope = [DVec3::X * 0.05, DVec3::Y * 0.05, DVec3::Z * 0.005].map(|d| (at(self.x + d).1 - off) / d.length());
        let slopes = DMat3::from_cols(slope[0], slope[1], slope[2]);
        if slopes.determinant().abs() < 1e-9 {
            return Balance { steps, ..self };
        }
        let x = (self.x - slopes.inverse() * off).clamp(DVec3::new(-1.0, -1.0, -0.1), DVec3::new(1.0, 1.0, 0.2));
        Balance { x, steps, ..self }
    }
}

/// `from` with the trims and the turn `x` (`Balance::x`), and its
/// accelerations in roll, in yaw and up.
fn balance_at(ac: &Aircraft, earth: &Earth, from: &Flight, x: DVec3) -> (Flight, DVec3) {
    let earth = &earth.steady(from.state.pos);
    let c = Controls { roll_trim: x.x, yaw_trim: x.y, ..from.controls };
    let s = State { att: from.state.att * DQuat::from_rotation_y(x.z), ..from.state };
    let s = (0..12).fold(s, |s, _| {
        let r = sim::rates(ac, earth, &s, &c);
        // A governor's blades, by the same method, a round at a time.
        const TURN: f64 = 0.002;
        let turned = |by: f64| State { blade_pitch: s.blade_pitch + by, ..s };
        let slope = (sim::rates(ac, earth, &turned(TURN), &c).shaft_acceleration - r.shaft_acceleration) / TURN;
        let by = if ac.rotor.governor.is_some() && slope < 0.0 { (-r.shaft_acceleration / slope).clamp(-0.1, 0.1) } else { 0.0 };
        sim::dynamics::relaxed(ac, &turned(by), &r.evaluation, 1.0)
    });
    let r = sim::rates(ac, earth, &s, &c);
    let up = from.state.pos.normalize();
    (Flight { state: s, controls: c, ..*from }, DVec3::new(r.angular_acceleration.x, r.angular_acceleration.z, r.acceleration.dot(up)))
}

pub fn apply(
    ac: &Aircraft,
    earth: &Earth,
    site: &Site,
    flight: &Flight,
    command: Command,
) -> Flight {
    if flight.paused && matches!(command, Command::ToggleActions | Command::RecenterLook) { return *flight; }
    // D-pad flap presses and R3 belong to the live list while it captures input.
    if flight.actions.open && matches!(command, Command::FlapsDown | Command::FlapsUp | Command::RecenterLook) { return *flight; }
    match command {
        Command::ToggleActions => Flight { actions: crate::actions::State { open: !flight.actions.open, ..flight.actions }, ..*flight },
        Command::RecenterLook => { let mut f = *flight; f.look.recenter(f.camera); f },
        Command::ToggleAutopilot if flight.paused || !crate::autopilot::fitted(ac) => *flight,
        Command::LevelTrim if ac.helicopter.is_some() => crate::rotorcraft::rested(flight),
        Command::ToggleAutopilot => {
            Flight { autopilot: crate::autopilot::toggle(ac, earth, &flight.autopilot, &flight.state, &flight.controls), ..*flight }
        }
        Command::LevelTrim => leveled(ac, earth, flight),
        Command::StartOnRunway => started_again(flight, Flight::on_runway(ac, earth, site)),
        Command::StartInAir => started_again(flight, Flight::in_air(ac, earth, site)),
        Command::ToggleCamera => Flight {
            observer: None,
            // On from the view locked on a target too, which Air Combat
            // puts after the cockpit's.
            look: crate::look::Look { lock: None, cockpit: if flight.look.lock.is_some() { Default::default() } else { flight.look.cockpit }, ..flight.look },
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
        // The help panel, the menus, the gamepad setup and the round of Air
        // Combat belong to the page.
        Command::NextTarget | Command::NewRound | Command::ToggleLockedView | Command::ToggleHelp | Command::SetUpPad | Command::ToggleSound | Command::Menu(_) | Command::ToggleFullscreen => *flight,
        Command::Look { yaw, pitch } => {
            let mut next = *flight;
            next.look.turn(next.camera, yaw, pitch);
            next
        }
        Command::MoveTrim(by) => Flight {
            controls: Controls { trim: (flight.controls.trim + by * flight.trim_rate).clamp(-input::TRIM_RANGE, input::TRIM_RANGE), ..flight.controls },
            ..*flight
        },
        Command::SetThrottle(throttle) => Flight {
            controls: Controls { throttle: throttle.clamp(0.0, 1.0), ..flight.controls },
            ..*flight
        },
        Command::FlapsDown | Command::FlapsUp if ac.helicopter.is_some() => crate::rotorcraft::rolled(flight, command == Command::FlapsUp),
        Command::FlapsDown => with_flap_lever(ac, flight, 1),
        Command::FlapsUp => with_flap_lever(ac, flight, -1),
        Command::ToggleFuel => Flight {
            controls: Controls { cutoff: !flight.controls.cutoff, ..flight.controls },
            ..*flight
        },
        Command::ToggleGear => command_gear(ac, flight, flight.controls.gear <= 0.5),
        Command::SetGear { up } => command_gear(ac, flight, up),
        Command::ToggleAirbrake => command_airbrake(ac, flight, flight.controls.airbrake <= 0.5),
        Command::SetAirbrake { out } => command_airbrake(ac, flight, out),
        Command::ToggleExteriorLights => Flight { lights: Switches { exterior: !flight.lights.exterior, ..flight.lights }, ..*flight },
        Command::ToggleLandingLights => Flight { lights: Switches { landing: !flight.lights.landing, ..flight.lights }, ..*flight },
    }
}

/// How long after a press of level trim the hand does not move the pitch and
/// the roll trim, s: the press of a hat easily touches one of its directions
/// too. One held for longer goes on from there. As long as a tap lasts.
const SLIP: f64 = input::trim::DELAY;

/// How long the trim takes to run to where level trim sends it, s: a hand
/// that still holds the force which the trim takes off has the time to let
/// go. In one frame, the two together would throw the nose up or down.
const RUN: f64 = 1.0;

/// The flight with a trim for level flight asked for, which is solved over
/// the frames that follow, in `fly`. The autopilot, if it is on, has the trim.
fn leveled(ac: &Aircraft, earth: &Earth, flight: &Flight) -> Flight {
    let mut next = *flight;
    (next.actions.level, next.actions.running) = (None, None);
    if flight.autopilot.engaged {
        next.actions.level = Some(Outcome::Unable);
        return next;
    }
    // The step of a direction that the press touched on its way.
    let roll = flight.trim_holds.roll;
    if roll.seconds < SLIP && crate::actions::has(ac, crate::actions::Action::RollTrim) {
        next.controls.roll_trim -= f64::from(roll.direction) * input::trim::STEP;
    }
    next.actions.slip = SLIP;
    next.leveling = Some(crate::level_trim::start(ac, earth, &next.state, next.controls));
    next
}

/// The gear lever put up or down, on an aircraft that has one.
fn command_gear(ac: &Aircraft, flight: &Flight, up: bool) -> Flight {
    let gear = if ac.gear_time.is_none() { flight.controls.gear } else { up as u8 as f64 };
    Flight { controls: Controls { gear, ..flight.controls }, ..*flight }
}

/// The airbrake switch put out or in, on an aircraft that has one.
fn command_airbrake(ac: &Aircraft, flight: &Flight, out: bool) -> Flight {
    let airbrake = if ac.airbrake_time.is_none() { flight.controls.airbrake } else { out as u8 as f64 };
    Flight { controls: Controls { airbrake, ..flight.controls }, ..*flight }
}

/// The equivalent airspeed a start in the air flies at, m/s: 90 kt or,
/// for a wing too heavily loaded for that, where it flies at a lift
/// coefficient of 0.9, and never less than 1.2 times the stall with the
/// flaps up. For the T-38A at 10,000 lb that is the 163 KIAS of its final
/// approach (`speeds.approach`) and the 15 kt that no flaps add.
///
/// A helicopter approaches at six tenths of the speed that it must not
/// exceed: 60 kt for the R22 (its handbook, 4-1).
pub fn approach_speed(ac: &Aircraft) -> f64 {
    if ac.helicopter.is_some() {
        return 0.6 * never_exceed(ac);
    }
    lifts(ac, 0.9).max(46.0).max(1.2 * stall_speed(ac))
}

/// The equivalent airspeed at which the aircraft stalls in level flight with
/// its flaps up, m/s. A helicopter has none: a quarter of the speed that it
/// must not exceed stands for it, about that at which it leaves its own wake.
pub fn stall_speed(ac: &Aircraft) -> f64 {
    if ac.helicopter.is_some() {
        return 0.25 * never_exceed(ac);
    }
    lifts(ac, crate::stall::greatest_lift(ac, 0.0))
}

fn never_exceed(ac: &Aircraft) -> f64 {
    ac.structure.as_ref().map_or(50.0, |s| s.never_exceed)
}

/// The equivalent airspeed at which a lift coefficient carries the weight, m/s.
fn lifts(ac: &Aircraft, lift: f64) -> f64 {
    (ac.mass * sim::atmosphere::G0 / (0.5 * sim::atmosphere::SEA_LEVEL_DENSITY * ac.wing_area * lift)).sqrt()
}

/// The flap lever moves a detent at a time.
fn with_flap_lever(ac: &Aircraft, flight: &Flight, notches: i32) -> Flight {
    let flaps = crate::actions::flap_lever(ac, flight.controls.flaps, notches);
    Flight { controls: Controls { flaps, ..flight.controls }, ..*flight }
}

/// How fast a held button moves the reverse levers, 1/s.
const REVERSE_RATE: f64 = 1.0;

/// The throttle and the reverse levers after `dt`, and whether the throttle's
/// button has been let go at idle. On the ground, a new press of the button
/// that closes the throttle pulls the reverse levers. The one that opens it
/// stows them first. `asked` is the button, -1 to 1.
fn reverse(ac: &Aircraft, earth: &Earth, flight: &Flight, c: Controls, asked: f64, dt: f64) -> (Controls, bool) {
    let idle = c.throttle <= 0.0 || c.reverse > 0.0;
    let lands = || sim::ground::contact_depths(ac, earth, &flight.state).iter().any(|&d| d > 0.0);
    if !idle || !crate::actions::has(ac, crate::actions::Action::Reverse) || !lands() {
        return (Controls { reverse: 0.0, ..c }, false);
    }
    let released = flight.idle_released || asked >= 0.0;
    let moved = if released { (c.reverse - asked * REVERSE_RATE * dt).clamp(0.0, 1.0) } else { c.reverse };
    let throttle = if c.reverse > 0.0 { 0.0 } else { c.throttle };
    (Controls { reverse: moved, throttle, ..c }, released)
}

/// Shortest signed angle from `from` to `to`.
fn angle_between(from: f64, to: f64) -> f64 {
    (to - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// Advances the session by one rendered frame of `dt` seconds.
pub fn tick(ac: &Aircraft, earth: &Earth, flight: &Flight, inputs: &Inputs, dt: f64) -> Flight {
    tick_along(ac, earth, None, flight, inputs, dt)
}

/// As `tick`, with a path that the FMS can fly.
pub fn tick_along(ac: &Aircraft, earth: &Earth, path: Option<&Path>, flight: &Flight, inputs: &Inputs, dt: f64) -> Flight {
    if flight.paused {
        return Flight { actions: crate::actions::State { open: false, ..flight.actions }, captured: crate::actions::CAPTURE, throttle_gesture: Default::default(), ..*flight };
    }
    let mut next = if flight.carried {
        let mut next = carry(ac, earth, flight, dt);
        next.look.advance(next.camera, inputs, dt);
        next
    } else {
        match flight.wreck {
            Some(wreck) => {
                let shown = fly(ac, earth, path, flight, inputs, dt, wreck.pace());
                let chase_heading = flight.chase_heading + wreck.turns() * dt;
                Flight { chase_heading, wreck: shown.wreck.map(|w| crate::ending::Wreck { since: w.since + dt, ..w }), ..shown }
            }
            None => fly(ac, earth, path, flight, inputs, dt, 1.0),
        }
    };
    if next.camera == Camera::Observer {
        let shot = flight.observer.unwrap_or_else(|| Observer::start(ac, earth, flight));
        next.observer = Some(shot.advance(ac, earth, &next, dt));
    }
    next
}

/// The flight with the FMS flying `path`, if it can: NAV, and `vertical`
/// VNAV too.
fn follow(ac: &Aircraft, earth: &Earth, path: Option<&Path>, flight: Flight, vertical: bool) -> Flight {
    let f = &flight;
    match path.and_then(|path| crate::fms::engage(ac, earth, path, f.utc, &f.state, &f.controls, &f.autopilot, &f.autothrottle, vertical)) {
        Some((fms, autopilot, autothrottle)) => Flight { fms, autopilot, autothrottle, ..flight },
        None => flight,
    }
}

/// The flight with the FMS off, the autopilot and the autothrottle as they
/// are.
pub(crate) fn let_go(flight: Flight) -> Flight {
    let (fms, autopilot, autothrottle) = crate::fms::let_go(&flight.fms, &flight.autopilot, &flight.autothrottle, &flight.state);
    Flight { fms, autopilot, autothrottle, ..flight }
}

fn full_rate() -> f64 {
    1.0
}

/// A frame of `dt` seconds of the player's time, in which the simulation's
/// runs at `pace`.
fn fly(ac: &Aircraft, earth: &Earth, path: Option<&Path>, flight: &Flight, inputs: &Inputs, dt: f64, pace: f64) -> Flight {
    let mut next = *flight;
    let local = sim::geodesy::local(flight.state.pos);
    next.trim_rate = ac.controls.pitch.trim_rate(sim::aero::air_at(ac, earth, &flight.state, &local).qbar);
    // A trim for level flight, a speed further on. Found, it is set,
    // unless the autopilot has taken the trim since.
    if let Some(solve) = flight.leveling.map(|s| crate::level_trim::advance(ac, earth, &s)) {
        next.leveling = Some(solve);
        if let Some(found) = solve.outcome() {
            next.leveling = None;
            if !next.autopilot.engaged {
                next.actions.level = Some(found.as_ref().map_or(Outcome::Unable, Outcome::of));
                next.actions.running = found.map(|level| ([level.tab, level.roll_trim, level.yaw_trim], RUN));
            }
        }
    }
    next.fms.available = path.is_some();
    let filtered = crate::actions::input(ac, &mut next, inputs, dt);
    // Asked for from the Aircraft Actions list: as the command does.
    if std::mem::take(&mut next.actions.asked) {
        next = leveled(ac, earth, &next);
    }
    // Asked for from the long press or the list: as the command does.
    if std::mem::take(&mut next.actions.autopilot) && crate::autopilot::fitted(ac) {
        next.autopilot = crate::autopilot::toggle(ac, earth, &next.autopilot, &next.state, &next.controls);
    }
    if std::mem::take(&mut next.actions.autothrottle) {
        next.autothrottle = match next.autopilot.speed.take().filter(|_| !next.autothrottle.engaged()) {
            Some(speed) => crate::autothrottle::engage(ac, earth, &next.autothrottle, &next.state, &next.controls, speed),
            None => crate::autothrottle::toggle(ac, earth, &next.autothrottle, &next.state, &next.controls),
        };
    }
    if let Some(vertical) = next.actions.follow.take() {
        next = follow(ac, earth, path, next, vertical);
    }
    let throttle_before = next.controls.throttle;
    let inputs = &Inputs::new(inputs.keys, &filtered).at(inputs.duty);
    next.trigger_safe &= input::trigger(inputs);
    next.trigger = input::trigger(inputs) && !next.trigger_safe;
    next.look.advance(next.camera, inputs, dt);
    let (mut controls, trim_holds) = input::controls(&next.controls, &next.trim_holds, inputs, dt);
    // The keys of a trim the aircraft does not have do nothing, not even
    // to the autopilot.
    if !crate::actions::has(ac, crate::actions::Action::RollTrim) {
        controls.roll_trim = next.controls.roll_trim;
    }
    if !crate::actions::has(ac, crate::actions::Action::YawTrim) {
        controls.yaw_trim = next.controls.yaw_trim;
    }
    controls.trim = next.controls.trim + (controls.trim - next.controls.trim) * next.trim_rate;
    if next.leveling.is_some() || next.actions.slip > 0.0 {
        (controls.trim, controls.roll_trim) = (next.controls.trim, next.controls.roll_trim);
        next.actions.slip -= dt;
    }
    // On to where level trim sends them, but for one that the pilot trims by
    // hand, or until the autopilot trims.
    next.actions.running = next.actions.running.filter(|_| !next.autopilot.engaged).and_then(|(mut to, left)| {
        let before = [next.controls.trim, next.controls.roll_trim, next.controls.yaw_trim];
        let trims = [&mut controls.trim, &mut controls.roll_trim, &mut controls.yaw_trim];
        for ((trim, before), to) in trims.into_iter().zip(before).zip(&mut to) {
            if *trim != before {
                *to = *trim;
            }
            *trim += (*to - *trim) * (dt / left).min(1.0);
        }
        (left > dt).then_some((to, left - dt))
    });
    if ac.helicopter.is_some() {
        (next.collective, controls.throttle) = next.collective.advance(next.controls.throttle, input::held(input::function::THROTTLE, inputs), dt);
        (next.rests, controls) = crate::rotorcraft::hands(next.rests, ac, &flight.state, controls);
    } else {
        controls.throttle = next.throttle_gesture.advance(controls.throttle, inputs.pad, inputs.pad_before, dt);
    }
    let lever = inputs.pad.and_then(|pad| Some((pad.own.lever_of, pad.own.lever?)));
    (next.lever, controls.throttle) = input::lever::advance(next.lever, controls.throttle, lever, dt);
    (controls, next.idle_released) = reverse(ac, earth, flight, controls, input::held(input::function::THROTTLE, inputs), dt);
    // The pilot's hands against the autopilot's: a deliberate input
    // disconnects it; the throttle stays the pilot's.
    let (autopilot, controls) = crate::autopilot::hands(&next.autopilot, next.state.time, controls, [input::function::PITCH, input::function::ROLL].map(|pair| input::keys_give(pair, inputs)));
    let autothrottle = crate::autothrottle::hands(&next.autothrottle, next.state.time, throttle_before, controls.throttle);
    // Of the FMS, what the pilot has not taken goes on.
    let (fms, autopilot, autothrottle) = if next.fms.engaged && !autopilot.engaged { crate::fms::let_go(&next.fms, &autopilot, &autothrottle, &next.state) } else { (next.fms, autopilot, autothrottle) };
    let state = State { around: flight.state.around.after(earth, flight.state.time, &sim::geodesy::local(flight.state.pos)), ..flight.state };
    let stop = if input::keys_give(input::function::PITCH, inputs) { crate::stops::Hand::stopped } else { crate::stops::Hand::softened };
    // A helicopter's stick loads no wing.
    let (hand, controls) = if ac.helicopter.is_some() { (next.hand, controls) } else { stop(next.hand, ac, earth, &state, controls, dt) };
    next.hand = hand;
    // The parking brake holds until the pilot opens the throttle or
    // touches the brakes, and is then off.
    let parking_brake = flight.parking_brake && controls.throttle <= 0.0 && controls.brake <= 0.0;
    let controls = Controls { brake: if parking_brake { 1.0 } else { controls.brake }, ..controls };
    let time = flight.leftover + dt * pace;
    let steps = (time / DT).floor();
    // With the autothrottle on, FLC is at its speed.
    let at_its = |by: crate::autopilot::Climb| match (by, autothrottle.speed) {
        (crate::autopilot::Climb::Flc(_), Some(speed)) => crate::autopilot::Climb::Flc(speed),
        _ => by,
    };
    let autopilot = crate::autopilot::Autopilot { changing: autopilot.changing.map(at_its), ..autopilot };
    // One look further for the stall speeds, for what keeps above them.
    let feet = next.auto_rudder;
    let autothrottle = if autopilot.engaged || autothrottle.engaged() || feet.on() && ac.helicopter.is_none() { crate::autothrottle::Autothrottle { stall: autothrottle.stall.advance(ac, flight.state.flap), ..autothrottle } } else { autothrottle };
    let stalls = if feet.on() { autothrottle.stall.speed(ac, sim::mass::properties(ac, &state).mass, state.flap) } else { None };
    let rolls = feet.on() && sim::ground::contact_depths(ac, earth, &state).iter().any(|&d| d > 0.0);
    // The automatics work out what they do before each step: the FMS what
    // the other two are to do.
    let (state, eyes, autopilot, autothrottle, auto_rudder, fms, controls) = (0..steps as usize).fold((state, flight.eyes, autopilot, autothrottle, feet, fms, controls), |(s, eyes, ap, at, feet, fms, c), n| {
        let utc = flight.utc + n as f64 * DT;
        let earth = &Earth { utc: earth.utc.map(|_| utc), ..*earth };
        let (fms, ap, at, c) = match path {
            Some(path) => crate::fms::fly(ac, earth, path, utc, &fms, &ap, &at, &s, &c),
            None => (fms, ap, at, c),
        };
        let (at, throttle) = crate::autothrottle::fly(ac, earth, &at, &s, &c, crate::autopilot::level_change(&ap, &s, earth), DT);
        let c = Controls { throttle, ..c };
        let (ap, flown) = crate::autopilot::fly(ac, earth, &ap, &s, &c, &at, at.engaged() || fms.engaged && fms.vertical, DT);
        let (feet, flown) = if ap.engaged { (feet.off(), flown) } else { feet.fly(ac, earth, &s, flown, stalls, rolls, DT) };
        let s = step(ac, earth, &s, &flown, DT);
        (s, eyes.flown(ac, &s, DT), ap, at, feet, fms, c)
    });
    // The trim it has run the force off into is the aircraft's.
    let controls = if autopilot.engaged { Controls { trim: autopilot.trim, roll_trim: autopilot.roll_trim, yaw_trim: autopilot.yaw_trim, ..controls } } else { controls };

    let telemetry = sim::telemetry(ac, earth, &state);
    let heading = telemetry.heading;
    let follow = 1.0 - (-3.0 * dt).exp();
    // What turns for show: the wheels with the ground. The propeller
    // turns in the simulation (`State::propeller_angle`).
    let simulated = steps * DT;
    let past = flight.past.after(ac, earth, (&flight.state, &state), &controls, &telemetry, simulated);
    let rolling = if telemetry.on_ground { (state.att.conjugate() * state.vel).x } else { 0.0 };
    Flight {
        state,
        eyes,
        controls,
        rolled: flight.rolled + rolling * simulated,
        chase_heading: flight.chase_heading
            + follow * angle_between(flight.chase_heading, heading),
        leftover: time - steps * DT,
        utc: flight.utc + simulated,
        parking_brake,
        trim_holds,
        autopilot,
        autothrottle,
        auto_rudder,
        past,
        fms,
        ..next
    }
}

/// The flight in other weather, at another time: the air about it changes
/// over some seconds (`sim::wind`).
pub fn in_weather(flight: &Flight, weather: Weather, utc: f64) -> Flight {
    if (weather, utc) == (flight.weather, flight.utc) {
        return *flight;
    }
    let around = flight.state.around.changed(&flight.weather, flight.utc - utc, flight.state.time);
    Flight { state: State { around, ..flight.state }, weather, utc, ..*flight }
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
        // Pitched and banked about its own axes, a step at a time.
        att: frame * (yaw * (from_local * state.att)) * glam::DQuat::from_rotation_y(flight.sway[0] * dt) * glam::DQuat::from_rotation_x(flight.sway[1] * dt),
        vel: frame * level,
        time: state.time + dt,
        engine_speed: state.engine_speed * (flight.spool * dt).exp(),
        propeller_angle: (state.propeller_angle + state.propeller_speed() * dt).rem_euclid(TAU),
        rotors: ac.helicopter.as_ref().map_or(state.rotors, |h| h.turned(&state.rotors, dt)),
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
