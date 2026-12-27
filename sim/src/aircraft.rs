//! Aircraft description: what an aircraft's built flight model file
//! holds (`Description`), and the same made ready to fly (`Aircraft`).
//!
//! The file is JSON, written by the build from an aircraft's
//! `airframe.toml` (the geometry) and `flight.toml` (everything
//! geometry cannot give); `assets/aircraft/README.md` is its contract.
//! Everything is SI and radians, in body axes: x forward, y right, z
//! down, from the centre of gravity of the reference loading.

use std::collections::BTreeMap;

use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};

use crate::armament::{Armament, Guns};
use crate::controls::ControlSystem;
use crate::damage::{PARTS, Part};
use crate::jet::{MAX_JETS, Mounted};
use crate::fuel::Tank;
use crate::helicopter::Helicopter;
use crate::loading::{self, Loading, Loads, PointMass};
use crate::propulsion::{Engine, Propeller, Rotor};
use crate::section::{Flap, Planform, Section};
use crate::solid::Skeleton;
use crate::structure::Structure;
use crate::vortex::{Horseshoe, induced};

/// The most strips an aircraft may have. The simulation's state holds a
/// few numbers per strip and is a fixed size.
pub const MAX_STRIPS: usize = 32;

/// The most controls on a strip: a slat, a flap and a spoiler.
pub const STRIP_CONTROLS: usize = 3;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Description {
    pub name: String,
    /// kg, at the reference loading.
    pub mass: f64,
    /// kg m^2 about the centre of gravity.
    pub inertia: Inertia,
    /// Reference dimensions, for coefficients: nothing is computed from them.
    pub wing_area: f64,
    pub wing_span: f64,
    pub chord: f64,
    /// Where the origin of the manufacturer's stations is, so that a
    /// loading given as a station can be turned into a shift of the
    /// centre of gravity.
    pub datum: DVec3,
    pub sections: BTreeMap<String, Section>,
    /// How each control's surfaces behave, by input.
    pub flaps: BTreeMap<Input, Flap>,
    pub strips: Vec<StripDescription>,
    pub bodies: Vec<Body>,
    pub aero: Aero,
    /// A propeller and the engine that turns it: both or neither. The engine
    /// of a helicopter turns its rotors instead.
    #[serde(default)]
    pub propeller: Option<Propeller>,
    #[serde(default)]
    pub engine: Option<Engine>,
    /// The rotors of a helicopter, whose reference area is their disc's and
    /// whose reference span is its diameter.
    #[serde(default)]
    pub helicopter: Option<crate::helicopter::Description>,
    /// Turbojets, up to `MAX_JETS`, from the left to the right.
    #[serde(default)]
    pub jets: Vec<Mounted>,
    /// The flight controls: what the pilot holds, its gearing, the
    /// surfaces' hinge moments and what drives them. See `controls`.
    pub controls: ControlSystem,
    /// Where the ailerons and the rudder sit with the pilot's hands and
    /// feet off: their tabs, rigging and trims. None of it: centred.
    #[serde(default)]
    pub lateral_trim: LateralTrim,
    /// Where the flaps and the trims are for a take-off.
    pub takeoff_trim: TakeoffTrim,
    /// What the airframe bears; without it no load breaks the aircraft.
    #[serde(default)]
    pub structure: Option<Structure>,
    #[serde(default)]
    pub pilot: Pilot,
    /// Seconds the flaps take over their whole travel.
    pub flap_time: f64,
    /// Retractable landing gear: seconds for it to go up or down. None
    /// for fixed gear.
    #[serde(default)]
    pub gear_time: Option<f64>,
    /// Seconds an airbrake takes to extend fully. None for no airbrake.
    #[serde(default)]
    pub airbrake_time: Option<f64>,
    /// The part of the airbrake's travel that it has in flight. The rest
    /// raises the ground spoilers, with weight on the wheels.
    #[serde(default = "one")]
    pub airbrake_flight: f64,
    /// Where the slats are for each flap position, both 0 to 1: straight
    /// lines between. Empty for none.
    #[serde(default)]
    pub slats: Vec<[f64; 2]>,
    /// Slats that the air opens, in place of `slats`.
    #[serde(default)]
    pub free_slats: Option<FreeSlats>,
    /// How far both ailerons hang down with the flaps up and with them all
    /// the way down, rad: straight between.
    #[serde(default)]
    pub aileron_droop: [f64; 2],
    /// The flap lever's detents, from up to full, as the cockpit names
    /// them. Empty: four, evenly spaced.
    #[serde(default)]
    pub flap_positions: Vec<FlapPosition>,
    /// The deceleration, m/s^2, that each setting of the autobrake holds,
    /// from the lowest. Empty for none.
    #[serde(default)]
    pub autobrake: Vec<f64>,
    pub contacts: Vec<Contact>,
    pub hull: Hull,
    /// What can be loaded where, and the limits: see `loading`. An
    /// aircraft without it flies at its reference loading only.
    #[serde(default)]
    pub loading: Option<Loading>,
    /// What it can be armed with, its usual armament first: see
    /// `armament`.
    #[serde(default)]
    pub armaments: Vec<Armament>,
    /// Which of them it carries, and is in the mass, the inertia and the
    /// loading's empty aircraft: see `Aircraft::armed`.
    #[serde(default)]
    pub fitted: Option<usize>,
}

impl Description {
    /// The flap lever's detents, from up to full: `(name, position)`.
    pub fn named_flaps(&self) -> Vec<(String, f64)> {
        match self.flap_positions.as_slice() {
            [] => (0..=3).map(|i| f64::from(i) / 3.0).map(|at| (format!("{:.0}%", at * 100.0), at)).collect(),
            named => named.iter().map(|p| (p.name.clone(), p.at)).collect(),
        }
    }

    /// The flap lever's position that the cockpit calls `name`, 0 to 1.
    pub fn flap_position(&self, name: &str) -> Option<f64> {
        self.named_flaps().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, at)| at)
    }
}

/// The pilot, as the load on the aircraft meets them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pilot {
    /// Where the pilot's eye is, body axes, m, from the airframe's `[panel]`.
    pub eye: DVec3,
    /// How many g more than a relaxed person the pilot bears before the sight
    /// goes, by a g-suit and by straining.
    pub bears: f64,
}

/// Leading-edge slats on rollers, one length to each wing, with nothing
/// between the two: the suction on the nose of a wing pulls its own slat out
/// (G. V. Lachmann, "Boundary Layer and Flow Control", 1961, volume 1). That
/// suction goes with the local angle of attack and with what the flaps
/// behind add to it (`FlapEffect::nose`), both over the slat's length.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FreeSlats {
    /// The angle, rad, where a slat leaves the wing, and the one where it is
    /// all the way out.
    pub leaves: f64,
    pub out: f64,
    /// Seconds for the whole way.
    pub time: f64,
    /// The dynamic pressure, Pa, below which the air does not move it: its
    /// weight and the friction of its rollers hold it.
    pub least_pressure: f64,
}

impl FreeSlats {
    /// Where a slat goes, 0 in to 1 out, for the angle at the nose.
    pub fn target(&self, nose: f64) -> f64 {
        ((nose - self.leaves) / (self.out - self.leaves)).clamp(0.0, 1.0)
    }
}

/// A detent of the flap lever.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlapPosition {
    pub name: String,
    /// The flaps there, 0 up to 1 full.
    pub at: f64,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Inertia {
    pub xx: f64,
    pub yy: f64,
    pub zz: f64,
    /// Product of inertia: positive when the nose-down, tail-up principal
    /// axis convention of the textbooks applies (I_xz = sum of m x z).
    pub xz: f64,
    /// The other two, sums of m x y and m y z: zero for an aircraft that
    /// is loaded alike on both sides.
    #[serde(default)]
    pub xy: f64,
    #[serde(default)]
    pub yz: f64,
}

