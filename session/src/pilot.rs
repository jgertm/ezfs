//! A pilot at the keyboard, for flying a session without a browser.
//!
//! Three layers, each a pure function of the one below:
//!
//! - `hands` turns where the pilot wants the controls into the keys held
//!   this frame. A key is all or nothing and the stick follows it at a
//!   limited rate (`input::controls`), so the hands tap: the key is down
//!   while the control is short of where it is wanted.
//! - `fly` runs a flight a frame at a time, as the page does: it looks
//!   at the instruments, asks a manoeuvre where the controls should be,
//!   has the hands hold the keys for that, and advances the session with
//!   `flight::tick`, the page's own step, a fixed `FRAME` at a time.
//! - The manoeuvres, `accelerate`, `rotate` and `climb`, are what a
//!   flight is written in.
//!
//! Everything goes through the key bindings and the page's frame step,
//! so a flight flown here is the flight the page would fly from the same
//! keys. Units are SI: m, m/s, rad.

use std::f64::consts::{PI, TAU};

use glam::DVec3;

use input::device::{At, doing, keyboard};
use input::function::{PITCH, Pair, ROLL, THROTTLE, YAW};
use input::{Function, Inputs, Keys, THROTTLE_RATE};
use sim::geodesy::local;
use sim::{Aircraft, Controls, Earth, State, Telemetry, telemetry};

use crate::airport::Site;
use crate::flight::{self, Flight};

/// The time between frames, s: a display's sixtieth of a second.
pub const FRAME: f64 = 1.0 / 60.0;

/// What is flown, over what, from where.
#[derive(Clone, Copy)]
pub struct World<'a> {
    pub aircraft: &'a Aircraft,
    pub earth: &'a Earth<'a>,
    pub site: &'a Site,
}

/// Where the pilot wants the controls: as `sim::Controls` has them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted {
    pub pitch: f64,
    pub roll: f64,
    pub yaw: f64,
    pub throttle: f64,
    pub brake: bool,
}

/// What the pilot sees in one frame.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub state: State,
    pub telemetry: Telemetry,
    pub controls: Controls,
}

pub fn see(world: &World, flight: &Flight) -> Seen {
    Seen {
        state: flight.state,
        telemetry: telemetry(world.aircraft, world.earth, &flight.state),
        controls: flight.controls,
    }
}

/// The first key with a function.
fn key(function: Function) -> &'static str {
    match doing(&keyboard().controls, function).map(|c| &c.at) {
        Some(At::Key(code)) => code,
        _ => panic!("no key for {function:?}"),
    }
}

/// The key that takes a sprung control from `now` towards `wanted`, if
/// one should be down: the one on `wanted`'s side of the centre while
/// the control is short of it. Past it, letting go brings it back.
fn stick_key(pair: Pair, wanted: f64, now: f64) -> Option<&'static str> {
    if wanted > 0.0 && now < wanted {
        Some(key(pair.more))
    } else if wanted < 0.0 && now > wanted {
        Some(key(pair.less))
    } else {
        None
    }
}

/// The key that moves the throttle from `now` towards `wanted`, if it is
/// more than half a frame's travel away; and onto a stop that is wanted
/// from however near, as a hand pushes a lever home.
fn throttle_key(wanted: f64, now: f64) -> Option<&'static str> {
    let reach = THROTTLE_RATE * FRAME / 2.0;
    if wanted - now > reach || (wanted >= 1.0 && now < 1.0) {
        Some(key(THROTTLE.more))
    } else if now - wanted > reach || (wanted <= 0.0 && now > 0.0) {
        Some(key(THROTTLE.less))
    } else {
        None
    }
}

/// The keys held this frame to take the controls from `now` to `wanted`.
pub fn hands(wanted: &Wanted, now: &Controls) -> Keys {
    [
        stick_key(PITCH, wanted.pitch, now.pitch),
        stick_key(ROLL, wanted.roll, now.roll),
        stick_key(YAW, wanted.yaw, now.yaw),
        throttle_key(wanted.throttle, now.throttle),
        wanted.brake.then(|| key(Function::Brake)),
    ]
    .into_iter()
    .flatten()
    .map(str::to_string)
    .collect()
}

