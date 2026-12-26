//! The autopilot. Its lateral modes are LVL (the wings level, at no
//! heading of its own), HDG (it turns to a heading, the short way, and
//! holds that) and NAV (it follows the ground track of a path). Its
//! vertical modes are ALT (it holds an altitude: engaged, the one it is
//! at), VS and FLC (it climbs or descends to a selected altitude at a
//! vertical speed, or at an airspeed) and VNAV (it follows the heights of a
//! path). NAV and VNAV fly what the FMS works out (`Guidance`, `fms`). The
//! names are those of FAA AC 25.1329-1C and of the Garmin GFC 500 and 700.
//! The throttle is the pilot's or the autothrottle's (`autothrottle`).
//!
//! It flies as a pilot does, through the pilot's controls: its commands
//! are forces on the stick and the pedals, a fraction of all a pilot has
//! (`sim::controls`), so the control forces, the trim, the surfaces'
//! stops and their hinge moments all apply to it as to a hand. Its own
//! state is plain data (`Autopilot`), and `fly` is a pure function of it,
//! the state and the pilot's controls, called before each step of the
//! simulation, so that it does the same at any frame rate.
//!
//! **The law.** An outer loop turns the attitude into the rates it
//! wants about the body's axes; an inner loop turns those into forces
//! by incremental nonlinear dynamic inversion (Sieberling, Chu and
//! Mulder, "Robust flight control using incremental nonlinear dynamic
//! inversion and angular acceleration prediction", J. Guidance, Control
//! and Dynamics 33(6), 2010): the force is the one now, plus what the
//! angular acceleration wanted lacks, over how much angular acceleration
//! a unit of force gives (the control effectiveness). The effectiveness is
//! not a table of gains for each aircraft: it is measured from the
//! aircraft's own model where it flies, by moving each force a little
//! and asking the model (`sim::rates`) what that does, every
//! `MEASURE` seconds. So the same law holds the 172S at 50 kt and the
//! PC-21 at 300, and any aircraft added later, whatever its stick force
//! per g, boosters, servo tabs or Mach number; the loops' bandwidths,
//! in time alone, are the only gains.
//!
//! - **Heading**: the turn rate wanted is `K_HDG` times what the heading
//!   lacks, and the bank wanted that of a coordinated turn at that rate
//!   and the present speed, at most `MOST_BANK`: the same turn-in and
//!   roll-out at any speed. In LVL the bank wanted is none.
//! - **Roll**: the bank's rate is `K_BANK` times what the bank lacks of
//!   the one wanted, at most `ROLL_RATE` either way (up to
//!   `FAR_ROLL_RATE` past 60 degrees), through level and never through
//!   inverted.
//! - **Altitude**: the altitude the altimeter shows set to QNH, which in
//!   this atmosphere is the height above sea level (`sim::atmosphere`).
//!   It holds the altitude at which it is level: engaged in level flight,
//!   the one there; in a climb, a dive or an upset, the one where that
//!   ends (`Autopilot::levelling`). Off the altitude it climbs or descends
//!   back at `K_ALT` times the error, at most `CLIMB`. It gives no terrain
//!   protection.
//! - **Selected altitude**: in VS it climbs at `Climb::Vs`, in FLC at what
//!   keeps the airspeed, by the energy the power leaves over. It begins to
//!   level off (`Autopilot::capture`) in time to stop gently at the
//!   altitude, and there goes over to ALT. Where the power is too little to
//!   climb, or too much to descend, FLC flies level and says so (`Short`).
//! - **Path**: the height of the path is held as an altitude is, on top of
//!   the path's own climb.
//! - **Airspeed**: in every mode but ALT with the throttle the pilot's, it
//!   gives up the climb or the descent before the airspeed leaves its
//!   range: under a stall margin or over the limits of the airframe.
//!   The autothrottle has the first word: the range is wider than what it
//!   holds.
//! - **Pitch**: the flight path angle the vertical speed wanted needs;
//!   the pitch attitude's rate is `K_PITCH` times what the flight path
//!   lacks, at most `PITCH_RATE`, and never a pull or a push outside
//!   `LOAD_FACTOR`: firm limits, to recover from an upset, and wider far
//!   from level (`FAR_LOAD_FACTOR`). Once steady
//!   (the bank within `STEADY_BANK` of the one wanted, the vertical speed within
//!   `STEADY_VS` of what it wants and the load factor within
//!   `HOLD_LOAD_FACTOR`) it keeps to `HOLD_PITCH_RATE` and
//!   `HOLD_LOAD_FACTOR`, gentle limits, until it is upset again (past
//!   `UPSET_BANK` or `UPSET_VS`). Banked past 60 degrees it does not
//!   pull: it rolls first, as an upset is recovered from (FAA, "Airplane
//!   Upset Recovery Training Aid", rev. 2, 2008, 2.6.3).
//! - **Yaw**: the turn rate a coordinated turn at that bank has, and the
//!   ball held in the middle: the lateral specific force taken out. Any
//!   rudder of the pilot's own wins over it.
//! - **Trim**: it trims as an autopilot with a trim servo does, so that
//!   it hands the pilot an aircraft in trim (the Bendix/King KAP 140
//!   and Garmin GFC 500 do the same): the force it holds about each
//!   axis is run off into that axis's trim at `TRIM_RATE` at most, the
//!   pitch trim always, the aileron and rudder trims where the aircraft
//!   has them in the cockpit (the PC-21; the 172S has neither, and there
//!   it holds those forces). The pilot trimming any axis while it flies
//!   disconnects it (`DISCONNECT_ON_INPUT`), as the KAP 140's manual
//!   electric trim does; so it never fights the pilot's trim.
//! - **Stall**: it never pulls into a stall. Where the main wing's flow
//!   begins to separate (its attached fraction, as the model's sections
//!   head for it at the angle of attack they meet, under `PROTECT`) it
//!   lowers the nose, whatever the altitude wants, and its annunciation
//!   shows amber: where the power set cannot hold the altitude (too
//!   little throttle, or an aircraft or a height without the power) it
//!   holds the best it can above the stall margin, sinking, rather than
//!   leave the pilot near a stall. It then climbs or sinks as that power
//!   does at a steady speed, until the power can hold the altitude.
//!   Where that does not keep the flow on (under `FAIL` for `FAIL_TIME`,
//!   or the wing stalled as the stall warning has it) it disconnects,
//!   with the warning.
//! - **Ground**: it cannot be engaged on the ground, and disconnects
//!   when the wheels touch.

use glam::{DVec3, EulerRot};
use serde::{Deserialize, Serialize};
use sim::{Aircraft, Controls, Earth, State};

use crate::autothrottle::{Autothrottle, Change, Speed, Stop};
use std::f64::consts::{PI, TAU};