impl Inertia {
    pub fn from_matrix(m: DMat3) -> Inertia {
        Inertia { xx: m.x_axis.x, yy: m.y_axis.y, zz: m.z_axis.z, xz: -m.x_axis.z, xy: -m.x_axis.y, yz: -m.y_axis.z }
    }

    pub fn matrix(&self) -> DMat3 {
        DMat3::from_cols(
            DVec3::new(self.xx, -self.xy, -self.xz),
            DVec3::new(-self.xy, self.yy, -self.yz),
            DVec3::new(-self.xz, -self.yz, self.zz),
        )
    }
}

/// The inputs that move surfaces. An aircraft's surfaces name the one
/// that drives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    Elevator,
    Aileron,
    Rudder,
    Flap,
    ElevatorTrim,
    /// Roll spoilers: the aileron command, for surfaces that only rise
    /// (their travel is one-sided) and behave as spoilers, not flaps.
    Spoiler,
    /// The same spoilers when they are the airbrake as well: the aileron
    /// command, and the airbrake's lever on both sides.
    FlightSpoiler,
    /// Spoilers that rise on the ground alone (`Airbrake::flight`).
    GroundSpoiler,
    /// Slats and other leading-edge devices: they follow the flaps
    /// (`Description::slats`) or the air (`Description::free_slats`).
    Slat,
}

pub const INPUTS: usize = 9;

/// Positions of the inputs, each -1 to 1 (0 to 1 for flaps), in the
/// sense of the aircraft's model: elevator and tab trailing edge down,
/// aileron roll right, rudder trailing edge left.
pub type Inputs = [f64; INPUTS];

/// Simulation-wide aerodynamic parameters that geometry does not give.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Aero {
    /// Chords of travel over which a strip's circulation follows its
    /// angle of attack: the growth of lift after a sudden change
    /// (Wagner's function reaches 90 % after about 6 chords; one time
    /// constant of 2 to 4 chords stands in for it).
    pub circulation_lag: f64,
    /// Multiplies the drag of every body. The bodies' own coefficients
    /// are handbook values for clean shapes; antennas, gaps, cooling and
    /// interference are in here.
    pub parasite_scale: f64,
    /// Multiplies the minimum profile drag of every surface section, for
    /// rivets, gaps and the roughness of a wing in service.
    pub profile_scale: f64,
    /// The sideslip that the fin meets over the aircraft's, with the loss
    /// of dynamic pressure, where a wind tunnel shows it. None: the
    /// formula of `Aircraft::sidewash`.
    #[serde(default)]
    pub sidewash: Option<f64>,
}

/// A hinged part of a strip.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct StripControl {
    pub input: Input,
    /// +1 or -1: how the input's sign maps to the part's.
    pub sense: f64,
    /// +1 if the part's positive deflection is trailing edge away from
    /// the strip's lift direction (trailing edge down, on a wing).
    pub sign: f64,
    /// Travel of the part, rad: `min` negative or zero.
    pub min: f64,
    pub max: f64,
    /// Chord of the part over the strip's chord.
    pub chord_fraction: f64,
    /// Fraction of the strip's span the part covers.
    pub span_fraction: f64,
}

impl StripControl {
    /// Deflection in the section's sense (positive adds lift), rad.
    pub fn deflection(&self, inputs: &Inputs) -> f64 {
        let travel = |s: f64| if s > 0.0 { s * self.max } else { -s * self.min };
        self.sign * match self.input {
            // Both commands raise it, no farther than it goes.
            Input::FlightSpoiler => {
                let up = if self.max > -self.min { self.max } else { self.min };
                (travel(inputs[Input::Aileron as usize] * self.sense) + inputs[self.input as usize] * up).clamp(self.min, self.max)
            }
            input => travel(inputs[input as usize] * self.sense),
        }
    }
}

/// One spanwise strip of a lifting surface.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StripDescription {
    /// The surface it belongs to; strips of one surface are neighbours.
    pub surface: String,
    pub section: String,
    /// Ends of its quarter-chord line. For every strip of a surface the
    /// line runs the same way.
    pub a: DVec3,
    pub b: DVec3,
    /// Mean chord, m.
    pub chord: f64,
    /// Unit vector from leading to trailing edge, incidence included.
    pub chord_dir: DVec3,
    pub controls: Vec<StripControl>,
    /// The surface's effective aspect ratio over its geometric one, for
    /// the lifting-surface correction: 1 for a surface with both tips
    /// free, more for one whose root is against a body.
    #[serde(default = "one")]
    pub aspect_factor: f64,
}

fn one() -> f64 {
    1.0
}

/// Something that only has drag: a fuselage, a wheel, a strut.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Body {
    pub name: String,
    /// Where its drag acts.
    pub at: DVec3,
    /// Areas seen from ahead, from the side and from above, m^2.
    pub areas: DVec3,
    /// Drag coefficients on those areas: the first for flow along the
    /// body's x axis, the other two for flow across it.
    pub drag: DVec3,
    /// Volume, m^3, for the unstable moment of a slender body at an
    /// angle to the flow (Munk, NACA Report 184, 1924):
    /// M = factor rho volume (V . x)(V x x). Zero for none.
    #[serde(default)]
    pub volume: f64,
    /// (k2 - k1) of Munk's theory, 0.8 to 0.95 for fuselage shapes, less
    /// what the real body loses to separation at its tail.
    #[serde(default)]
    pub munk_factor: f64,
    /// The side force of a body whose flow separates along its tail, and
    /// what the wing adds to it. None: the couple alone.
    #[serde(default)]
    pub side_force: Option<SideForce>,
    /// The body as a line of circles, for the flow it pushes aside:
    /// `[x, y, z, radius]`, front to back. Empty for none.
    #[serde(default)]
    pub profile: Vec<[f64; 4]>,
    /// Gear that retracts: its drag goes with the gear's extension.
    #[serde(default)]
    pub retracts: bool,
    /// The wave drag of the aircraft's volume, put on its fuselage. None
    /// for an aircraft that stays below its critical Mach number.
    #[serde(default)]
    pub wave: Option<Wave>,
    /// An airbrake: its drag goes with the airbrake's extension.
    #[serde(default)]
    pub airbrake: bool,
    /// A radiator with a flap behind it. None for a body without one.
    #[serde(default)]
    pub cooling: Option<Cooling>,
}

/// The flap behind a radiator, set as the engine needs it. The air that has
/// to go through is as the power, and what drives it through the opening is
/// the root of the dynamic pressure: open in a climb, and almost shut at a
/// high speed. The coolant's temperature is left out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cooling {
    /// The dynamic pressure at which the rated power needs it fully open, Pa.
    pub pressure: f64,
    /// The opening that is left with the flap shut, over the full one.
    pub shut: f64,
    /// What the open flap adds to the drag, over that of the body's own.
    pub drag: f64,
    /// Seconds for the whole way.
    pub time: f64,
}

impl Cooling {
    /// How far the flap is open, 0 to 1, at a share of the rated power.
    pub fn opening(&self, power: f64, qbar: f64) -> f64 {
        let need = power.max(0.0) * (self.pressure / qbar.max(1.0)).sqrt();
        ((need - self.shut) / (1.0 - self.shut)).clamp(0.0, 1.0)
    }
}

