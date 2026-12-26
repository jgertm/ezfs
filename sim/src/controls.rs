//! The flight controls: from the force the pilot applies to where the
//! surfaces go.
//!
//! **What the pilot's input is.** The simulator has no force feedback,
//! so a key or a gamepad's stick cannot be a stick position held against
//! a felt force. It is the force: `Controls::pitch`, `roll` and `yaw` are
//! what the pilot applies to the stick or wheel and the pedals, as a
//! fraction of the most a pilot applies (`ControlSystem::strength`), signed.
//! Zero is hands and feet off.
//!
//! **Where the surface goes.** A reversible control is a lever: by
//! virtual work, a force F at the pilot's hand moving it dx balances the
//! air's hinge moments H_i on the surfaces it moves through their
//! deflections d(delta_i),
//!
//!     F dx/dp + sum_i H_i d(delta_i)/dp = 0,
//!
//! with p the control's position, -1 to 1 of its travel. Each strip that
//! carries the surface has its own hinge moment, from the flow it meets
//! (the propeller's slipstream included):
//!
//!     H_i = q_i S_i c_i (Ch_alpha alpha_i + Ch_delta (delta_i - delta_trim,i) + Ch_tab delta_tab,i),
//!
//! S_i and c_i the surface's area and chord on the strip, alpha_i the
//! strip's angle of attack, all in the strip's sense (positive adds
//! lift). delta_i is linear in p on either side of the centre, so the
//! balance is a straight line on each side and is solved exactly, then
//! held to the stops. That is the control's equilibrium: the surface's
//! inertia and the control system's friction are left out (README,
//! "What is still simplified"). Hands off the surface floats where its
//! hinge moments cancel; at low dynamic pressure a small force takes it
//! to a stop, and at high dynamic pressure the same force moves it
//! less, so the force for a load factor, the stick force per g, comes out
//! of the hinge moments and the gearing, nearly the same at any speed.
//!
//! **How fast it goes there.** In a flight (`dynamics::step`) the control
//! travels toward that equilibrium no faster than a pilot's hand or foot
//! moves it (`THROW_TIME`). `dynamics::rates` alone has it there already,
//! which is what a steady flight is solved with.
//!
//! A trimmer (`aircraft::LateralTrim`) sets delta_trim: the deflection
//! at which the surface's own hinge moment is zero, which is where a tab
//! holds it, or where a trim moves the control's neutral. The elevator's
//! trim tab is its own term, Ch_tab, on the strips that carry it.
//!
//! **Tabs, boost and power.** Servo or spring tabs (`Drive::ServoTab`)
//! take a share of the hinge moment off the pilot at any speed. A boosted control (`Drive::Boosted`) adds an
//! actuator's force in proportion to the pilot's, `ratio` times it, up to
//! the most hinge moment the actuator can hold: past it the pilot carries
//! the rest, and at high speed the surface blows back. A powered control
//! (`Drive::Powered`) is irreversible: the pilot moves the stick against
//! an artificial feel, a spring giving `feel` at full travel, and the
//! actuator puts the surface where the stick says unless the air's
//! hinge moment is more than it can hold. Its trim moves the centre of
//! the spring. A bobweight in the circuit pulls the stick forward with
//! the load factor, and the flaps can move the surface through the
//! linkage without the stick: see `Powered`.
//!
//! **Compressibility.** The hinge moment derivatives grow with
//! 1/sqrt(1 - M^2), the Prandtl-Glauert rule that the sections' lift
//! follows, with the Mach number held at the section's critical Mach
//! number above it. Past that a real surface's hinge moments change
//! sign and size with the shocks on it, which is why fast aircraft have
//! powered controls; that is not modelled.
//!
//! **Position control.** Scripted pilots such as `flightlab` use `Controls::by_position` to request control positions.
//! At zero input, the elevator floats freely. The ailerons and rudder use their trim positions.
//! An input magnitude of one requests the corresponding stop. The available pilot force limits control travel.

use serde::{Deserialize, Serialize};

/// A pound-force, N: NIST Special Publication 811 (2008), appendix B.9.
pub const POUND_FORCE: f64 = 4.448_221_615_260_5;

/// The least time a pilot takes to move the stick, wheel or pedals from
/// the centre to a stop, s. NACA RM A7C05, fig. 24: the two abrupt rolls
/// at 140 mph took the F4U-4's ailerons 0.9 and 1.1 of their travel in
/// 0.22 and 0.27 s, and those at 120 mph in 0.33 and 0.35 s. A time and
/// not a speed: a longer throw is made faster, in about the same time.
/// That it is the same for the other controls and aircraft is estimated.
pub const THROW_TIME: f64 = 0.25;

/// The three axes the pilot controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Pitch,
    Roll,
    Yaw,
}