/// Standard gravity, m/s^2.
const G: f64 = sim::atmosphere::G0;

/// How fast the bank is taken out, 1/s, and the most roll rate it uses,
/// rad/s: 10 degrees a second, half what a light aircraft's pilot rolls
/// at in a brisk turn entry, so that an upset of 45 degrees is level in
/// under six seconds without a lurch.
pub const K_BANK: f64 = 1.0;
pub const ROLL_RATE: f64 = 10.0 * std::f64::consts::PI / 180.0;

/// How fast the pitch attitude follows the flight path angle wanted,
/// 1/s, and the most pitch rate it uses, rad/s: in a recovery, and once
/// steady.
pub const K_PITCH: f64 = 0.6;
pub const PITCH_RATE: f64 = 4.0 * std::f64::consts::PI / 180.0;
pub const HOLD_PITCH_RATE: f64 = 2.0 * std::f64::consts::PI / 180.0;
/// The same as it levels off, 1/s, and how far ahead it looks, s, at the
/// vertical speed that the lift now leads to: it pulls as hard as it may
/// until just before it is level, and does not go through.
const K_LEVELLING: f64 = 2.5;
const LEVELLING_LEAD: f64 = 0.6;

/// The altitude: how fast an error is taken out, 1/s (a time constant
/// of 5 s, slow against the flight path's loop), and the most climb or
/// descent it uses to do so, m/s: 500 ft a minute, a gentle climb.
pub const K_ALT: f64 = 0.2;
pub const CLIMB: f64 = 500.0 * 0.3048 / 60.0;

/// Steady enough for the gentle limits: bank, rad, from the one
/// wanted, and vertical speed from what the altitude wants, m/s (100 ft a minute). And upset
/// enough for the firm ones again: 30 degrees of bank, or 1,000 ft a
/// minute, more than moderate turbulence gives.
pub const STEADY_BANK: f64 = 10.0 * std::f64::consts::PI / 180.0;
pub const STEADY_VS: f64 = 100.0 * 0.3048 / 60.0;
pub const UPSET_BANK: f64 = 30.0 * std::f64::consts::PI / 180.0;
pub const UPSET_VS: f64 = 1000.0 * 0.3048 / 60.0;

/// The load factors it keeps within, g: half a g either way of level
/// flight, as a passenger takes it, and enough to hold the nose up in a
/// 45-degree bank (1.41 g) while it rolls out.
pub const LOAD_FACTOR: (f64, f64) = (0.5, 1.5);
/// Far from level it takes more, to be back before the ground or the
/// stall. With the flight path from the first to the second of these
/// from level, rad, its limits widen to `FAR_LOAD_FACTOR`, g, the least
/// limit load any aeroplane is built for (14 CFR 25.337(b)), and
/// `FAR_PITCH_RATE`. Nose high or upside down it unloads the wing, to
/// half a g under what the attitude carries and no further than no load,
/// where half a g would hold the nose where it is (FAA, "Airplane Upset
/// Recovery Training Aid", 2.6.3). Straight up the speed can run out
/// first: then the wing stalls and it disconnects. Banked from the
/// first to the second of `FAR_BANK` it rolls at up to `FAR_ROLL_RATE`.
const FAR_PATH: (f64, f64) = (20.0 * PI / 180.0, 45.0 * PI / 180.0);
pub const FAR_LOAD_FACTOR: f64 = 2.5;
const FAR_PITCH_RATE: f64 = 15.0 * PI / 180.0;
const FAR_BANK: (f64, f64) = (60.0 * PI / 180.0, 90.0 * PI / 180.0);
const FAR_ROLL_RATE: f64 = 30.0 * PI / 180.0;
/// Those it asks for once steady, g: a fifth of a g either way, which a
/// passenger barely notices. With the wings level; in a turn, times the
/// load factor of a level turn at the bank wanted.
pub const HOLD_LOAD_FACTOR: (f64, f64) = (0.8, 1.2);

/// How fast an error of heading is taken out, 1/s: a time constant of
/// 5 s, slow against the bank's loop.
pub const K_HDG: f64 = 0.2;

/// The most bank it turns with, rad. A level turn takes 1.15 g there, and
/// the firm limit leaves a third of a g to climb back with.
pub const MOST_BANK: f64 = 30.0 * std::f64::consts::PI / 180.0;

/// The most acceleration up or down that a change of the climb asks for,
/// in g: a passenger hardly feels it (AC 25.1329-1C, 64.g(2)(d), asks for
/// "consideration for occupant comfort"); and on a path, whose climb
/// changes by itself, twice that.
pub const CAPTURE: f64 = 0.05;
const PATH_CAPTURE: f64 = 0.1;
/// FLC takes up its climb, and a climb or a descent levels off, in this, s,
/// with at least `BRISK` for the one, `CAPTURE` for the other, and at most
/// `MOST`, g: less in a turn, whose bank loads the wing too. The level-off
/// begins at an eighth of the vertical speed, ft for ft/min, where pilots use
/// a tenth (FAA-H-8083-15B, chapter 7, "Leveling Off").
const CHANGE_TIME: f64 = 15.0;
const BRISK: f64 = 0.1;
const MOST: f64 = 0.3;
/// It has taken its climb up when it is this near, m/s: 200 ft/min.
const TAKEN_UP: f64 = 200.0 * 0.3048 / 60.0;
/// How long FLC is short of what is selected before it says so, s: an
/// engine takes that to follow its throttle.
const SHORT_FOR: f64 = 4.0;
/// The same where the airspeed is about to leave its range: a gust takes a
/// light aircraft from its climb to the stall in some seconds.
const KEEPING: f64 = 0.25;
/// The climb or descent it uses unless another is selected: a slope of 3
/// degrees, the usual descent of any aircraft (AIM 1-1-9: a glide path's).
const SLOPE: f64 = 3.0 * PI / 180.0;
/// How fast an airspeed is won or lost by climbing or descending, 1/s: a
/// time constant of 10 s, slower than the autothrottle's.
const K_SPEED: f64 = 0.1;
/// The most it takes for that, m/s^2: the autothrottle's 2 kt a second. More
/// could not be ended at `BRISK` before the airspeed is through.
const ACCELERATION: f64 = crate::autothrottle::ACCELERATION;
/// It has the power for a climb, or little enough for a descent, where the
/// aircraft climbs or sinks at a steady airspeed by this, m/s: 100 ft/min.
const POWERED: f64 = 100.0 * 0.3048 / 60.0;
/// The same at the ends of its range of airspeeds: later and harder, so
/// that it leaves alone an autothrottle that slows down to a speed there.
const K_RANGE: f64 = 0.3;
/// Its range of airspeeds against that of the autothrottle: down to 1.13
/// times the stall speed (AC 25.1329-1C, 57.b(2)) from 1.2, and 2 kt over
/// the most, which is 5 kt under the limit: the limit of a small aircraft
/// is one never to exceed.
const PROTECTED: f64 = 1.13 / crate::autothrottle::MARGIN;
const SPEED_OVER: f64 = 2.0 * 1852.0 / 3600.0;
/// How long the climb that the power allows is averaged over, s: gusts.
const ENERGY_SMOOTH: f64 = 3.0;