/// The session one frame on with `keys` held.
pub fn frame(world: &World, flight: &Flight, keys: &Keys) -> Flight {
    let inputs = Inputs { keys, pad: None, pad_before: None, duty: Default::default() };
    flight::tick(world.aircraft, world.earth, flight, &inputs, FRAME)
}

/// The session after a key is pressed and let go: what the key's command
/// does, if it has one, as on the page.
pub fn press(world: &World, flight: &Flight, code: &str) -> Flight {
    match input::key_command(code, "") {
        Some(command) => flight::apply(world.aircraft, world.earth, world.site, flight, command),
        None => *flight,
    }
}

/// The session `seconds` on with no key held.
pub fn wait(world: &World, flight: Flight, seconds: f64) -> Flight {
    let frames = (seconds / FRAME).round() as usize;
    (0..frames).fold(flight, |flight, _| frame(world, &flight, &Keys::new()))
}

/// Flies until `done`, for at most `within` seconds: every frame `think`
/// says where the controls should be, from what the pilot sees and what
/// it remembers (`mind`), and the hands hold the keys for it. An error
/// says what the aircraft was doing when the time ran out or it crashed;
/// `what` names the manoeuvre in it.
pub fn fly<M>(
    world: &World,
    start: Flight,
    mind: M,
    within: f64,
    what: &str,
    think: impl Fn(M, &Seen) -> (M, Wanted),
    done: impl Fn(&Seen) -> bool,
) -> Result<Flight, String> {
    let describe = |seen: &Seen| {
        let t = &seen.telemetry;
        format!(
            "{:.1} m/s indicated, {:.1} m above the ground, climbing at {:.1} m/s, heading {:.1} degrees, \
             pitch {:.1} degrees, {:.1} s into the flight",
            t.ias,
            t.height,
            t.vertical_speed,
            t.heading.to_degrees(),
            t.pitch.to_degrees(),
            seen.state.time
        )
    };
    let frames = (within / FRAME).ceil() as usize;
    let (mut flight, mut mind) = (start, mind);
    for _ in 0..frames {
        let seen = see(world, &flight);
        if seen.state.crashed {
            return Err(format!("{what}: crashed at {}", describe(&seen)));
        }
        if done(&seen) {
            return Ok(flight);
        }
        let (next, wanted) = think(mind, &seen);
        mind = next;
        flight = frame(world, &flight, &hands(&wanted, &flight.controls));
    }
    Err(format!("{what}: not done after {within} s, at {}", describe(&see(world, &flight))))
}

/// Shortest signed angle from `from` to `to`, rad.
pub fn turned(from: f64, to: f64) -> f64 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// How far to the right of the line through `from` along `heading` the
/// aircraft is, over the ground, m.
fn right_of(seen: &Seen, from: DVec3, heading: f64) -> f64 {
    let offset = local(from).frame.conjugate() * (seen.state.pos - from);
    let (sin, cos) = heading.sin_cos();
    offset.y * cos - offset.x * sin
}

/// The heading that brings an aircraft on the ground back to a line
/// along `heading` it is `right` metres to the right of: across at a
/// degree for each metre, six degrees at most.
fn back_to_line(heading: f64, right: f64) -> f64 {
    heading - (right.to_radians()).clamp(-0.1, 0.1)
}

/// The pilot's feet and aileron hand, keeping the aircraft on a line
/// over the ground: where the line starts and its heading, and where
/// they have learned the ailerons and pedals must be for it, which is
/// not the centre behind a propeller.
#[derive(Clone, Copy, Debug)]
pub struct Straight {
    from: DVec3,
    heading: f64,
    roll: f64,
    yaw: f64,
}

impl Straight {
    /// Along `heading` from where the flight is, taking the ailerons and
    /// pedals over where they are.
    pub fn from(flight: &Flight, heading: f64) -> Straight {
        Straight { from: flight.state.pos, heading, roll: flight.controls.roll, yaw: flight.controls.yaw }
    }