/// What the pilot holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Controller {
    /// A centre stick, for pitch and roll.
    Stick,
    /// A control wheel (a yoke), for pitch and roll, with both hands on
    /// its rim.
    Wheel,
    /// Rudder pedals, for yaw.
    Pedals,
}

impl Controller {
    /// The most force a pilot applies on this controller about `axis`,
    /// N, or None if it does not work that axis.
    ///
    /// The forces 14 CFR 23.143(c) (amendment 23-50, 1996; CS-23
    /// amendment 4, CS 23.143(c), is the same) says a pilot may at most
    /// be required to apply for a short time, "temporary application":
    /// 60 lbf in pitch and 30 in roll on a stick, 75 and 50 on a wheel
    /// with both hands on its rim, 150 on the rudder pedals. They stand
    /// for what any pilot can apply; a strong one can do more.
    pub fn strength(self, axis: Axis) -> Option<f64> {
        let pounds = match (self, axis) {
            (Controller::Stick, Axis::Pitch) => 60.0,
            (Controller::Stick, Axis::Roll) => 30.0,
            (Controller::Wheel, Axis::Pitch) => 75.0,
            (Controller::Wheel, Axis::Roll) => 50.0,
            (Controller::Pedals, Axis::Yaw) => 150.0,
            _ => return None,
        };
        Some(pounds * POUND_FORCE)
    }
}

/// Hinge moment coefficients of a control surface, per radian, on the
/// surface's own area and chord behind its hinge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hinge {
    /// Per radian of the strip's angle of attack.
    pub alpha: f64,
    /// Per radian of the surface's deflection; negative: the air pushes
    /// it back.
    pub delta: f64,
    /// Per radian of a trim tab on it.
    #[serde(default)]
    pub tab: f64,
}

/// What moves the surface besides the pilot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Drive {
    /// Cables and rods from the pilot's hand to the surface: reversible.
    #[default]
    Manual,
    /// Servo or spring tabs: the pilot works tabs whose lift moves the
    /// surface, and carries 1 / (1 + `ratio`) of its hinge moment. It is
    /// aerodynamic, so it lightens the control at any speed and has no
    /// limit of its own; where the surface floats is the surface's.
    ServoTab { ratio: f64 },
    /// A hydraulic booster in the linkage, still reversible: the actuator
    /// adds `ratio` times the pilot's force, up to `moment`, the most
    /// hinge moment it can hold on the surfaces it moves, N m.
    Boosted { ratio: f64, moment: f64 },
    /// An irreversible powered control.
    Powered(Powered),
}

/// A powered control: the stick against a spring, the surface where the
/// linkage from the stick puts it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Powered {
    /// The spring's force at full travel of the stick, N.
    pub feel: f64,
    /// The most hinge moment the actuator holds, N m.
    pub moment: f64,
    /// Where a trim moves the centre of the spring, as a stick position:
    /// [at -1, at +1] of the pitch trim. The ailerons and the rudder have
    /// their own (`aircraft::LateralTrim`).
    #[serde(default)]
    pub trim: [f64; 2],
    /// How far the flaps move the surface when they are fully down, with
    /// the stick held: a part of the travel, positive nose up.
    #[serde(default)]
    pub flap: f64,
    /// A bobweight's force on the stick, N for each unit of load factor
    /// above one, forward.
    #[serde(default)]
    pub bobweight: f64,
    /// How far the bobweight is ahead of the centre of gravity, m. It
    /// feels the acceleration there, which damps the pitch oscillation.
    #[serde(default)]
    pub bobweight_arm: f64,
    /// The stick position, 0 to 1, that gives half of the surface's
    /// travel. Straight lines on either side of it: 0.5 is one line.
    #[serde(default = "middle")]
    pub half: f64,
}

fn middle() -> f64 {
    0.5
}

impl Powered {
    /// Where a stick position puts the surface, both of their travel.
    fn surface(&self, stick: f64) -> f64 {
        let x = stick.abs();
        let y = if x < self.half { 0.5 * x / self.half } else { 0.5 + 0.5 * (x - self.half) / (1.0 - self.half) };
        y.copysign(stick)
    }

    /// The inverse of `surface`.
    fn stick(&self, surface: f64) -> f64 {
        let y = surface.abs();
        let x = if y < 0.5 { 2.0 * y * self.half } else { self.half + (2.0 * y - 1.0) * (1.0 - self.half) };
        x.copysign(surface)
    }
}