/// The inner loops' bandwidths, 1/s: how fast each body rate follows
/// what the outer loop asks. Roll and pitch four to six times their outer
/// loops, so the two are well apart and the attitude settles without
/// overshoot; yaw slower, as the ball needs.
const K_P: f64 = 5.0;
const K_Q: f64 = 4.0;
const K_R: f64 = 2.0;

/// How strongly the ball is centred: the turn rate it adds, rad/s, for
/// each m/s^2 of lateral specific force, times the airspeed.
const K_BALL: f64 = 2.0;

/// How often the forces are worked out, s, held between: 50 times a
/// second, ten times the fastest loop.
pub const UPDATE: f64 = 0.02;

/// How often the control effectiveness is measured, s, and the force it
/// is measured with, of the pilot's whole force.
pub const MEASURE: f64 = 0.1;
const PROBE: f64 = 0.05;
/// The trim it is measured with, of the trim's travel.
const TRIM_PROBE: f64 = 0.01;

/// The least effectiveness taken, rad/s^2 for the pilot's whole force:
/// where a surface is at its stop or has no air on it the measure goes
/// to nothing, and the force is then moved at its rate limit alone.
const LEAST_EFFECT: f64 = 0.2;

/// How fast it moves a force, of the pilot's whole force a second:
/// full force in half a second, about as fast as a hand, so that gusts
/// are not chased with a buzzing stick.
const FORCE_RATE: f64 = 2.0;

/// The trim: how fast each trim heads for where it alone would give the
/// moment the force it holds gives, 1/s (a time constant of 3 s, slow
/// against the force's loops), and the most it moves a second, of its
/// travel (2%: at cruise a climb of 400 fpm a second in the 172S,
/// `input::trim`). Where it would give the moment is found from how much
/// angular acceleration a little more trim gives, measured on the model
/// as the forces' effectiveness is.
const K_TRIM: f64 = 1.0 / 3.0;
pub const TRIM_RATE: f64 = 0.02;

/// The main wing's attached fraction (as the sections head for it at
/// the angle of attack they meet, `sim::aero::Evaluation::attached`, for
/// a stall of `SHARPNESS`) under which it lowers the nose: 2.8 degrees of
/// angle of attack short of the stall. And under which, for `FAIL_TIME`,
/// it gives up: 1.4 degrees short.
pub const PROTECT: f64 = 0.9;
/// How abrupt the stall is that `PROTECT` and `FAIL` are for, 1/rad: the
/// 172S's and the F4U's (`sim::section::Subsonic::stall_sharpness`).
const SHARPNESS: f64 = 45.0;
const K_PROTECT: f64 = 1.0;
pub const FAIL: f64 = 0.75;
pub const FAIL_TIME: f64 = 1.0;

/// How long the stall protection lowers the nose before the autopilot
/// takes it that the power is short, s: a gust does it for less.
pub const PRESSED: f64 = 0.3;

/// How long the annunciation shows amber after it disconnects, or was
/// asked and could not engage, s.
pub const ALERT: f64 = 3.0;
/// How long it shows amber after the stall protection last lowered the
/// nose, or the power last fell short after that, s.
pub const LIMITED: f64 = 1.0;

/// Whether a deliberate input of the pilot's on the stick (pitch or
/// roll beyond what was held when it engaged, by `BREAKOUT`) or on the trim
/// disconnects it, as a real autopilot's control wheel and trim switch
/// do. Off, those inputs are ignored while it flies.
pub const DISCONNECT_ON_INPUT: bool = true;
/// How far the stick has to go past what was held to be such an input,
/// of its travel: a hand that rests on a joystick or presses a button on
/// it moves it a little. The value is chosen, not published.
pub const BREAKOUT: f64 = 0.2;

/// How it leaves an altitude.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Climb {
    /// At a vertical speed, m/s. Armed (`Autopilot::armed`) it goes to the
    /// altitude, whatever its sign.
    Vs(f64),
    /// At an airspeed, by the power there is.
    Flc(Speed),
}

/// What a path asks of it: NAV and VNAV. `fms` works it out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guidance {
    /// How fast the ground track is to turn, rad/s to the right.
    pub turn: f64,
    /// The most bank, rad.
    pub bank: f64,
    /// The climb of the path, m/s, and how far the path is above, m.
    pub climb: f64,
    pub above: f64,
    /// How far above the aircraft the least height is, m: negative over it.
    pub floor: Option<f64>,
    /// VNAV too, not NAV alone.
    #[serde(default = "yes")]
    pub vertical: bool,
}

/// What a flight saved before the field was there did.
pub(crate) fn yes() -> bool {
    true
}