/// The drag of the shock waves that an aircraft's volume makes near and
/// above the speed of sound.
///
/// Above Mach 1.2 it is the least that a body of its length and largest
/// cross-section can have (Sears and Haack: D / q = 9 pi / 2 (A / l)^2),
/// times how much worse the aircraft is than that body, and falls with the
/// Mach number: Raymer, "Aircraft Design: A Conceptual Approach", 2nd
/// edition, equations 12.45 and 12.46. It rises from nothing at the
/// critical Mach number, half of it there at Mach 1 (the same, figure
/// 12.32).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Wave {
    /// The aircraft's largest cross-section, the intakes' air left out,
    /// m^2, and its length without its parts of constant cross-section, m.
    pub section: f64,
    pub length: f64,
    /// Drag over the Sears-Haack body's: 1.8 to 2.2 for a supersonic
    /// fighter, 1.4 for one blended with great care.
    pub excess: f64,
    pub critical_mach: f64,
    /// Sweep of the wing's leading edge, rad.
    pub sweep: f64,
}

impl Wave {
    /// Drag over dynamic pressure, m^2.
    pub fn area(&self, mach: f64) -> f64 {
        let ideal = 4.5 * std::f64::consts::PI * (self.section / self.length).powi(2);
        let rise = crate::section::smooth(mach, self.critical_mach, 2.0 - self.critical_mach);
        let fall = 0.386 * (mach - 1.2).max(0.0).powf(0.57) * (1.0 - std::f64::consts::PI * self.sweep.to_degrees().powf(0.77) / 100.0);
        self.excess * ideal * rise * (1.0 - fall)
    }
}

/// A body's side force in a sideslip. Potential flow gives a closed body
/// a couple and no force, but the flow leaves the tail, whose share of
/// the couple is a force there; a wing off the body's centre line adds
/// more. C. H. Wolowicz and R. B. Yancey, NASA TN D-6946 (1972), section
/// 4.1.2; tools/aircraft/build_flight.py works both numbers out.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SideForce {
    /// Force per dynamic pressure and radian of sideslip, m^2.
    pub area: f64,
    /// Where it acts.
    pub at: DVec3,
}

/// The trims of the ailerons and the rudder: where each surface's own
/// hinge moment is zero. See `controls`.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct LateralTrim {
    #[serde(default)]
    pub aileron: Option<Trimmer>,
    #[serde(default)]
    pub rudder: Option<Trimmer>,
    /// The right wing's incidence less the left's, rad, as the rigging
    /// of the wings sets it (the eccentric bushings at a Cessna's rear
    /// spar): positive rolls left. Each wing is turned by half of it
    /// about the body's y axis. None: the wings are not rigged that way.
    #[serde(default)]
    pub wing_incidence: Option<f64>,
}

/// Where the flaps and the trims are set for a take-off, each trim as
/// `Controls` has it, -1 to 1: nose up, right wing down and nose right. A
/// trim that the cockpit has is given, and no other.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakeoffTrim {
    /// The name of the flap lever's position (`Aircraft::flap_positions`).
    pub flaps: String,
    pub pitch: f64,
    #[serde(default)]
    pub roll: Option<f64>,
    #[serde(default)]
    pub yaw: Option<f64>,
}

impl TakeoffTrim {
    /// A `helicopter`'s trims set where each control rests.
    fn check(&self, trims: &LateralTrim, helicopter: bool) -> Result<(), String> {
        let fitted = |t: Option<Trimmer>| helicopter || t.is_some_and(|t| t.cockpit.is_some());
        for (name, given, fitted) in [("roll", self.roll, fitted(trims.aileron)), ("yaw", self.yaw, fitted(trims.rudder))] {
            if given.is_some() != fitted {
                return Err(format!("takeoff_trim: `{name}` goes with a cockpit trim in lateral_trim, and only with one"));
            }
        }
        if [Some(self.pitch), self.roll, self.yaw].into_iter().flatten().any(|t| !(-1.0..=1.0).contains(&t)) {
            return Err("takeoff_trim: a trim goes from -1 to 1".into());
        }
        Ok(())
    }
}

/// What sets where a surface sits hands off: a trim tab it floats
/// against, or a trim that moves its neutral itself.
///
/// Its position is an angle, rad, in the sense of the control it trims:
/// positive trims roll right (an aileron's) or nose right (a rudder's).
/// The surface then sits at `gearing` times it, also in that sense: the
/// aileron's angle is the right aileron's, up. A tab is moved against
/// the surface's travel, and the surface floats where their hinge
/// moments cancel: the gearing is Ch_tab / Ch_delta, about 1 for a tab
/// of a fifth of the surface's chord. A trim that moves the neutral of
/// a powered or spring-loaded control has a gearing of 1.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Trimmer {
    pub gearing: f64,
    /// Its ground setting, rad: a fixed tab bent on the ground, or the
    /// rigging of the control's neutral, set so that the aircraft flies
    /// hands off in the condition it is rigged for.
    #[serde(default)]
    pub rig: f64,
    /// A trim in the cockpit: how far it moves the trimmer from its
    /// rigging at the trim's two ends, rad, [at -1, at +1] of the
    /// control's trim. None: no cockpit trim.
    #[serde(default)]
    pub cockpit: Option<[f64; 2]>,
    /// The most the trimmer can move either way, rad: [least, most].
    pub travel: [f64; 2],
    /// A device that trims by itself, with power and speed.
    #[serde(default)]
    pub aid: Option<TrimAid>,
    /// A damper that works through the trimmer's actuator: with its switch
    /// off the cockpit's trim is dead too.
    #[serde(default)]
    pub damper: Option<Damper>,
}

/// Turns the surface against a rate of rotation, less the part of it that
/// lasts: a steady turn is left alone.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Damper {
    /// The time constant with which it forgets a lasting rate, s.
    pub washout: f64,
    /// Rad for each rad/s, by impact pressure, Pa: straight lines between,
    /// and held at the ends.
    pub gain: [[f64; 2]; 6],
}

impl Damper {
    pub fn gain(&self, impact: f64) -> f64 {
        let after = self.gain.iter().position(|g| g[0] > impact).unwrap_or(self.gain.len());
        if after == 0 || after == self.gain.len() {
            return self.gain[after.saturating_sub(1)][1];
        }
        let ([p0, g0], [p1, g1]) = (self.gain[after - 1], self.gain[after]);
        g0 + (g1 - g0) * (impact - p0) / (p1 - p0)
    }
}

/// An automatic trim that moves the trimmer by `per_torque` rad for
/// each m^3 of the engine's torque over the dynamic pressure: the yaw of
/// a propeller grows with its torque, and the rudder's authority with
/// the dynamic pressure. Below `least_pressure`, Pa, it takes that, and
/// with weight on the wheels it is off.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct TrimAid {
    pub per_torque: f64,
    pub least_pressure: f64,
}