/// One axis of the control system.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub controller: Controller,
    /// How far the pilot's hand moves the controller from its centre to
    /// either stop, m: [to the end that pushes, rolls left or yaws left,
    /// to the end that pulls, rolls right or yaws right]. With the
    /// surfaces' travel this is the gearing.
    pub travel: [f64; 2],
    pub hinge: Hinge,
    #[serde(default)]
    pub drive: Drive,
    /// The most force its pilot applies, N, where a flight test shows
    /// it. None: `Controller::strength`.
    #[serde(default)]
    pub strength: Option<f64>,
    /// A stop that limits the surface, with the gear up, to this part of
    /// its travel.
    #[serde(default)]
    pub gear_up_stop: Option<f64>,
    /// The equivalent airspeed, m/s, above which the cockpit's trim moves
    /// slower, as the dynamic pressure grows. None: always at full rate.
    #[serde(default)]
    pub trim_slows_above: Option<f64>,
    /// The linkage has one gearing from stop to stop, so its centre is
    /// not the middle of its travel: a stabilator that goes much further
    /// up than down. Otherwise see `Balance::add`.
    #[serde(default)]
    pub one_gearing: bool,
}

/// How far the gear is up when the stop of `Channel::gear_up_stop` moves
/// in: the T-38A's rudder limiter does so with the nose gear less than
/// three quarters extended (T.O. 1T-38A-1, p. 1-20).
const STOP_MOVES: f64 = 0.25;

/// The control system: pitch, roll and yaw.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControlSystem {
    pub pitch: Channel,
    pub roll: Channel,
    pub yaw: Channel,
}

impl ControlSystem {
    pub fn channel(&self, axis: Axis) -> &Channel {
        match axis {
            Axis::Pitch => &self.pitch,
            Axis::Roll => &self.roll,
            Axis::Yaw => &self.yaw,
        }
    }

    /// The most force about each axis of a pilot who works against a spin,
    /// N: more than `strength` where a pilot was measured. Gough and Beard,
    /// NACA TN 550 (1936): two pilots pushed a stick with 95 to 115 lbf at
    /// arm's length (figures 10 and 12), and a pedal with 290 to 430 lbf
    /// (page 9). The least of them count, rounded for the stick. The F4U's
    /// handbook asks for all of it: opposite controls against the stops
    /// (AN 01-45HA-1, paragraph 17).
    pub fn strength_in_a_spin(&self, axis: Axis) -> f64 {
        let measured = match self.channel(axis).controller {
            Controller::Stick if axis == Axis::Pitch => 100.0 * POUND_FORCE,
            Controller::Pedals => 290.0 * POUND_FORCE,
            _ => 0.0,
        };
        self.strength(axis).max(measured)
    }

    /// The most force the pilot applies about each axis, N.
    pub fn strength(&self, axis: Axis) -> f64 {
        let c = self.channel(axis);
        c.strength.or(c.controller.strength(axis)).unwrap_or(0.0)
    }

    pub fn check(&self) -> Result<(), String> {
        for (axis, name) in [(Axis::Pitch, "pitch"), (Axis::Roll, "roll"), (Axis::Yaw, "yaw")] {
            let c = self.channel(axis);
            if c.controller.strength(axis).is_none() {
                return Err(format!("the {name} control's controller, {:?}, does not work {name}", c.controller));
            }
            if c.travel.iter().any(|&t| t <= 0.0) {
                return Err(format!("the {name} control's travel must be positive"));
            }
            if c.strength.is_some_and(|f| f <= 0.0) {
                return Err(format!("the {name} control's strength must be positive"));
            }
            if let Drive::Powered(p) = c.drive
                && (p.feel <= 0.0 || p.half <= 0.0 || p.half >= 1.0)
            {
                return Err(format!("the {name} control's feel must be positive, and `half` between 0 and 1"));
            }
        }
        Ok(())
    }
}

/// The air's hinge moments on one axis as the straight lines they are
/// on either side of the centre: the generalised force on the control,
/// N m per unit of its position p, is `a[s] + b[s] p` for p on side s
/// (0 below the centre, 1 above).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Balance {
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// The surfaces' mean deflection at either stop, rad, for an
    /// actuator's moment as a generalised force.
    pub reach: [f64; 2],
    /// Where the trimmer puts the control's neutral, p: a powered
    /// control's stick is centred there.
    pub neutral: f64,
    /// What moves a powered control apart from the pilot: how far the
    /// flaps have moved the surface, p, and the force of the bobweight on
    /// the stick, N, positive forward.
    pub flap: f64,
    pub bobweight: f64,
}