/// The autopilot's state: plain data, carried in `Flight`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Autopilot {
    pub engaged: bool,
    /// How far from centre the pilot's pitch and roll were when it
    /// engaged, or have come back towards it since: further by more than
    /// `BREAKOUT` is an input.
    pub held: [f64; 2],
    /// The forces it holds, pitch, roll and yaw, of the pilot's whole
    /// force (`Controls::pitch`, `roll`, `yaw`).
    pub force: [f64; 3],
    /// The pitch trim it last set: another is the pilot's.
    pub trim: f64,
    /// The aileron and rudder trims it last set, where the aircraft has
    /// them in the cockpit (`Aircraft::lateral_trim`); as the pitch trim.
    #[serde(default)]
    pub roll_trim: f64,
    #[serde(default)]
    pub yaw_trim: f64,
    /// Angular acceleration for the pilot's whole force about each axis,
    /// rad/s^2: pitch, roll, yaw.
    pub effect: [f64; 3],
    /// The same for each trim's whole travel, rad/s^2.
    #[serde(default)]
    pub trim_effect: [f64; 3],
    /// When the forces were last worked out and the effectiveness last
    /// measured, `State::time`.
    pub worked: Option<f64>,
    pub measured: Option<f64>,
    /// How long the stall protection has been lowering the nose of late,
    /// s: time without it counts back a quarter as fast.
    #[serde(default)]
    pub pressed: f64,
    /// How long the wing's flow has been under `FAIL`, s.
    pub failing: f64,
    /// Until when its annunciation shows amber, `State::time`.
    pub alert: Option<f64>,
    /// The altitude it holds, m above sea level by the altimeter.
    #[serde(default)]
    pub altitude: Option<f64>,
    /// It ends a climb or a descent, which began at `altitude`, and then
    /// takes the one where it is level.
    #[serde(default)]
    pub levelling: bool,
    /// HDG: the true heading it turns to and holds, rad. None is LVL,
    /// the wings level. Set while it is off, it engages in HDG.
    #[serde(default)]
    pub heading: Option<f64>,
    /// VS or FLC; None in ALT.
    #[serde(default)]
    pub changing: Option<Climb>,
    /// It leads to `altitude`, and goes over to ALT there.
    #[serde(default = "yes")]
    pub armed: bool,
    /// It levels off for that, with this, g: until another is selected.
    #[serde(default)]
    pub capture: Option<f64>,
    /// What the pilot has selected on the panel, whether it is flown or not
    /// (`panel`): the altitude, m above sea level, the heading, rad, the
    /// vertical speed, m/s, and the airspeed.
    #[serde(default)]
    pub selected: Option<f64>,
    #[serde(default)]
    pub bug: Option<f64>,
    #[serde(default)]
    pub rate: Option<f64>,
    #[serde(default)]
    pub speed: Option<Speed>,
    /// The altitude, m, and the vertical speed, m/s, as it last looked.
    #[serde(default)]
    pub now: Option<(f64, f64)>,
    /// NAV and VNAV, while it follows a path.
    #[serde(default)]
    pub path: Option<Guidance>,
    /// The vertical speed it asks for on the way or on a path, m/s, which
    /// changes no faster than `CAPTURE`; and the climb the power allows at
    /// a steady airspeed, without the gusts.
    #[serde(default)]
    pub asked: Option<f64>,
    /// The airspeed now, as the aircraft is flown there.
    #[serde(default)]
    pub airspeed: Option<Speed>,
    /// The least and the most indicated airspeed it goes to, m/s.
    #[serde(default)]
    pub range: (f64, f64),
    #[serde(default)]
    pub spare: Option<f64>,
    /// The climb that the autothrottle still has to come in FLC, averaged as
    /// `spare` is, so that the two together stay as the power changes.
    #[serde(default)]
    pub coming: Option<(Stop, f64)>,
    /// How fast the climb it asks for changes, m/s^2, while FLC takes it up.
    #[serde(default)]
    pub building: Option<f64>,
    /// What a Mach number is there for each m/s of indicated airspeed.
    #[serde(default)]
    pub mach: f64,
    /// Why FLC does not do what is selected.
    #[serde(default)]
    pub short: Option<Short>,
    /// How long something has, s.
    #[serde(default)]
    pub short_for: f64,
    /// Steady (the gentle limits), not recovering (the firm ones).
    #[serde(default)]
    pub steady: bool,
}

/// What keeps FLC from the altitude or the airspeed selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Short {
    /// Too little power to climb: it flies level.
    Power,
    /// Full power is too little at that airspeed.
    Unable,
    /// Too much to descend.
    Drag,
    /// The speed is under the least it flies at, or over the most.
    Slow,
    Fast,
}

/// Why it disconnected or did not engage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Off {
    /// Asked to, by the long press, the key or the list.
    Asked,
    /// The pilot moved the stick or the trim.
    Input,
    /// On the ground, or crashed.
    Ground,
    /// It could not keep the wing's flow attached.
    Stall,
}

impl Autopilot {
    /// The trims it sets: pitch, aileron, rudder.
    pub fn trims(&self) -> [f64; 3] {
        [self.trim, self.roll_trim, self.yaw_trim]
    }

    /// It holding the trims as they are in `controls`.
    pub fn over(self, controls: &Controls) -> Autopilot {
        Autopilot { trim: controls.trim, roll_trim: controls.roll_trim, yaw_trim: controls.yaw_trim, ..self }
    }

    /// The next step of an airspeed for FLC, where it can fly that.
    pub fn stepped(&self, speed: Speed, up: bool) -> Speed {
        speed.stepped_within(up, usable(self.range), self.mach)
    }

    /// Whether its annunciation is amber at `time` (`State::time`).
    pub fn amber(&self, time: f64) -> bool {
        self.alerted(time) || self.short.is_some()
    }

    fn alerted(&self, time: f64) -> bool {
        self.alert.is_some_and(|until| time < until)
    }

    /// Off, its annunciation amber for `ALERT`: whatever the reason, as
    /// a real autopilot's flashes on a disconnect.
    fn off(time: f64) -> Autopilot {
        Autopilot { alert: Some(time + ALERT), ..Autopilot::default() }
    }
}

/// The airspeeds it can be sent to, of those it keeps to: the
/// autothrottle's.
fn usable(range: (f64, f64)) -> (f64, f64) {
    (range.0 / PROTECTED, range.1 - SPEED_OVER)
}

/// The main wing's attached fraction as its sections head for it, area
/// weighted, each as a section of `SHARPNESS` has it as far short of the
/// stall: a thin wing whose flow goes over many degrees (the T-38A's) has
/// lost a tenth of it in its cruise, a long way short of the stall.
fn wing_flow(ac: &Aircraft, e: &sim::aero::Evaluation) -> f64 {
    let (area, sum) = ac
        .strips
        .iter()
        .zip(&e.attached)
        .filter(|(strip, _)| strip.main)
        .fold((0.0, 0.0), |(area, sum), (strip, f)| {
            let odds = ((1.0 - f) / f.max(1e-9)).max(0.0);
            (area + strip.area, sum + strip.area / (1.0 + odds.powf(SHARPNESS / strip.section.low_speed().stall_sharpness)))
        });
    if area > 0.0 { sum / area } else { 1.0 }
}

/// The altitude the altimeter shows set to QNH, m: in this atmosphere
/// the height above sea level.
fn altitude(earth: &Earth, s: &State) -> f64 {
    let g = sim::geodesy::local(s.pos).geodetic;
    earth.altitude(g.lat, g.lon, g.height)
}

/// The true heading of the aircraft, rad from 0 to a whole turn.
pub fn heading(s: &State) -> f64 {
    let (yaw, _, _) = (sim::geodesy::local(s.pos).frame.conjugate() * s.att).to_euler(EulerRot::ZYX);
    yaw.rem_euclid(TAU)
}

/// A heading as the instruments show it, degrees, three digits.
pub fn shown(heading: f64) -> String {
    format!("{:03.0}", heading.to_degrees().round().rem_euclid(360.0))
}

/// A vertical speed, m/s, as it is shown, ft/min: with its sign, but for 0.
pub fn rate(climb: f64) -> String {
    let feet = (climb / 0.3048 * 60.0).round();
    if feet == 0.0 { "0".to_string() } else { format!("{feet:+.0}") }
}