impl Trimmer {
    /// Where the surface sits hands off, rad in the control's sense, for
    /// a cockpit trim of `trim` (-1 to 1), the aid's inputs and what the
    /// damper asks for, rad.
    pub fn surface(&self, trim: f64, torque: f64, qbar: f64, on_ground: bool, damping: f64) -> f64 {
        let t = trim.clamp(-1.0, 1.0);
        let cockpit = self.cockpit.map_or(0.0, |[low, high]| if t > 0.0 { t * high } else { -t * low });
        let aid = match self.aid {
            Some(aid) if !on_ground => aid.per_torque * torque / qbar.max(aid.least_pressure),
            _ => 0.0,
        };
        self.gearing * (self.rig + cockpit + aid + damping).clamp(self.travel[0], self.travel[1])
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Contact {
    pub name: String,
    pub pos: DVec3,
    pub stiffness: f64,
    pub damping: f64,
    pub mu_roll: f64,
    pub mu_side: f64,
    pub mu_brake: f64,
    pub steer_max: f64,
    /// The steering angle that a tiller gives at a walking pace, rad. It
    /// falls to `steer_max`, the pedals', at the speed of a take-off run.
    #[serde(default)]
    pub tiller: Option<f64>,
    pub max_compression: f64,
    /// Whether it is on one of the two skids that a helicopter stands on.
    #[serde(default)]
    pub skid: bool,
    /// Whether it retracts with the gear. It carries load only with the
    /// gear down and locked.
    #[serde(default)]
    pub retracts: bool,
    /// A two-stage strut's second stage: past this compression, m, the
    /// spring stiffens to `stiffness` (N/m) for the compression beyond.
    #[serde(default)]
    pub second_stage: Option<SecondStage>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SecondStage {
    pub from: f64,
    pub stiffness: f64,
}

impl Contact {
    /// The gear leg it is the wheel of. Another skid is on the fuselage: it
    /// has no brake, does not steer and does not retract.
    pub(crate) fn part(&self) -> Part {
        if self.skid || self.mu_brake > 0.0 || self.steer_max != 0.0 || self.retracts { Part::gear(self.pos.y) } else { Part::Fuselage }
    }

    /// The spring's force at a compression, N.
    pub fn spring(&self, compression: f64) -> f64 {
        match self.second_stage {
            Some(stage) if compression > stage.from => {
                self.stiffness * stage.from + stage.stiffness * (compression - stage.from)
            }
            _ => self.stiffness * compression,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hull {
    pub points: Vec<DVec3>,
}

/// A strip ready to evaluate.
#[derive(Clone, Copy, Debug)]
pub struct Strip {
    pub section: Section,
    /// Middle of the quarter-chord line: where the strip's forces act and
    /// its flow is measured.
    pub at: DVec3,
    pub horseshoe: Horseshoe,
    pub chord: f64,
    /// m^2.
    pub area: f64,
    /// Unit vectors: leading to trailing edge; the way positive lift
    /// goes in the strip's own axes; and the axis nose-up moments are
    /// about.
    pub chord_dir: DVec3,
    pub normal: DVec3,
    pub pitch_axis: DVec3,
    pub controls: [Option<StripControl>; STRIP_CONTROLS],
    /// How much circulation the strip loses to its own downwash, per unit
    /// of its circulation, at the steepest its lift curve gets.
    pub self_gain: f64,
    /// How much of the dynamic pressure of the air along the span adds to
    /// that along the chord once the flow has separated, 0 to 1. A square
    /// plate turned by 90 degrees is the same plate, so both count alike at
    /// an aspect ratio of 1; on a long wing only the flow square to the span
    /// counts (R. T. Jones, NACA Report 884, 1947). Between them it falls
    /// with the square of the aspect ratio; estimated.
    pub stubby: f64,
    /// How far behind the propeller's disc it is, and its offset from the
    /// shaft.
    pub behind_disc: f64,
    pub off_shaft: DVec3,
    /// The velocity that the fuselage adds at it, over the flow to the
    /// right. Only for the main wing.
    pub beside: DVec3,
    /// Whether the pitch control's surface is on this strip.
    pub pitch_surface: bool,
    /// Whether it is part of the main wing: the surface of largest area.
    pub main: bool,
    /// Whether it stands upright behind the main wing's trailing edge (a
    /// fin), where the sideslip is `Aircraft::sidewash` of the free
    /// stream's.
    pub behind_wing_upright: bool,
    /// The part of the aircraft it is on: see `damage`.
    pub part: Part,
}

/// An aircraft ready to fly.
#[derive(Clone, Debug)]
pub struct Aircraft {
    pub description: Description,
    pub name: String,
    pub mass: f64,
    /// Where the centre of gravity is, in the body axes of the reference
    /// loading's, m: zero as built, otherwise as loaded. Every position
    /// here is from the centre of gravity, so this is what the drawing
    /// needs to put the airframe where it is.
    pub cg: DVec3,
    pub inertia: DMat3,
    pub inertia_inverse: DMat3,
    pub wing_area: f64,
    pub wing_span: f64,
    pub chord: f64,
    pub strips: Vec<Strip>,
    /// `influence[i * n + j]`: velocity at strip i per unit circulation
    /// of strip j, for strips whose wake reaches i at once.
    pub influence: Vec<DVec3>,
    /// The same for strips well upstream of i, whose wake takes time to
    /// arrive.
    pub influence_delayed: Vec<DVec3>,
    /// Distance the wake travels between the two, m.
    pub wake_length: f64,
    /// Runs of neighbouring strips, as ranges of indices, whose mirror
    /// images in the ground are taken together as one horseshoe. The
    /// images are at least twice the height away, where the detail of
    /// the loading no longer shows, and there are far fewer of them to
    /// work out. Surfaces that stand upright have none.
    pub image_groups: Vec<(usize, usize)>,
    pub bodies: Vec<Body>,
    /// Whether each body's centre is in the slipstream, and how far
    /// behind the disc and off the shaft.
    pub body_wash: Vec<(f64, f64, DVec3)>,
    /// The pieces of each body from front to back for the flow across it:
    /// where each is, its share of the body's area, and the strip of the
    /// wing that runs through it. Their middle is the body's `at`. One for a
    /// body without circles.
    pub body_pieces: Vec<Vec<(DVec3, f64, Option<usize>)>>,
    /// What the sideslip at an upright surface behind the wing is of the
    /// free stream's: the sidewash of the wing and body and the loss of
    /// dynamic pressure there together, (1 + dσ/dβ) η_v, by the USAF
    /// DATCOM's correlation (section 5.2.1.1):
    ///
    ///     0.724 + 3.06 (S_v / S) / (1 + cos Λ) + 0.4 z_w / d + 0.009 A,
    ///
    /// S_v the upright surfaces' area, Λ their quarter-chord sweep, z_w
    /// the wing root's quarter chord below the body's centre line, d the
    /// body's depth there, A the wing's aspect ratio. 1 for an aircraft
    /// without a fuselage or a fin. Less the part that the vortices of the
    /// strips bring to the fin by themselves (`shed_sidewash`).
    pub sidewash: f64,

    pub aero: Aero,
    pub flaps: [Flap; INPUTS],
    /// `Rotor::absent` with no propeller.
    pub rotor: Rotor,
    pub engine: Option<Engine>,
    pub helicopter: Option<Helicopter>,
    pub jets: Vec<Mounted>,
    pub controls: ControlSystem,
    /// Travel of the pitch control's surface in the section's sense, rad.
    pub pitch_travel: (f64, f64),
    pub lateral_trim: LateralTrim,
    /// Where the flap lever is for a take-off, 0 to 1, with `takeoff_trim`.
    pub takeoff_flaps: f64,
    pub takeoff_trim: TakeoffTrim,
    pub structure: Option<Structure>,
    /// The ailerons' and the rudder's travel, rad, each way: what an
    /// input of 1 turns them by. Mean of the two ways where they differ.
    pub aileron_travel: f64,
    pub rudder_travel: f64,
    pub flap_time: f64,
    pub gear_time: Option<f64>,
    pub airbrake_time: Option<f64>,
    pub contacts: Vec<Contact>,
    pub hull: Hull,
    /// The part each hull point is on, the gear legs whose drag each body
    /// is, and the mass and the place of each part that can leave.
    pub hull_parts: Vec<Part>,
    pub body_legs: Vec<Vec<Part>>,
    pub part_masses: [PointMass; PARTS],
    /// The load that breaks each of `contacts`, N (`ground::bears`).
    pub bears: Vec<f64>,
    /// The points of the airframe that can lie on something.
    pub points: Vec<crate::wreck::Point>,
    /// The fuel tanks, in the order of the loading stations: see `fuel`.
    pub tanks: Vec<Tank>,
    /// The aircraft as it strikes things.
    pub skeleton: Skeleton,
}

/// The mean angle by which a surface's own vortices turn the flow down,
/// for each unit of its lift coefficient: the lifting-line equation of its
/// strips, solved for one angle of attack. The answer changes little with
/// the slope of the sections, so the slope is that of an elliptical wing.
fn own_downwash(strips: &[&Strip], aspect: f64) -> f64 {
    let slope = std::f64::consts::TAU;
    let gain = |to: &Strip, from: &Strip, own: bool| 0.5 * from.chord * induced(&from.horseshoe, to.at, own).dot(to.normal);
    let gains: Vec<Vec<f64>> = strips
        .iter()
        .enumerate()
        .map(|(i, to)| strips.iter().enumerate().map(|(j, from)| gain(to, from, i == j)).collect())
        .collect();
    // The strips settle on their lift as in flight, each at the rate that
    // its own downwash permits.
    let start = vec![slope * aspect / (aspect + 2.0); strips.len()];
    let lifts = (0..200).fold(start, |lifts, _| {
        gains
            .iter()
            .zip(&lifts)
            .enumerate()
            .map(|(i, (row, lift))| {
                let asked = slope * (1.0 + row.iter().zip(&lifts).map(|(g, l)| g * l).sum::<f64>());
                lift + 0.5 * (asked - lift) / (1.0 + slope * row[i].abs())
            })
            .collect()
    });
    let area: f64 = strips.iter().map(|s| s.area).sum();
    let mean = strips.iter().zip(&lifts).map(|(s, l)| s.area * l).sum::<f64>() / area;
    1.0 / mean - 1.0 / slope
}

/// Where a wing's tip begins, of its half span: it can break off there and
/// leave the rest.
const TIP: f64 = 0.6;

/// How far a gear leg's drag may be from its wheel along the aircraft, m.
const LEG: f64 = 1.0;

/// Strips to a mirror image.
const IMAGE_GROUP: usize = 3;

/// Nominal slipstream radius over the propeller's, between the disc
/// (1) and the fully contracted wake of a static propeller (0.71).
pub const SLIPSTREAM_RADIUS: f64 = 0.9;

/// Fraction of the segment a-b that lies within `radius` of a line
/// through `origin` along `axis`.
pub fn fraction_inside(a: DVec3, b: DVec3, origin: DVec3, axis: DVec3, radius: f64) -> f64 {
    let off = |p: DVec3| {
        let r = p - origin;
        r - axis * r.dot(axis)
    };
    let (p, d) = (off(a), off(b) - off(a));
    // |p + t d|^2 = radius^2.
    let (qa, qb, qc) = (d.length_squared(), 2.0 * p.dot(d), p.length_squared() - radius * radius);
    if qa < 1e-12 {
        return if qc < 0.0 { 1.0 } else { 0.0 };
    }
    let disc = qb * qb - 4.0 * qa * qc;
    if disc <= 0.0 {
        return 0.0;
    }
    let root = disc.sqrt();
    let (t0, t1) = ((-qb - root) / (2.0 * qa), (-qb + root) / (2.0 * qa));
    (t1.min(1.0) - t0.max(0.0)).max(0.0)
}

/// The points across a strip at which the flow round the fuselage is taken.
const BESIDE_POINTS: usize = 32;

/// The sidewash at the upright surfaces behind the main wing, over the
/// sideslip, from the lift that the flow round the fuselage gives the wing
/// (`Strip::beside`): the vortices that this lift sheds pass the fin. The
/// lifting line's equations at a small angle, solved by repetition.
fn shed_sidewash(strips: &[Strip], influence: &[DVec3], influence_delayed: &[DVec3]) -> f64 {
    let n = strips.len();
    let wing: Vec<usize> = (0..n).filter(|&i| strips[i].main).collect();
    let gain = |i: usize| 0.5 * strips[i].chord * strips[i].section.steepest();
    let upwash = |i: usize| strips[i].beside.dot(strips[i].normal);
    let circulation = (0..100).fold(vec![0.0; n], |mut c, _| {
        for &i in &wing {
            let others: f64 = wing.iter().filter(|&&j| j != i).map(|&j| influence[i * n + j].dot(strips[i].normal) * c[j]).sum();
            c[i] = gain(i) * (upwash(i) + others) / (1.0 - gain(i) * influence[i * n + i].dot(strips[i].normal));
        }
        c
    });
    let (area, sum) = strips.iter().enumerate().filter(|(_, s)| s.behind_wing_upright).fold((0.0, 0.0), |(area, sum), (i, s)| {
        let side: f64 = wing.iter().map(|&j| (influence[i * n + j] + influence_delayed[i * n + j]).y * circulation[j]).sum();
        (area + s.area, sum + side * s.area)
    });
    if area > 0.0 { sum / area } else { 0.0 }
}

impl Aircraft {
    /// Where the slats of the left and the right wing are.
    pub fn slats(&self, s: &crate::state::State) -> [f64; 2] {
        if self.description.free_slats.is_some() { s.slats } else { [self.slats_with_flaps(s.flap); 2] }
    }

    /// How far the ailerons hang down with the flaps at `flap`, rad.
    pub fn aileron_droop(&self, flap: f64) -> f64 {
        let [up, down] = self.description.aileron_droop;
        up + (down - up) * flap
    }

    /// Where the slats that the lever works are with the flaps at `flap`.
    pub fn slats_with_flaps(&self, flap: f64) -> f64 {
        let table = &self.description.slats;
        let after = table.iter().position(|p| p[0] > flap).unwrap_or(table.len());
        match (after.checked_sub(1).map(|i| table[i]), table.get(after)) {
            (Some([x0, y0]), Some(&[x1, y1])) => y0 + (y1 - y0) * (flap - x0) / (x1 - x0),
            (Some([_, y]), None) => y,
            (None, Some(&[_, y])) => y,
            (None, None) => 0.0,
        }
    }

    /// `Description::flap_positions`.
    pub fn flap_positions(&self) -> Vec<(String, f64)> {
        self.description.named_flaps()
    }

    /// `Description::flap_position`.
    pub fn flap_position(&self, name: &str) -> Option<f64> {
        self.description.flap_position(name)
    }

    pub fn from_json(text: &str) -> Result<Aircraft, String> {
        let description: Description = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if let Some(l) = &description.loading {
            loading::validate(l, description.mass)?;
        }
        Aircraft::new(description)
    }

    pub fn new(d: Description) -> Result<Aircraft, String> {
        let n = d.strips.len();
        if n > MAX_STRIPS {
            return Err(format!("{n} strips; at most {MAX_STRIPS}"));
        }
        if d.contacts.len() > crate::ground::MAX_CONTACTS {
            return Err(format!("{} contacts; at most {}", d.contacts.len(), crate::ground::MAX_CONTACTS));
        }
        let section = |name: &str| d.sections.get(name).copied().ok_or(format!("no section named {name:?}"));
        if usize::from(d.propeller.is_some()) + usize::from(d.helicopter.is_some()) != usize::from(d.engine.is_some()) {
            return Err("an engine needs a propeller or a helicopter's rotors, and each of them an engine".into());
        }
        if d.jets.len() > MAX_JETS {
            return Err(format!("{} jets; at most {MAX_JETS}", d.jets.len()));
        }
        d.jets.iter().try_for_each(|j| j.engine.check())?;
        let rotor = match &d.propeller {
            Some(p) => Rotor::new(p, section(&p.section)?)?,
            None => Rotor::absent(),
        };
        let helicopter = d.helicopter.as_ref().map(|h| Helicopter::new(h, &section)).transpose()?;
        let fuselage = d.bodies.iter().find(|b| !b.profile.is_empty());

        let mut flaps = [Flap { effectiveness: 1.0, saturation: 1.0, stall_shift: 0.0, drag: 0.0, stall_delay: 0.0, area: None, reversal: None }; INPUTS];
        for (input, flap) in &d.flaps {
            flaps[*input as usize] = *flap;
        }

        let behind = |p: DVec3| {
            let r = p - rotor.hub;
            let along = -r.dot(rotor.axis);
            (along, r + rotor.axis * along)
        };
        let strips = d
            .strips
            .iter()
            .map(|s| {
                if s.controls.len() > STRIP_CONTROLS {
                    return Err(format!("a strip of {} has more than {STRIP_CONTROLS} controls", s.surface));
                }
                if let Some(c) = s.controls.iter().find(|c| !d.flaps.contains_key(&c.input)) {
                    return Err(format!("no [flaps] entry for {:?}", c.input));
                }
                let span = s.b - s.a;
                let chord_dir = s.chord_dir.normalize();
                let normal = chord_dir.cross(span).normalize();
                let at = 0.5 * (s.a + s.b);
                let (behind_disc, off_shaft) = behind(at);
                // The fuselage's circle at a point's station, if it is
                // alongside the fuselage.
                let circle = |at: DVec3| {
                    let p = &fuselage?.profile;
                    let i = p.windows(2).position(|w| at.x <= w[0][0] && at.x >= w[1][0])?;
                    let t = (at.x - p[i][0]) / (p[i + 1][0] - p[i][0]);
                    let lerp = |k: usize| p[i][k] + t * (p[i + 1][k] - p[i][k]);
                    Some((DVec3::new(0.0, lerp(1), lerp(2)), lerp(3)))
                };
                // The mean over the strip's width: the flow is strongest at
                // the fuselage's side, and a strip can reach from the centre
                // line to well outside.
                let beside = (0..BESIDE_POINTS)
                    .map(|n| s.a + span * ((n as f64 + 0.5) / BESIDE_POINTS as f64))
                    .filter_map(|p| circle(p).map(|(centre, radius)| crate::aero::beside_body(p, centre, radius)))
                    .sum::<DVec3>()
                    / BESIDE_POINTS as f64;
                let mut controls = [None; STRIP_CONTROLS];
                for (slot, c) in controls.iter_mut().zip(&s.controls) {
                    *slot = Some(*c);
                }
                Ok(Strip {
                    section: section(&s.section)?,
                    at,
                    horseshoe: Horseshoe {
                        a: s.a,
                        b: s.b,
                        downstream: DVec3::NEG_X,
                        // Small against the strip's width, so that the
                        // strip's own trailing vortices act in full at
                        // its middle; it only keeps a control point that
                        // lies on another surface's wake finite.
                        core: 0.05 * span.length(),
                    },
                    chord: s.chord,
                    area: s.chord * chord_dir.cross(span).length(),
                    chord_dir,
                    normal,
                    pitch_axis: normal.cross(chord_dir),
                    controls,
                    self_gain: 0.0,
                    stubby: 0.0,
                    behind_disc,
                    off_shaft,
                    beside,
                    pitch_surface: s.controls.iter().any(|c| c.input == Input::Elevator),
                    main: false,
                    behind_wing_upright: false,
                    part: Part::Fuselage,
                })
            })
            .collect::<Result<Vec<Strip>, String>>()?;
        // The main wing is the surface with the most area. A helicopter has
        // none.
        let mut areas: BTreeMap<&str, f64> = BTreeMap::new();
        for (s, strip) in d.strips.iter().zip(&strips) {
            *areas.entry(s.surface.as_str()).or_default() += strip.area;
        }
        let area_of = |surface: &str| areas[surface];
        let planform = |s: &StripDescription| -> Planform {
            let on: Vec<&StripDescription> = d.strips.iter().filter(|o| o.surface == s.surface).collect();
            let ends = || on.iter().flat_map(|o| [o.a, o.b]);
            let span = ends().flat_map(|p| ends().map(move |q| (p - q).y.hypot((p - q).z))).fold(0.0, f64::max);
            let aspect = span * span / area_of(&s.surface);
            // From the root to the tip on one side: how far aft the
            // leading edge and the middle of the chord go.
            let middle = |o: &StripDescription| 0.5 * (o.a + o.b);
            let tip = on[on.len() - 1];
            let root = on.iter().find(|o| middle(o).y.signum() == middle(tip).y.signum()).unwrap_or(&tip);
            let out = middle(tip) - middle(root);
            let across = out.y.hypot(out.z);
            let sweep = |chords: f64| {
                if across < 1e-6 {
                    // One strip a side: its own quarter-chord line.
                    let line = tip.b - tip.a;
                    (line.x.abs() / line.y.hypot(line.z)).atan()
                } else {
                    ((-out.x + chords * (tip.chord - root.chord)) / across).atan()
                }
            };
            let laid: Vec<&Strip> = d.strips.iter().zip(&strips).filter(|(o, _)| o.surface == s.surface).map(|(_, t)| t).collect();
            Planform {
                aspect,
                effective_aspect: aspect * s.aspect_factor,
                leading_sweep: sweep(-0.25),
                middle_sweep: sweep(0.25),
                downwash: own_downwash(&laid, aspect),
            }
        };
        let main = d
            .strips
            .iter()
            .map(|s| s.surface.as_str())
            .max_by(|a, b| area_of(a).total_cmp(&area_of(b)))
            .filter(|_| helicopter.is_none());
        if main.is_none() && helicopter.is_none() {
            return Err("no strips".into());
        }
        let plans: Vec<Planform> = d.strips.iter().map(planform).collect();
        let strips: Vec<Strip> = d
            .strips
            .iter()
            .zip(strips)
            .zip(plans)
            .map(|((s, strip), plan)| {
                let main = Some(s.surface.as_str()) == main;
                // The wings' rigging: each wing turned about the y axis,
                // trailing edge down for more incidence.
                let twist = d.lateral_trim.wing_incidence.filter(|_| main).unwrap_or(0.0) * 0.5 * strip.at.y.signum();
                let turn = glam::DQuat::from_rotation_y(twist);
                let chord_dir = turn * strip.chord_dir;
                let normal = turn * strip.normal;
                Strip {
                    chord_dir,
                    normal,
                    pitch_axis: normal.cross(chord_dir),
                    main,
                    // Only the main wing: `sidewash` has what the tail
                    // meets in a sideslip.
                    beside: if main { strip.beside } else { DVec3::ZERO },
                    section: strip.section.on_surface(plan, d.aero.profile_scale),
                    stubby: plan.aspect.max(1.0).powi(-2),
                    ..strip
                }
            })
            .collect();

        // The main wing's trailing edge, at its aftmost, and the upright
        // surfaces behind it.
        let trailing = strips
            .iter()
            .filter(|s| s.main)
            .map(|s| s.at.x + 0.75 * s.chord * s.chord_dir.x)
            .fold(f64::MAX, f64::min);
        let semispan = strips
            .iter()
            .filter(|s| s.main)
            .map(|s| s.horseshoe.a.y.abs().max(s.horseshoe.b.y.abs()))
            .fold(0.0, f64::max);
        let strips: Vec<Strip> = strips
            .into_iter()
            .map(|s| Strip {
                behind_wing_upright: !s.main && s.normal.y.abs() > 0.7 && s.at.x < trailing,
                part: if s.main && s.at.y.abs() > TIP * semispan {
                    Part::side(s.at.y, Part::LeftTip, Part::RightTip)
                } else if s.main {
                    Part::side(s.at.y, Part::LeftWing, Part::RightWing)
                } else if s.normal.y.abs() > 0.7 {
                    Part::Fin
                } else {
                    Part::side(s.at.y, Part::LeftTail, Part::RightTail)
                },
                ..s
            })
            .collect();

        // A strip feels another's wake at once if they are on the same
        // surface or abreast; one well behind another feels it late.
        let front = strips.iter().map(|s| s.at.x).fold(f64::MIN, f64::max);
        let back = strips.iter().map(|s| s.at.x).fold(f64::MAX, f64::min);
        let wake_length = front - back;
        let mut influence = vec![DVec3::ZERO; n * n];
        let mut influence_delayed = vec![DVec3::ZERO; n * n];
        for (i, to) in strips.iter().enumerate() {
            for (j, from) in strips.iter().enumerate() {
                // By the time a wake reaches another surface it is no
                // longer a line: it is given a core half as wide as the
                // strip that shed it.
                let same = d.strips[i].surface == d.strips[j].surface;
                let core = if same { from.horseshoe.core } else { 0.5 * (from.horseshoe.b - from.horseshoe.a).length() };
                let v = induced(&Horseshoe { core, ..from.horseshoe }, to.at, i == j);
                let delayed = !same && from.at.x - to.at.x > 0.5 * wake_length;
                if delayed {
                    influence_delayed[i * n + j] = v;
                } else {
                    influence[i * n + j] = v;
                }
            }
        }

        let strips: Vec<Strip> = strips
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                let downwash = influence[i * n + i].dot(s.normal).abs();
                Strip { self_gain: 0.5 * s.chord * s.section.steepest() * downwash, ..s }
            })
            .collect();

        // The main wing's strip nearest the centre line: its root.
        let root = strips
            .iter()
            .filter(|s| s.main)
            .min_by(|a, b| a.at.y.abs().total_cmp(&b.at.y.abs()));
        // The fin's sidewash and dynamic pressure ratio.
        let upright: Vec<&Strip> = strips.iter().filter(|s| s.behind_wing_upright).collect();
        let fuselage_at = |x: f64| {
            let body = d.bodies.iter().find(|b| b.profile.len() > 1)?;
            let p = &body.profile;
            let i = p.windows(2).position(|w| x <= w[0][0] && x >= w[1][0])?;
            let t = (x - p[i][0]) / (p[i + 1][0] - p[i][0]);
            Some((p[i][2] + t * (p[i + 1][2] - p[i][2]), p[i][3] + t * (p[i + 1][3] - p[i][3])))
        };
        let sidewash = match (root, fuselage_at(root.map_or(0.0, |r| r.at.x)), upright.is_empty()) {
            (Some(root), Some((centre_z, radius)), false) => {
                let area: f64 = upright.iter().map(|s| s.area).sum();
                // The quarter-chord line's sweep, from the lowest strip
                // to the highest.
                let (low, high) = (
                    upright.iter().max_by(|a, b| a.at.z.total_cmp(&b.at.z)).unwrap(),
                    upright.iter().min_by(|a, b| a.at.z.total_cmp(&b.at.z)).unwrap(),
                );
                let sweep = ((low.at.x - high.at.x) / (low.at.z - high.at.z).abs().max(1e-6)).atan();
                let aspect = d.wing_span * d.wing_span / d.wing_area;
                0.724 + 3.06 * (area / d.wing_area) / (1.0 + sweep.cos()) + 0.4 * (root.at.z - centre_z) / (2.0 * radius) + 0.009 * aspect
            }
            _ => 1.0,
        };
        let sidewash = d.aero.sidewash.unwrap_or(sidewash) - shed_sidewash(&strips, &influence, &influence_delayed);
        // Groups of up to three neighbours on a surface that lies flat.
        let mut image_groups: Vec<(usize, usize)> = Vec::new();
        for (i, strip) in strips.iter().enumerate() {
            // The ground effect of a helicopter is its rotor's.
            if strip.normal.z.abs() < 0.7 || helicopter.is_some() {
                continue;
            }
            match image_groups.last_mut() {
                Some((start, end)) if *end == i && i - *start < IMAGE_GROUP && d.strips[*start].surface == d.strips[i].surface => {
                    *end = i + 1
                }
                _ => image_groups.push((i, i + 1)),
            }
        }

        let pitch_travel = d
            .strips
            .iter()
            .flat_map(|s| &s.controls)
            .find(|c| c.input == Input::Elevator)
            .map(|c| if c.sign > 0.0 { (c.min, c.max) } else { (-c.max, -c.min) })
            .or(helicopter.as_ref().map(|_| (-1.0, 1.0)))
            .ok_or("no strip carries the elevator")?;

        let travel = |input: Input| {
            d.strips.iter().flat_map(|s| &s.controls).find(|c| c.input == input).map_or(1.0, |c| 0.5 * (c.max - c.min))
        };
        let (aileron_travel, rudder_travel) = (travel(Input::Aileron), travel(Input::Rudder));

        let inertia = d.inertia.matrix();
        d.controls.check()?;
        d.takeoff_trim.check(&d.lateral_trim, helicopter.is_some())?;
        let takeoff_flaps = d.flap_position(&d.takeoff_trim.flaps).ok_or_else(|| format!("takeoff_trim: the flap lever has no position `{}`", d.takeoff_trim.flaps))?;
        d.armaments.iter().try_for_each(Armament::check)?;
        if d.fitted.is_some_and(|i| i >= d.armaments.len()) {
            return Err("the armament fitted is not there".into());
        }
        if d.mass <= 0.0 || inertia.determinant() <= 0.0 {
            return Err("mass and inertia must be positive".into());
        }
        // Each moment is a sum of squares of two of the three distances.
        let (xx, yy, zz) = (d.inertia.xx, d.inertia.yy, d.inertia.zz);
        if xx + yy < zz || yy + zz < xx || zz + xx < yy {
            return Err(format!("no body has the moments of inertia {xx}, {yy}, {zz}: one is more than the other two together"));
        }
        let body_pieces = d
            .bodies
            .iter()
            .map(|b| {
                if b.profile.len() < 2 {
                    return vec![(b.at, 1.0, None)];
                }
                let pieces = b.profile.windows(2).map(|w| (0.5 * (w[0][0] + w[1][0]), (w[0][3] + w[1][3]) * (w[0][0] - w[1][0]).abs()));
                let whole: f64 = pieces.clone().map(|(_, area)| area).sum();
                let middle = pieces.clone().map(|(x, area)| x * area / whole).sum::<f64>();
                let through = |x: f64| {
                    let innermost = |s: &Strip| s.horseshoe.a.y.abs().min(s.horseshoe.b.y.abs()) < 0.05;
                    strips.iter().position(|s| s.main && innermost(s) && (x - s.at.x).abs() < 0.5 * s.chord)
                };
                pieces.map(|(x, area)| (b.at + DVec3::X * (x - middle), area / whole, through(x))).collect()
            })
            .collect();
        let body_wash = d
            .bodies
            .iter()
            .map(|b| {
                let (along, off) = behind(b.at);
                let inside = along > 0.0 && off.length() < SLIPSTREAM_RADIUS * rotor.radius;
                (if inside { 1.0 } else { 0.0 }, along, off)
            })
            .collect();
        // A body without circles beside a wheel is that wheel's leg, and
        // one on the centreline both main legs together. Gear that
        // retracts and is beside none stands for all of it.
        let body_legs = d
            .bodies
            .iter()
            .map(|b| {
                let beside = |k: &&Contact| (k.pos.x - b.at.x).abs() < LEG && (b.at.y.abs() < 0.3 || k.pos.y * b.at.y > 0.0);
                let legs = |of: &dyn Fn(&&Contact) -> bool| d.contacts.iter().filter(|k| of(k)).map(Contact::part).filter(|part| part.is_gear()).collect::<Vec<_>>();
                match legs(&beside) {
                    _ if !b.profile.is_empty() || b.airbrake || b.at.z <= 0.0 => Vec::new(),
                    none if none.is_empty() && b.retracts => legs(&|_| true),
                    beside => beside,
                }
            })
            .collect();
        let part_masses = crate::mass::part_masses(d.mass, d.wing_area, &strips, &d.contacts, &rotor, helicopter.as_ref());
        let tanks = d
            .loading
            .iter()
            .flat_map(|l| l.stations.iter().zip(&l.reference).enumerate())
            .filter_map(|(station, (s, &holds))| s.tank.map(|feed| Tank { station, at: s.at[0], holds, feed }))
            .collect();
        let ac = Aircraft {
            name: d.name.clone(),
            mass: d.mass,
            cg: DVec3::ZERO,
            inertia,
            inertia_inverse: inertia.inverse(),
            wing_area: d.wing_area,
            wing_span: d.wing_span,
            chord: d.chord,
            strips,
            influence,
            influence_delayed,
            wake_length,
            image_groups,
            bodies: d.bodies.clone(),
            body_wash,
            body_pieces,
            sidewash,
            aero: d.aero,
            flaps,
            rotor,
            engine: d.engine,
            helicopter,
            jets: d.jets.iter().map(|j| Mounted { axis: j.axis.normalize(), ..*j }).collect(),
            controls: d.controls,
            pitch_travel,
            lateral_trim: d.lateral_trim,
            takeoff_flaps,
            takeoff_trim: d.takeoff_trim.clone(),
            structure: d.structure.clone(),
            aileron_travel,
            rudder_travel,
            flap_time: d.flap_time,
            gear_time: d.gear_time,
            airbrake_time: d.airbrake_time,
            contacts: d.contacts.clone(),
            hull: d.hull.clone(),
            hull_parts: Vec::new(),
            body_legs,
            part_masses,
            bears: crate::ground::bears(d.structure.as_ref().map_or(d.mass, |s| s.mass), d.structure.as_ref().and_then(|s| s.landing_mass), d.helicopter.is_none().then_some(d.wing_area), &d.contacts),
            points: Vec::new(),
            tanks,
            skeleton: Skeleton::default(),
            description: d,
        };
        // The hull is what is left without the gear.
        let on = |&p: &DVec3| Some(ac.part_at(p)).filter(|part| !part.is_gear()).unwrap_or(Part::Fuselage);
        let ac = Aircraft { hull_parts: ac.hull.points.iter().map(on).collect(), skeleton: Skeleton::of(&ac), ..ac };
        Ok(Aircraft { points: crate::wreck::points(&ac), ..ac })
    }

    /// The same aircraft loaded differently: another mass, with the
    /// centre of gravity `forward` metres ahead of the reference one.
    /// For a loading by stations, `load` is the right one.
    ///
    /// The moments of inertia are scaled with the mass, which keeps the
    /// radii of gyration: right for a load spread like the aircraft, an
    /// approximation for one that is not.
    pub fn loaded(&self, mass: f64, forward: f64) -> Aircraft {
        let d = &self.description;
        let k = mass / d.mass;
        let inertia = Inertia::from_matrix(d.inertia.matrix() * k);
        self.moved(mass, inertia, DVec3::new(forward, 0.0, 0.0))
    }

    /// The same aircraft with one of its armaments, or none, in the place
    /// of the one it carries, whose mass goes and the other's comes.
    pub fn armed(&self, armament: Option<usize>) -> Aircraft {
        let d = &self.description;
        let points = |i: Option<usize>, sign: f64| i.into_iter().flat_map(move |i| d.armaments[i].points().map(move |p| PointMass { mass: sign * p.mass, ..p }));
        let change: Vec<PointMass> = points(d.fitted, -1.0).chain(points(armament, 1.0)).collect();
        // The mass and the moment about the centre of gravity, of a body
        // that was `mass` at `at`.
        let with = |mass: f64, at: DVec3| {
            let (m, moment) = change.iter().fold((mass, at * mass), |(m, s), p| (m + p.mass, s + p.at * p.mass));
            PointMass { mass: m, at: moment / m }
        };
        let whole = with(self.mass, DVec3::ZERO);
        let about_old = self.inertia + loading::point_inertia(change.iter().copied(), DVec3::ZERO);
        let inertia = about_old - loading::point_inertia(std::iter::once(whole), DVec3::ZERO);
        let loading = d.loading.clone().map(|l| Loading { empty: with(l.empty.mass, l.empty.at), ..l });
        let fitted = Aircraft { description: Description { fitted: armament, loading, ..d.clone() }, ..self.clone() };
        fitted.moved(whole.mass, Inertia::from_matrix(inertia), whole.at)
    }

    /// The guns it carries that the sight is for.
    pub fn guns(&self) -> Option<&Guns> {
        self.batteries().next()
    }

    /// The guns it carries by their kind (`Armament::batteries`).
    pub fn batteries(&self) -> impl Iterator<Item = &Guns> {
        self.description.fitted.into_iter().flat_map(|i| self.description.armaments[i].batteries())
    }

    /// The aircraft at its reference loading, with `loads` (kg at each of
    /// its loading stations) instead: the mass, centre of gravity and
    /// inertia of `loading`. `None` if it has no loading data, or another
    /// loading already.
    pub fn load(&self, loads: &Loads) -> Option<Aircraft> {
        let l = self.description.loading.as_ref().filter(|l| loading::validate(l, self.mass).is_ok())?;
        let balance = loading::balance(l, self.description.datum, loads);
        let inertia = loading::inertia(l, self.inertia, loads);
        let moved = self.moved(balance.mass, Inertia::from_matrix(inertia), balance.centre);
        let tanks = moved.tanks.iter().map(|t| Tank { holds: loads[t.station], ..*t }).collect();
        Some(Aircraft { tanks, ..moved })
    }

    /// The same aircraft with another mass and inertia, and its centre of
    /// gravity moved by `by` (body axes, m). Every position in the
    /// description is from the centre of gravity, so they all shift.
    fn moved(&self, mass: f64, inertia: Inertia, by: DVec3) -> Aircraft {
        let shift = -by;
        let mut d = self.description.clone();
        d.mass = mass;
        d.inertia = inertia;
        for s in &mut d.strips {
            s.a += shift;
            s.b += shift;
        }
        for b in &mut d.bodies {
            b.at += shift;
            for p in &mut b.profile {
                p[0] += shift.x;
                p[1] += shift.y;
                p[2] += shift.z;
            }
        }
        if let Some(p) = &mut d.propeller {
            p.hub += shift;
        }
        if let Some(h) = &mut d.helicopter {
            h.shift(shift);
        }
        for j in &mut d.jets {
            j.intake += shift;
            j.nozzle += shift;
        }
        d.datum += shift;
        for c in &mut d.contacts {
            c.pos += shift;
        }
        for p in &mut d.hull.points {
            *p += shift;
        }
        for armament in &mut d.armaments {
            armament.shift(shift);
        }
        if let Some(l) = &mut d.loading {
            l.empty.at += shift;
            for s in &mut l.stations {
                for at in &mut s.at {
                    *at += shift;
                }
            }
        }
        let cg = self.cg + by;
        let ac = Aircraft::new(d).expect("a loaded aircraft is as valid as the one it came from");
        let tanks = ac.tanks.iter().zip(&self.tanks).map(|(t, was)| Tank { holds: was.holds, ..*t }).collect();
        Aircraft { cg, tanks, ..ac }
    }
}