impl Balance {
    /// Adds a strip's surface: `k` is q S c (compressibility included),
    /// `d` its deflection at either stop (in p, so `d[0]` is the
    /// deflection at p = -1 negated), `rest` the hinge moment
    /// coefficient it has apart from its own deflection, `weight` its
    /// area.
    ///
    /// The surface's own stiffness goes with the gearing on each side,
    /// but the rest of its hinge moment with the mean of the two: the
    /// gearing at the centre. A linkage with differential travel (the
    /// ailerons) changes its gearing smoothly through the centre, and a
    /// float taken with either side's would have the control's force
    /// jump there, leaving two places to float to or none. With
    /// `Channel::one_gearing`, `travel` is that of the pilot's hand, and
    /// that moment goes with it as the pilot's force does; else both are 1.
    pub fn add(&mut self, k: f64, d: [f64; 2], travel: [f64; 2], hinge_delta: f64, rest: f64, weight: f64) {
        let gearing = 0.5 * (d[0] / travel[0] + d[1] / travel[1]);
        for s in 0..2 {
            self.a[s] += k * gearing * travel[s] * rest;
            self.b[s] += k * hinge_delta * d[s] * d[s];
            self.reach[s] += weight * d[s].abs();
        }
    }

    fn air(&self, p: f64) -> f64 {
        let s = (p > 0.0) as usize;
        self.a[s] + self.b[s] * p
    }

    /// The position at which a generalised force `push` (N m, a
    /// function of the side) balances the air, held to the stops.
    fn balance(&self, push: impl Fn(usize) -> f64) -> f64 {
        let mut found = 0.0;
        for s in 0..2 {
            let total = push(s) + self.a[s];
            let p = if self.b[s] < -1e-12 {
                (-total / self.b[s]).clamp(-1.0, 1.0)
            } else {
                // No air on it: it goes where it is pushed.
                total.signum()
            };
            if (s == 1 && p > 0.0) || (s == 0 && p < 0.0) {
                found = p;
            }
        }
        found
    }
}

impl Channel {
    /// Where the control goes, p from -1 to 1, with `force` N from the
    /// pilot, positive pulling, rolling right or yawing right.
    pub fn position(&self, balance: &Balance, force: f64) -> f64 {
        let pilot = |s: usize| force * self.travel[s];
        match self.drive {
            Drive::Manual => balance.balance(pilot),
            Drive::ServoTab { ratio } => balance.balance(|s| (1.0 + ratio) * pilot(s)),
            Drive::Boosted { ratio, moment } => {
                balance.balance(|s| pilot(s) + (ratio * pilot(s)).clamp(-moment * balance.reach[s], moment * balance.reach[s]))
            }
            Drive::Powered(d) => {
                let stick = (balance.neutral + (force - balance.bobweight) / d.feel).clamp(-1.0, 1.0);
                let asked = (d.surface(stick) + balance.flap).clamp(-1.0, 1.0);
                let s = (asked > 0.0) as usize;
                let held = -balance.air(asked);
                let most = d.moment * balance.reach[s];
                if held.abs() <= most {
                    asked
                } else {
                    // Blown back: the actuator gives all it has.
                    let p = if balance.b[s] < -1e-12 { -(most * held.signum() + balance.a[s]) / balance.b[s] } else { asked };
                    p.clamp(-1.0, 1.0)
                }
            }
        }
    }

    /// How fast the cockpit's trim moves at a dynamic pressure, Pa, over
    /// its rate in slow flight: a step of it then moves the aircraft about
    /// as much at each speed.
    pub fn trim_rate(&self, qbar: f64) -> f64 {
        self.trim_slows_above.map_or(1.0, |v| (0.5 * crate::atmosphere::SEA_LEVEL_DENSITY * v * v / qbar.max(1e-9)).min(1.0))
    }

    /// `p` within the stops that the surface has with the gear at `gear`,
    /// 0 down to 1 up.
    pub fn stopped(&self, p: f64, gear: f64) -> f64 {
        match self.gear_up_stop {
            Some(stop) if gear > STOP_MOVES => p.clamp(-stop, stop),
            _ => p,
        }
    }

    /// Where the control is after `dt` seconds of travel from `from`
    /// toward `to`, both p from -1 to 1.
    pub fn travelled(&self, from: f64, to: f64, dt: f64) -> f64 {
        let reach = dt / THROW_TIME;
        if (to - from).abs() <= reach { to } else { from + reach.copysign(to - from) }
    }

    /// The force, N, that holds the control at `p`: the inverse of
    /// `position` between the stops. At a stop, the force that just
    /// reaches it.
    pub fn force_at(&self, balance: &Balance, p: f64) -> f64 {
        let s = (p > 0.0) as usize;
        let held = -balance.air(p);
        let travel = self.travel[s];
        match self.drive {
            Drive::Manual => held / travel,
            Drive::ServoTab { ratio } => held / ((1.0 + ratio) * travel),
            Drive::Boosted { ratio, moment } => {
                let most = moment * balance.reach[s];
                // The actuator gives `ratio` times the pilot until that
                // is all it has.
                if ratio * held.abs() <= (1.0 + ratio) * most {
                    held / ((1.0 + ratio) * travel)
                } else {
                    (held - most * held.signum()) / travel
                }
            }
            Drive::Powered(d) => (d.stick(p - balance.flap) - balance.neutral) * d.feel + balance.bobweight,
        }
    }
}