/// How a part of the instrument line stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// It flies the aircraft now.
    Active,
    /// It takes over by itself, there.
    Armed,
    /// Selected, and nothing goes there.
    Selected,
    /// Why it does not do what is selected.
    Short,
}

/// What the instrument line shows of it: AP, the lateral and the vertical
/// mode with what they hold, and the altitude selected. ALT shows no altitude
/// until it is level.
pub fn annunciation(ap: &Autopilot) -> Vec<(String, Stands)> {
    let on = |text: String| Some((text, Stands::Active));
    let feet = |m: f64| format!("{:.0}", m / 0.3048);
    let lateral = match (ap.path, ap.heading) {
        (Some(_), _) => "NAV".to_string(),
        (None, Some(heading)) => format!("HDG {}", shown(heading)),
        (None, None) => "LVL".to_string(),
    };
    let to = feet(ap.selected.or(ap.altitude).unwrap_or(0.0));
    let (vertical, altitude) = match ap.changing {
        _ if ap.path.is_some_and(|p| p.vertical) => ("VNAV".to_string(), None),
        Some(_) if ap.capture.is_some() => (format!("ALT CAP {to}"), None),
        Some(by) => (
            match by {
                Climb::Vs(rate) => {
                    let way = if ap.armed { ap.altitude.zip(ap.now).map_or(rate, |(to, (now, _))| to - now) } else { rate };
                    format!("VS {}", self::rate(rate.abs().copysign(way)))
                }
                Climb::Flc(speed) => format!("FLC {}", speed.shown()),
            },
            Some(if ap.armed { (format!("ALT {to}"), Stands::Armed) } else { (format!("SEL {to}"), Stands::Selected) }),
        ),
        None if ap.levelling => ("ALT".to_string(), None),
        None => {
            let held = feet(ap.altitude.unwrap_or(0.0));
            let other = (held != to).then(|| (format!("SEL {to}"), Stands::Selected));
            (format!("ALT {held}"), other)
        }
    };
    let short = ap.short.map(|short| {
        let why = match short {
            Short::Power => "MORE THROTTLE",
            Short::Unable => "TOO FAST",
            Short::Drag => "LESS THROTTLE",
            Short::Slow => "STALL MARGIN",
            Short::Fast => "SPEED LIMIT",
        };
        (why.to_string(), Stands::Short)
    });
    let modes = [on(lateral), on(vertical), altitude, short].into_iter().flatten().filter(|_| ap.engaged);
    on("AP".to_string()).into_iter().chain(modes).collect()
}

/// The bank wanted, rad to the right, at `speed`, m/s: none in LVL.
fn bank_wanted(held: Option<f64>, heading: f64, speed: f64) -> f64 {
    let lacks = held.map_or(0.0, |held| (held - heading + PI).rem_euclid(TAU) - PI);
    (K_HDG * lacks * speed / G).atan().clamp(-MOST_BANK, MOST_BANK)
}

/// From `near` to `far` as `angle`, either way, goes from the first of
/// `over` to the second.
fn between(near: f64, far: f64, over: (f64, f64), angle: f64) -> f64 {
    near + (far - near) * ((angle.abs() - over.0) / (over.1 - over.0)).clamp(0.0, 1.0)
}

/// Whether the aircraft has one: no helicopter here does.
pub fn fitted(ac: &Aircraft) -> bool {
    ac.helicopter.is_none()
}

/// Engages it, if it can be: not on the ground, not crashed, not with
/// the wing stalled. `controls` are the pilot's, whose forces it takes
/// over from where they are, so that nothing jumps. It levels off.
pub fn engage(ac: &Aircraft, earth: &Earth, s: &State, controls: &Controls) -> Result<Autopilot, Off> {
    let t = sim::telemetry(ac, earth, s);
    if s.crashed || t.on_ground {
        return Err(Off::Ground);
    }
    if t.stalled {
        return Err(Off::Stall);
    }
    Ok(Autopilot {
        engaged: true,
        held: [controls.pitch.abs(), controls.roll.abs()],
        force: [controls.pitch, controls.roll, controls.yaw],
        trim: controls.trim,
        roll_trim: controls.roll_trim,
        yaw_trim: controls.yaw_trim,
        altitude: Some(altitude(earth, s)),
        levelling: true,
        ..Autopilot::default()
    })
}

/// Engages it if it is off, disconnects it if it is on: the long press,
/// the key and the list's row. Refused, it shows amber. Either way it
/// leaves the pilot's controls, the throttle among them, as they are.
/// It engages in HDG where a heading is set, else in LVL.
pub fn toggle(ac: &Aircraft, earth: &Earth, ap: &Autopilot, s: &State, controls: &Controls) -> Autopilot {
    if ap.engaged {
        return Autopilot::off(s.time);
    }
    engage(ac, earth, s, controls).map(|on| Autopilot { heading: ap.heading, ..on }).unwrap_or_else(|_| Autopilot::off(s.time))
}

/// It levelling off where it is.
pub fn level_off(ap: &Autopilot) -> Autopilot {
    let path = ap.path.map(|path| Guidance { vertical: false, ..path });
    Autopilot { altitude: None, changing: None, armed: false, capture: None, levelling: true, path, ..*ap }
}

/// In FLC, the way it goes: the autothrottle then gives all its power, or
/// none, and the elevator holds the airspeed (AC 25.1329-1C, 64.f). As it
/// levels off the autothrottle holds the airspeed again.
pub fn level_change(ap: &Autopilot, s: &State, earth: &Earth) -> Option<Change> {
    let to = ap.altitude.filter(|_| ap.engaged && ap.armed && ap.capture.is_none() && !ap.path.is_some_and(|p| p.vertical) && matches!(ap.changing, Some(Climb::Flc(_))))?;
    Some(Change { end: if to > altitude(earth, s) { Stop::Most } else { Stop::Idle }, building: ap.building })
}

/// The same as it last looked: what the autothrottle shows.
pub fn thrust(ap: &Autopilot) -> Option<Stop> {
    let climbs = ap.engaged && ap.armed && ap.capture.is_none() && !ap.path.is_some_and(|p| p.vertical) && matches!(ap.changing, Some(Climb::Flc(_)));
    let (to, (now, _)) = ap.altitude.zip(ap.now).filter(|_| climbs)?;
    Some(if to > now { Stop::Most } else { Stop::Idle })
}

/// A slope of 3 degrees at the present speed, m/s, to a hundred feet a
/// minute.
pub fn usual_climb(s: &State) -> f64 {
    let step = 100.0 * 0.3048 / 60.0;
    (s.vel.length() * SLOPE.sin() / step).round().max(1.0) * step
}