    /// A frame on, and where the ailerons and pedals are wanted, (roll,
    /// yaw). On the ground the pedals steer, looking ahead by the rate
    /// the nose is turning at, and the ailerons stay where they were. In
    /// the air the wings are banked towards the heading, 15 degrees at
    /// most, and the pedals keep the slip out.
    pub fn hold(self, seen: &Seen) -> (Straight, f64, f64) {
        let (t, omega) = (&seen.telemetry, seen.state.omega);
        let off = turned(t.heading, back_to_line(self.heading, right_of(seen, self.from, self.heading)));
        if t.on_ground {
            let yaw = (self.yaw + 4.0 * off - 1.5 * omega.z).clamp(-1.0, 1.0);
            (Straight { yaw: (self.yaw + 2.0 * off * FRAME).clamp(-1.0, 1.0), ..self }, self.roll, yaw)
        } else {
            let lean = off.clamp(-0.25, 0.25) - t.roll;
            let roll = (self.roll + 1.5 * lean - 0.4 * omega.x).clamp(-1.0, 1.0);
            let yaw = (self.yaw + 2.0 * t.beta).clamp(-1.0, 1.0);
            let learned = Straight {
                roll: (self.roll + 0.5 * lean * FRAME).clamp(-1.0, 1.0),
                yaw: (self.yaw + 1.0 * t.beta * FRAME).clamp(-1.0, 1.0),
                ..self
            };
            (learned, roll, yaw)
        }
    }
}

/// How far the pilot moves the stick in pitch either way: nobody flies a
/// take-off with it on its stop.
const STICK: f64 = 0.6;

/// The hand that holds a pitch attitude: where it has learned the stick
/// must be for it, which it corrects while the nose is off.
#[derive(Clone, Copy, Debug)]
pub struct Hand {
    held: f64,
}

impl Hand {
    /// A hand taking the stick over where it is.
    pub fn on(controls: &Controls) -> Hand {
        Hand { held: controls.pitch }
    }

    /// The hand a frame on, and where it wants the stick to bring the
    /// nose to `pitch`.
    pub fn hold(self, seen: &Seen, pitch: f64) -> (Hand, f64) {
        let off = pitch - seen.telemetry.pitch;
        let raw = self.held + 3.0 * off - 0.8 * seen.state.omega.y;
        let stick = raw.clamp(-STICK, STICK);
        // It stops learning while the stick is as far as it will go.
        let learning = raw == stick || (raw - stick) * off < 0.0;
        (Hand { held: self.held + if learning { 1.5 * off * FRAME } else { 0.0 } }, stick)
    }
}

/// Along the ground on its wheels with the throttle at `power`, steering
/// with the pedals along `heading` and the stick left alone, until the airspeed is `to`.
pub fn accelerate(world: &World, flight: Flight, heading: f64, power: f64, to: f64, within: f64) -> Result<Flight, String> {
    fly(
        world,
        flight,
        Straight::from(&flight, heading),
        within,
        &format!("accelerating to {to} m/s"),
        |straight, seen| {
            let (straight, roll, yaw) = straight.hold(seen);
            (straight, Wanted { pitch: 0.0, roll, yaw, throttle: power, brake: false })
        },
        |seen| seen.telemetry.ias >= to,
    )
}

/// How fast the nose comes up in a rotation, rad/s: three degrees a
/// second, as an airliner's pilot is taught and a light aircraft's does
/// without being.
const ROTATION_RATE: f64 = 0.052;