/// The vertical speed that stops at an altitude `lacks` metres above with
/// `most`: in proportion near it (`K_ALT`), and by the square root from
/// where that would be too sudden.
fn levelling(lacks: f64, most: f64) -> f64 {
    let a = most * G;
    let near = a / (K_ALT * K_ALT);
    let far = lacks.abs();
    (if far < near { K_ALT * far } else { (2.0 * a * (far - 0.5 * near)).sqrt() }).copysign(lacks)
}

/// What the pilot's hands did this frame, against what it holds: the
/// autopilot as it goes on, and the pilot's controls with the trims it
/// holds. The throttle is the pilot's, and moving it does not disconnect
/// it. `pilot` are the pilot's controls as the inputs left them; `keys`
/// says of pitch and of roll whether the keys give them, which nobody
/// presses by accident: they need no `BREAKOUT`.
pub fn hands(ap: &Autopilot, time: f64, pilot: Controls, keys: [bool; 2]) -> (Autopilot, Controls) {
    if !ap.engaged {
        return (*ap, pilot);
    }
    let held = [ap.held[0].min(pilot.pitch.abs()), ap.held[1].min(pilot.roll.abs())];
    let trimmed = pilot.trim != ap.trim || pilot.roll_trim != ap.roll_trim || pilot.yaw_trim != ap.yaw_trim;
    let past = |axis: usize, now: f64| now.abs() > ap.held[axis] + if keys[axis] { 0.0 } else { BREAKOUT };
    let moved = past(0, pilot.pitch) || past(1, pilot.roll) || trimmed;
    if DISCONNECT_ON_INPUT && moved {
        return (Autopilot::off(time), pilot);
    }
    let controls = Controls { trim: ap.trim, roll_trim: ap.roll_trim, yaw_trim: ap.yaw_trim, ..pilot };
    (Autopilot { held, ..*ap }, controls)
}

/// The controls to fly the next step with, and the autopilot after it:
/// `pilot` are the pilot's, with the trims it holds (`hands`), and
/// whose rudder wins over its own while the pilot pushes one.
///
/// `at` has the aircraft's stall speeds and, engaged, the speed to keep.
/// With the throttle the pilot's (not `managed`) it holds an altitude at
/// any airspeed that the wing carries.
pub fn fly(ac: &Aircraft, earth: &Earth, ap: &Autopilot, s: &State, pilot: &Controls, at: &Autothrottle, managed: bool, dt: f64) -> (Autopilot, Controls) {
    if !ap.engaged {
        return (*ap, *pilot);
    }
    let with = |force: [f64; 3], trims: [f64; 3]| Controls {
        pitch: force[0],
        roll: force[1],
        yaw: if pilot.yaw != 0.0 { pilot.yaw } else { force[2] },
        trim: trims[0],
        roll_trim: trims[1],
        yaw_trim: trims[2],
        by_position: false,
        ..*pilot
    };
    let due = ap.worked.is_none_or(|t| s.time - t >= UPDATE - 1e-9);
    if !due {
        let ap = trimmed(ac, ap, ap.force, pilot, dt);
        return (ap, with(ap.force, ap.trims()));
    }
    let now = with(ap.force, ap.trims());
    let r = sim::rates(ac, earth, s, &now);
    if r.on_ground || r.crashed {
        return (Autopilot::off(s.time), *pilot);
    }
    // How much angular acceleration a little more force gives, about
    // each axis, measured on the model where it flies.
    let mut ap = *ap;
    let measuring = ap.measured.is_none_or(|t| s.time - t >= MEASURE - 1e-9);
    if measuring {
        for axis in 0..3 {
            let mut force = ap.force;
            let probe = if force[axis] > 0.0 { -PROBE } else { PROBE };
            force[axis] += probe;
            let moved = sim::rates(ac, earth, s, &with(force, ap.trims()));
            // Body axes: roll about x, pitch y, yaw z; forces pitch,
            // roll, yaw.
            let about = [1, 0, 2][axis];
            ap.effect[axis] = (moved.angular_acceleration[about] - r.angular_acceleration[about]) / probe;
            let mut trims = ap.trims();
            let probe = if trims[axis] > 0.0 { -TRIM_PROBE } else { TRIM_PROBE };
            trims[axis] += probe;
            let moved = sim::rates(ac, earth, s, &with(ap.force, trims));
            ap.trim_effect[axis] = (moved.angular_acceleration[about] - r.angular_acceleration[about]) / probe;
        }
    }
    let local = sim::geodesy::local(s.pos);
    let (yaw, pitch, bank) = (local.frame.conjugate() * s.att).to_euler(EulerRot::ZYX);
    let air = sim::aero::air_at(ac, earth, s, &local);
    if measuring {
        let (least, most) = crate::autothrottle::range(ac, s, pilot, &air, &at.stall, 1.0 / bank.cos().max(0.5));
        // The autothrottle holds the speed inside it.
        ap.range = (least * PROTECTED, most + SPEED_OVER);
        ap.mach = air.mach / sim::aero::calibrated_airspeed(&air).max(1.0);
        ap.airspeed = Some(Speed::now(ac, altitude(earth, s), &air));
        ap.measured = Some(s.time);
    }
    let speed = air.tas.max(1.0);
    let altitude = altitude(earth, s);
    let climb = -(local.frame.conjugate() * s.vel).z;
    let inertial = s.vel.length().max(1.0);
    let DVec3 { x: p, y: q, z: r_ } = s.omega;
    let (sin_bank, cos_bank) = bank.sin_cos();

    // Roll: to the bank wanted, at most `ROLL_RATE`; the body's roll
    // rate that gives that bank rate.
    let turn = match ap.path {
        Some(path) => (path.turn * inertial / G).atan().clamp(-path.bank, path.bank),
        None => bank_wanted(ap.heading, yaw, inertial),
    };
    let tilt = bank - turn;
    let roll_rate = between(ROLL_RATE, FAR_ROLL_RATE, FAR_BANK, bank);
    let bank_rate = (-K_BANK * tilt).clamp(-roll_rate, roll_rate);
    let p_wanted = bank_rate - (q * sin_bank + r_ * cos_bank) * pitch.clamp(-1.0, 1.0).tan();

    // Altitude: the one held; levelling off, the one it is at once it stays
    // level, and until then the one where it began. The gentle limits once steady, the firm ones while
    // it recovers from an upset.
    let ahead = climb - LEVELLING_LEAD * (local.frame.conjugate() * r.acceleration).z;
    let along = ap.path.filter(|path| path.vertical);
    let ends = ap.levelling && along.is_none();
    let still = ends && (climb.abs() > STEADY_VS || ahead.abs() > STEADY_VS || tilt.abs() > STEADY_BANK);
    let held = ap.altitude.filter(|_| !ends || still).unwrap_or(altitude);
    let mut climb_wanted = (K_ALT * (held - altitude)).clamp(-CLIMB, CLIMB);
    // On the way to an altitude, or on a path: the climb wanted, within
    // what the airspeed allows, and changing gently.
    let sustains = climb + s.vel.dot(r.acceleration) / G;
    let spare = ap.spare.map_or(sustains, |b| b + (sustains - b) * (UPDATE / ENERGY_SMOOTH));
    ap.coming = at.end.map(|(end, _)| (end, ap.coming.filter(|&(before, _)| before == end).map_or(at.coming, |(_, b)| b + (at.coming - b) * (UPDATE / ENERGY_SMOOTH))));
    let ias = sim::aero::calibrated_airspeed(&air);
    // The climb at which the airspeed goes to `ias`, by the power there is.
    let at_gain = |to: f64, gain: f64| gain * (to - ias) * (speed / ias.max(1.0));
    let for_speed = |to: f64, gain: f64| spare - at_gain(to, gain) * speed / G;
    // Out of a steep climb with too little airspeed to be level, it goes on
    // down until it has it.
    if still {
        climb_wanted = if altitude > held { for_speed(ap.range.0, K_RANGE).clamp(-CLIMB, 0.0) } else { 0.0 };
    }
    let within = |climb: f64| climb.min(for_speed(ap.range.0, K_RANGE)).max(for_speed(ap.range.1, K_RANGE));
    // Where the autothrottle is short of power it keeps the speed first, with
    // half of what there is still for the climb.
    let lacking = at.speed.filter(|_| at.stop == Some(Stop::Most)).map(|v| v.ias(&air).min(at.range.1)).filter(|&v| ias < v);
    let powered = |climb: f64| lacking.filter(|_| climb > 0.0).map_or(climb, |to| climb.min(for_speed(to, K_SPEED).max(0.5 * spare)));
    let lacks = held - altitude;
    let goal = match (along, ap.changing) {
        (Some(path), _) => {
            let most = speed * SLOPE.sin();
            let climb = path.climb + levelling(path.above, PATH_CAPTURE).clamp(-most, most);
            let climb = powered(climb);
            // Over the ground it begins to level off in good time.
            let climb = path.floor.map_or(climb, |floor| climb.max(levelling(floor, CAPTURE)));
            Some((within(climb), PATH_CAPTURE))
        }
        // FLC that has nowhere to go holds the altitude.
        (None, Some(Climb::Flc(_))) if !ap.armed => Some((within(levelling(lacks, CAPTURE)), CAPTURE)),
        (None, Some(by)) => {
            let (rate, gently) = match by {
                Climb::Vs(rate) => (powered(if ap.armed { rate.abs().copysign(lacks) } else { rate }), CAPTURE),
                Climb::Flc(to) => {
                    let (least, most) = usable(ap.range);
                    let to = to.ias(&air);
                    // With the power that the autothrottle is on its way to.
                    let spare = spare + ap.coming.map_or(0.0, |(_, coming)| coming);
                    let rate = spare - at_gain(to.clamp(least.min(most), most), K_SPEED).clamp(-ACCELERATION, ACCELERATION) * speed / G;
                    // The autothrottle is on its way to one end of the power.
                    let most_power = if managed { at.stop == Some(Stop::Most) } else { pilot.throttle >= 1.0 };
                    let short = if let Some(most) = ap.capture {
                        // It does not level off at the cost of an airspeed
                        // out of its range.
                        let level = levelling(lacks, most);
                        let kept = within(level) - level;
                        if kept.abs() < POWERED {
                            None
                        } else if kept > 0.0 {
                            Some(if managed { Short::Fast } else { Short::Drag })
                        } else {
                            Some(if managed || most_power { Short::Slow } else { Short::Power })
                        }
                    } else if lacks > 0.0 && spare < (if rate < 0.0 { 3.0 * POWERED } else { POWERED }) && (most_power || !managed) {
                        Some(if most_power { Short::Unable } else { Short::Power })
                    } else if lacks < 0.0 && spare > -(if rate > 0.0 { 3.0 * POWERED } else { POWERED }) && !managed && pilot.throttle > 0.0 {
                        Some(Short::Drag)
                    } else if to < least - SPEED_OVER {
                        Some(Short::Slow)
                    } else {
                        (to > most + SPEED_OVER).then_some(Short::Fast)
                    };
                    ap.short_for = if short.is_some() { (ap.short_for + UPDATE).min(SHORT_FOR) } else { 0.0 };
                    ap.short = short.filter(|_| ap.short_for >= SHORT_FOR);
                    // Never away from the altitude.
                    (if lacks > 0.0 { rate.max(0.0) } else { rate.min(0.0) }, ((rate - ap.asked.unwrap_or(climb)).abs() / CHANGE_TIME / G).clamp(BRISK, MOST) * turn.cos().powi(6))
                }
            };
            // By the climb it has, not the one it goes to.
            let fast = ap.asked.map_or(rate.abs(), |v| v * lacks.signum());
            let most = (fast / CHANGE_TIME / G).clamp(CAPTURE, MOST);
            ap.capture = ap.capture.or(Some(most).filter(|_| ap.armed && fast >= levelling(lacks, most).abs()));
            // It keeps up with the level-off, which slows down at `most`.
            Some(ap.capture.map_or((within(rate), gently), |most| (within(powered(levelling(lacks, most))), 1.25 * most)))
        }
        // In ALT it holds the altitude, but not at the cost of the least
        // airspeed or the most.
        (None, None) if managed => {
            let held = within(climb_wanted);
            (held != climb_wanted).then_some((held, CAPTURE))
        }
        (None, None) => None,
    };
    let asked = goal.map(|(goal, gently)| {
        // Engaged in a dive, it does not end that gently.
        let usual = speed * SLOPE.sin();
        // Where the power is still to come it begins at the climb it has.
        let level = if at.end.is_some() { 0.0 } else { goal };
        let before = ap.asked.unwrap_or(climb.clamp((goal - usual).min(level), (goal + usual).max(level)));
        let to = |goal: f64, most: f64| before + (goal - before).clamp(-most * G * UPDATE, most * G * UPDATE);
        let asked = to(goal, gently);
        // An airspeed that leaves its range does not wait for that.
        let kept = within(asked);
        if kept == asked { asked } else { to(kept, KEEPING) }
    });
    ap.building = goal.zip(asked).filter(|((goal, _), asked)| matches!(ap.changing, Some(Climb::Flc(_))) && (goal - asked).abs() > TAKEN_UP).map(|(_, asked)| (asked - ap.asked.unwrap_or(climb)) / UPDATE);
    climb_wanted = asked.unwrap_or(climb_wanted);
    ap.short = ap.short.filter(|_| matches!(ap.changing, Some(Climb::Flc(_))) && ap.armed && along.is_none());
    // There: ALT.
    let there = ap.armed && lacks.abs() < CAPTURE * G / (K_ALT * K_ALT) && climb.abs() < 2.0 * CLIMB;
    let changing = ap.changing.filter(|_| along.is_none() && !there);
    // Where the power cannot hold that, once the stall protection has
    // lowered the nose: the climb the power gives at a steady speed.
    // More would only slow it into the protection again. Amber until the
    // power suffices. The autothrottle gives that power itself.
    let short = !managed && ap.alerted(s.time) && sustains < climb_wanted;
    if short {
        climb_wanted = sustains;
        ap.alert = Some(s.time + LIMITED);
    }
    let off = (climb - climb_wanted).abs();
    let n = r.load_factor();
    let hold = (HOLD_LOAD_FACTOR.0 / turn.cos(), HOLD_LOAD_FACTOR.1 / turn.cos());
    let gentle = (hold.0..=hold.1).contains(&n);
    let steady = if ap.steady { tilt.abs() < UPSET_BANK && off < UPSET_VS } else { tilt.abs() < STEADY_BANK && off < STEADY_VS && gentle };
    let path = (climb / inertial).clamp(-1.0, 1.0).asin();
    let level = pitch.cos() * cos_bank;
    // Half a g under what the attitude carries, never a push.
    let firm = ((level - 0.5).clamp(0.0, LOAD_FACTOR.0), between(LOAD_FACTOR.1 * (MOST_BANK.cos() / turn.cos()).max(1.0), FAR_LOAD_FACTOR, FAR_PATH, path));
    let (rate_limit, loads) = if steady { (HOLD_PITCH_RATE, hold) } else { (between(PITCH_RATE, FAR_PITCH_RATE, FAR_PATH, path), firm) };

    // Pitch: the flight path that climb needs, at most `rate_limit`,
    // within the load factors; banked steeply, not at all until the
    // wings come up.
    let path_wanted = (climb_wanted / inertial).clamp(-1.0, 1.0).asin();
    let (gain, path) = if still { (K_LEVELLING, (ahead / inertial).clamp(-1.0, 1.0).asin()) } else { (K_PITCH, path) };
    let pitch_rate = (gain * (path_wanted - path)).clamp(-rate_limit, rate_limit);
    let upright = ((cos_bank - 0.5) / 0.3).clamp(0.0, 1.0);
    let mut q_wanted = upright * (pitch_rate + r_ * sin_bank) / cos_bank.max(0.5);
    q_wanted = q_wanted.clamp(G * (loads.0 - level) / speed, G * (loads.1 - level) / speed);
    // And as the load factor is, which the angle of attack builds
    // behind the pitch rate: no more pull once at the limit.
    q_wanted = q_wanted.clamp(q + 2.0 * G * (firm.0 - n) / speed, q + 2.0 * G * (firm.1 - n) / speed);
    // Never into the stall: where the wing's flow begins to go, the nose
    // comes down.
    let flow = wing_flow(ac, &r.evaluation);
    let mut ap = Autopilot { altitude: Some(if along.is_some() { altitude } else { held }), levelling: still, steady, changing, capture: ap.capture.filter(|_| changing.is_some()), now: Some((altitude, climb)), asked, spare: Some(spare), ..ap };
    if flow < PROTECT {
        q_wanted = q_wanted.min(-K_PROTECT * (PROTECT - flow));
        ap.pressed = (ap.pressed + UPDATE).min(1.0);
        if ap.pressed >= PRESSED {
            ap.alert = Some(s.time + LIMITED);
        }
    } else {
        ap.pressed = (ap.pressed - UPDATE / 4.0).max(0.0);
    }
    ap.failing = if flow < FAIL { ap.failing + UPDATE } else { 0.0 };
    let stalled = sim::telemetry(ac, earth, s).stalled;
    if ap.failing >= FAIL_TIME || stalled {
        return (Autopilot::off(s.time), *pilot);
    }

    // Yaw: the turn rate of a coordinated turn at this bank, and the
    // ball in the middle.
    let r_wanted = (G * sin_bank * pitch.cos() - K_BALL * r.specific_force.y) / speed;

    // Each force: as it is, and what the angular acceleration wanted
    // lacks over how much a unit of force gives.
    let wanted = [K_Q * (q_wanted - q), K_P * (p_wanted - p), K_R * (r_wanted - r_)];
    let have = [r.angular_acceleration.y, r.angular_acceleration.x, r.angular_acceleration.z];
    let step = FORCE_RATE * UPDATE;
    let mut force = ap.force;
    for axis in 0..3 {
        let change = (wanted[axis] - have[axis]) / ap.effect[axis].max(LEAST_EFFECT);
        force[axis] = (force[axis] + change.clamp(-step, step)).clamp(-1.0, 1.0);
    }
    if pilot.yaw != 0.0 {
        force[2] = pilot.yaw;
    }
    let ap = trimmed(ac, &Autopilot { force, worked: Some(s.time), ..ap }, force, pilot, dt);
    (ap, with(force, ap.trims()))
}