/// Raises the nose to `pitch` at `ROTATION_RATE` and holds it there,
/// going along `heading`, until `done`: `airborne`, or `clear` of the
/// ground by a height. The throttle stays where it is. A rotation that
/// carries on from another goes on from the attitude it reached.
pub fn rotate(
    world: &World,
    flight: Flight,
    heading: f64,
    pitch: f64,
    done: impl Fn(&Seen) -> bool,
    within: f64,
) -> Result<Flight, String> {
    let start = see(world, &flight);
    fly(
        world,
        flight,
        (Hand::on(&flight.controls), start.telemetry.pitch.min(pitch), Straight::from(&flight, heading)),
        within,
        &format!("rotating to {:.1} degrees", pitch.to_degrees()),
        |(hand, aim, straight), seen| {
            let aim = (aim + ROTATION_RATE * FRAME).min(pitch);
            let (hand, stick) = hand.hold(seen, aim);
            let (straight, roll, yaw) = straight.hold(seen);
            ((hand, aim, straight), Wanted { pitch: stick, roll, yaw, throttle: seen.controls.throttle, brake: false })
        },
        done,
    )
}

/// Whether the wheels have left the ground.
pub fn airborne(seen: &Seen) -> bool {
    !seen.telemetry.on_ground
}

/// Whether the aircraft is `height` metres higher above the ground than
/// it was at `from`.
pub fn clear(world: &World, from: &Flight, height: f64) -> impl Fn(&Seen) -> bool {
    let start = see(world, from).telemetry.height;
    move |seen: &Seen| seen.telemetry.height >= start + height
}

/// Holds the brakes and brings the throttle to `power`, then holds it
/// there for `settle` seconds more, the stick and the pedals left alone:
/// the run-up before a short-field take-off, "full throttle prior to
/// brake release".
pub fn run_up(world: &World, flight: Flight, power: f64, settle: f64) -> Result<Flight, String> {
    let held = |_: (), _: &Seen| ((), Wanted { pitch: 0.0, roll: 0.0, yaw: 0.0, throttle: power, brake: true });
    let set = |seen: &Seen| (seen.controls.throttle - power).abs() < 1e-9;
    let flight = fly(world, flight, (), 10.0, "running up", held, set)?;
    let until = flight.state.time + settle;
    fly(world, flight, (), settle + 1.0, "running up", held, |seen| seen.state.time >= until)
}

/// What a climb's pilot remembers: the hand on the stick, the feet, the attitude
/// it is holding, and the airspeed a frame ago.
#[derive(Clone, Copy, Debug)]
struct Climbing {
    hand: Hand,
    straight: Straight,
    aim: f64,
    ias: f64,
}

/// The attitudes a climb is flown between, rad.
const CLIMB_ATTITUDES: (f64, f64) = (-0.1, 0.45);

/// Climbs at the airspeed `ias` along `heading` until `altitude` above sea
/// level, with the throttle where it is: the nose is raised while the
/// aircraft is fast and lowered while it is slow, looking four seconds
/// ahead along the way the airspeed is going, which is what keeps a
/// pilot from chasing it.
pub fn climb(world: &World, flight: Flight, heading: f64, ias: f64, altitude: f64, within: f64) -> Result<Flight, String> {
    let start = see(world, &flight);
    fly(
        world,
        flight,
        Climbing { hand: Hand::on(&flight.controls), straight: Straight::from(&flight, heading), aim: start.telemetry.pitch, ias: start.telemetry.ias },
        within,
        &format!("climbing at {ias} m/s to {altitude} m"),
        |mind, seen| {
            let t = &seen.telemetry;
            let ahead = t.ias + 4.0 * (t.ias - mind.ias) / FRAME;
            let aim = (mind.aim + 0.004 * (ahead - ias) * FRAME).clamp(CLIMB_ATTITUDES.0, CLIMB_ATTITUDES.1);
            let (hand, stick) = mind.hand.hold(seen, aim);
            let (straight, roll, yaw) = mind.straight.hold(seen);
            (
                Climbing { hand, straight, aim, ias: t.ias },
                Wanted { pitch: stick, roll, yaw, throttle: seen.controls.throttle, brake: false },
            )
        },
        |seen| seen.telemetry.altitude >= altitude,
    )
}