/// The trims `dt` on: each force it holds run off into its axis's trim,
/// at `TRIM_RATE` at most, where the aircraft has that trim in the
/// cockpit. Where it has not (the 172S's aileron and rudder) the force
/// stays held. Not the rudder's while the pilot's foot is on a pedal:
/// that force is the pilot's.
fn trimmed(ac: &Aircraft, ap: &Autopilot, force: [f64; 3], pilot: &Controls, dt: f64) -> Autopilot {
    let run = |axis: usize, trim: f64, has: bool| {
        // The trim that gives what the force gives; nothing where the
        // trim does nothing measurable, or the other way to the force.
        let ratio = ap.effect[axis] / ap.trim_effect[axis];
        let wanted = if ratio.is_finite() && ratio > 0.0 { force[axis] * ratio } else { 0.0 };
        if has { (trim + (K_TRIM * wanted).clamp(-TRIM_RATE, TRIM_RATE) * dt).clamp(-input::TRIM_RANGE, input::TRIM_RANGE) } else { trim }
    };
    let cockpit = |t: Option<sim::aircraft::Trimmer>| t.is_some_and(|t| t.cockpit.is_some());
    Autopilot {
        trim: run(0, ap.trim, true),
        roll_trim: run(1, ap.roll_trim, cockpit(ac.lateral_trim.aileron)),
        yaw_trim: run(2, ap.yaw_trim, cockpit(ac.lateral_trim.rudder) && pilot.yaw == 0.0),
        ..*ap
    }
}