/// On final down the way to a runway at the airspeed `ias`, the flaps as they
/// are, until `out` m from its threshold: the nose for the airspeed, the
/// power for the height.
pub fn approach(world: &World, flight: Flight, way: &crate::arrival::Arrival, ias: f64, out: f64) -> Result<Flight, String> {
    let start = see(world, &flight);
    let from = Climbing { hand: Hand::on(&flight.controls), straight: Straight::from(&flight, way.site.heading), aim: start.telemetry.pitch, ias: start.telemetry.ias };
    fly(
        world,
        flight,
        (from, 0.6 * flight.controls.throttle),
        300.0,
        "on final",
        |(mind, power), seen| {
            let t = &seen.telemetry;
            let (now, _) = way.over(seen.state.pos);
            let low = way.height(now) - (t.altitude - way.field);
            let sinks = -t.ias * way.slope.tan() + (low / 6.0).clamp(-1.5, 1.5) - t.vertical_speed;
            let power = (power + 0.03 * sinks * FRAME).clamp(0.0, 1.0);
            let ahead = t.ias + 4.0 * (t.ias - mind.ias) / FRAME;
            let aim = (mind.aim + 0.004 * (ahead - ias) * FRAME).clamp(CLIMB_ATTITUDES.0, CLIMB_ATTITUDES.1);
            let (hand, pitch) = mind.hand.hold(seen, aim);
            let (straight, roll, yaw) = mind.straight.hold(seen);
            ((Climbing { hand, straight, aim, ias: t.ias }, power), Wanted { pitch, roll, yaw, throttle: (power + 0.06 * sinks).clamp(0.0, 1.0), brake: false })
        },
        |seen| way.over(seen.state.pos).0 <= out,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(pitch: f64, throttle: f64) -> Wanted {
        Wanted { pitch, roll: 0.0, yaw: 0.0, throttle, brake: false }
    }

    fn held(wanted: &Wanted, now: &Controls) -> Vec<String> {
        let mut keys: Vec<String> = hands(wanted, now).into_iter().collect();
        keys.sort();
        keys
    }

    #[test]
    fn the_hands_hold_a_key_while_the_control_is_short_of_where_it_is_wanted() {
        let at = |pitch| Controls { pitch, ..Controls::default() };
        assert_eq!(held(&wanted(0.3, 0.0), &at(0.1)), ["KeyS"]);
        assert_eq!(held(&wanted(0.3, 0.0), &at(-0.2)), ["KeyS"]);
        assert_eq!(held(&wanted(-0.3, 0.0), &at(0.0)), ["KeyW"]);
        // Past it, or wanted central: let go, and the spring brings it back.
        assert!(held(&wanted(0.3, 0.0), &at(0.4)).is_empty());
        assert!(held(&wanted(0.0, 0.0), &at(0.4)).is_empty());
    }

    #[test]
    fn the_hands_bring_the_controls_to_where_they_are_wanted_and_keep_them_there() {
        let want = Wanted { pitch: 0.25, roll: -0.4, yaw: 0.1, throttle: 0.7, brake: false };
        let fly = |controls: Controls, frames: usize| {
            (0..frames).fold(controls, |now, _| {
                let keys = hands(&want, &now);
                input::controls(&now, &Default::default(), &Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() }, FRAME).0
            })
        };
        let settled = fly(Controls::default(), 120);
        for frames in 0..30 {
            let now = fly(settled, frames);
            assert!((now.pitch - 0.25).abs() < 0.06, "pitch {}", now.pitch);
            assert!((now.roll + 0.4).abs() < 0.06, "roll {}", now.roll);
            assert!((now.yaw - 0.1).abs() < 0.06, "yaw {}", now.yaw);
            assert!((now.throttle - 0.7).abs() < 0.005, "throttle {}", now.throttle);
        }
        // The throttle's ends are reached exactly.
        let open = (0..200).fold(Controls::default(), |now, _| {
            let keys = hands(&wanted(0.0, 1.0), &now);
            input::controls(&now, &Default::default(), &Inputs { keys: &keys, pad: None, pad_before: None, duty: Default::default() }, FRAME).0
        });
        assert_eq!(open.throttle, 1.0);
    }
}
