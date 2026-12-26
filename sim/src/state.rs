//! Simulation state and pilot controls. Both are plain serializable data:
//! a snapshot of `State` is everything needed to resume a flight.
//!
//! The world frame is ECEF (see `geodesy`). The body frame is FRD
//! (forward, right, down).

use glam::{DMat3, DQuat, DVec2, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::aircraft::{Aircraft, Contact, MAX_STRIPS};
use crate::damage::Damage;
use crate::earth::Earth;
use crate::fuel::MAX_TANKS;
use crate::helicopter::Rotors;
use crate::ground::MAX_CONTACTS;
use crate::jet::{Jet, MAX_JETS};
use geodesy::gravity::normal_gravity;
use geodesy::{Geodetic, ned_frame, to_ecef};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// Seconds since the start of the flight.
    pub time: f64,
    /// Position of the centre of gravity as loaded, a point fixed in the
    /// airframe (`mass`), ECEF, m.
    pub pos: DVec3,
    /// Velocity relative to the earth, ECEF, m/s.
    pub vel: DVec3,
    /// Attitude: rotates body vectors into ECEF.
    pub att: DQuat,
    /// Angular velocity (roll, pitch, yaw rates), body frame, rad/s.
    pub omega: DVec3,
    pub crashed: bool,
    /// Speed of the propeller's shaft, rad/s, always forward (the way the
    /// propeller turns, `Propeller::direction`). Each engine model is
    /// written at the propeller: a turboprop's is its reduction gearbox's
    /// output, not its power turbine. `State::propeller_speed` reads it.
    pub engine_speed: f64,
    /// How far the propeller has turned since the flight began, rad, the
    /// way it turns, less whole turns: where its blades are. The renderer
    /// draws the blades here.
    #[serde(default)]
    pub propeller_angle: f64,
    /// Velocity the propeller induces at its disc, m/s.
    pub induced: f64,
    /// Where the flaps are, 0 (up) to 1; they follow the lever.
    pub flap: f64,
    /// Where the elevator is, rad, positive trailing edge down. The next
    /// step's travel starts here (`controls::THROW_TIME`).
    pub elevator: f64,
    /// Circulation of each strip, m^2/s, in the order of the aircraft's
    /// strips; the copy that strips downstream feel, which lags it; and
    /// the fraction of each strip's flow that is attached. See `aero`.
    pub circulation: [f64; MAX_STRIPS],
    pub wake: [f64; MAX_STRIPS],
    pub attached: [f64; MAX_STRIPS],
    /// Deflection of each contact's tyre at the ground, along and across
    /// the wheel, m. See `ground`.
    pub tyres: [DVec2; MAX_CONTACTS],
    /// A turboprop's gas generator power, W. See `propulsion`.
    #[serde(default)]
    pub core: f64,
    /// Each jet's spool and afterburner, in the order of the aircraft's.
    #[serde(default)]
    pub jets: [Jet; MAX_JETS],
    /// A governed propeller's blades, turned from their low pitch stop, rad.
    #[serde(default)]
    pub blade_pitch: f64,
    /// Retractable gear, 0 down and locked to 1 up; and an airbrake, 0
    /// stowed to 1 out. They follow their levers.
    #[serde(default)]
    pub gear: f64,
    #[serde(default)]
    pub airbrake: f64,
    /// The slats of the left and the right wing that the air moves
    /// (`aircraft::FreeSlats`), 0 in to 1 out.
    #[serde(default)]
    pub slats: [f64; 2],
    /// The flaps behind the radiators (`aircraft::Cooling`), 0 shut to 1 open.
    #[serde(default)]
    pub cooling: f64,
    /// How hard the autobrake brakes, 0 to 1.
    #[serde(default)]
    pub autobrake: f64,
    /// Where the ailerons and the rudder are, as inputs (-1 to 1 of their
    /// travel, aileron roll right, rudder trailing edge left): the
    /// pilot's hands and feet from where the trims leave them. The next
    /// step's travel starts here, as it does from `elevator`.
    #[serde(default)]
    pub aileron: f64,
    #[serde(default)]
    pub rudder: f64,
    /// The yaw rate that lasts, rad/s, for a damper to leave alone.
    #[serde(default)]
    pub yaw_lasting: f64,
    /// The force the pilot applies about each axis, N: pulling, rolling
    /// right, pushing the right pedal. Not integrated: recorded each
    /// step for the instruments.
    #[serde(default)]
    pub stick: DVec3,
    /// The normal load factor of the last step (`Rates::load_factor`): a
    /// bobweight pulls on the stick with it.
    #[serde(default = "one")]
    pub load_factor: f64,
    /// The pitch acceleration of the last step, rad/s^2, for the same.
    #[serde(default)]
    pub pitching: f64,
    /// A helicopter's rotors.
    #[serde(default)]
    pub rotors: Rotors,
    /// What has left each tank since the aircraft was loaded, kg: see `fuel`.
    #[serde(default)]
    pub used: [f64; MAX_TANKS],
    /// What is broken: see `damage`.
    #[serde(default, skip_serializing_if = "Damage::is_whole")]
    pub damage: Damage,
    /// What changes slowly of the air about it (`wind`).
    #[serde(default)]
    pub around: crate::wind::Around,
}

fn one() -> f64 {
    1.0
}

/// Engine speed a flight starts with in the air, rad/s (2300 rev/min);
/// it finds its own within a second or two.
const AIRBORNE_ENGINE_SPEED: f64 = 240.0;

/// Pilot inputs, already shaped. Stick axes are -1..1, the rest 0..1.
///
/// The stick and pedals are forces (`controls`): the fraction of the
/// most a pilot applies, signed. A scripted pilot that commands
/// positions says so with `by_position`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Controls {
    /// Positive pulls the stick back (nose up). 0 is hands off, with the
    /// elevator floating where the trim tab holds it; see `controls`.
    pub pitch: f64,
    /// Positive rolls right.
    pub roll: f64,
    /// Positive is right pedal (nose right).
    pub yaw: f64,
    pub throttle: f64,
    pub brake: f64,
    /// Pitch trim tab, -1 to 1; positive trims nose up.
    pub trim: f64,
    /// Flap lever, 0 (up) to 1 (fully down).
    #[serde(default)]
    pub flaps: f64,
    /// Fuel cut off: the engine stops firing and the propeller turns it.
    #[serde(default)]
    pub cutoff: bool,
    /// Fuel cut off from one jet, in the order of the aircraft's.
    #[serde(default)]
    pub shut: [bool; MAX_JETS],
    /// Reverse thrust levers, 0 stowed to 1, for jets that have a reverser.
    /// Off the ground they do nothing: an interlock holds them.
    #[serde(default)]
    pub reverse: f64,
    /// Gear lever, 0 down, 1 up. With weight on the wheels the gear does
    /// not retract: a squat switch, as retractable gear has.
    #[serde(default)]
    pub gear: f64,
    /// Airbrake lever, 0 in, 1 out. `Description::airbrake_flight` limits
    /// it off the ground.
    #[serde(default)]
    pub airbrake: f64,
    /// The spoilers come up by themselves after the touchdown.
    #[serde(default)]
    pub spoilers_armed: bool,
    /// The autobrake's setting, from 1 (`Description::autobrake`). 0 is off.
    #[serde(default)]
    pub autobrake: u8,
    /// Aileron and rudder trim in the cockpit, -1 to 1, for an aircraft
    /// that has them: positive trims roll right and nose right.
    #[serde(default)]
    pub roll_trim: f64,
    #[serde(default)]
    pub yaw_trim: f64,
    /// The switch of a stability augmenter (`aircraft::Damper`), off.
    #[serde(default)]
    pub damper_off: bool,
    /// The switch of a helicopter's governor, off; and where the pilot's hand
    /// turns the twist grip (`helicopter::Rotors::grip`), None for a loose
    /// hand. The collective is `throttle`, up at 1, and a helicopter's trims
    /// set where the cyclic and the pedals rest.
    #[serde(default)]
    pub governor_off: bool,
    #[serde(default)]
    pub grip: Option<f64>,
    /// Interpret pitch, roll, and yaw as position requests for a scripted pilot. See `controls` for the reference positions.
    /// The available pilot force limits the response. For hands-off flight, disable position control and request zero force.
    #[serde(default)]
    pub by_position: bool,
}

impl Controls {
    /// Nothing moved, held by a pilot who flies by position
    /// (`by_position`): where a scripted pilot starts.
    pub fn held() -> Controls {
        Controls { by_position: true, ..Controls::default() }
    }
}

impl State {
    /// How fast the propeller turns, rad/s, the way it turns: for what is
    /// drawn and heard of it.
    pub fn propeller_speed(&self) -> f64 {
        self.engine_speed
    }

    /// Level, at a position and true heading, moving forward at `speed`.
    /// The position's height is above the ellipsoid.
    pub fn at(position: Geodetic, heading: f64, speed: f64) -> State {
        let att = ned_frame(position.lat, position.lon)
            * DQuat::from_euler(EulerRot::ZYX, heading, 0.0, 0.0);
        State {
            time: 0.0,
            pos: to_ecef(position),
            vel: att * DVec3::new(speed, 0.0, 0.0),
            att,
            omega: DVec3::ZERO,
            crashed: false,
            engine_speed: AIRBORNE_ENGINE_SPEED,
            propeller_angle: 0.0,
            induced: 0.0,
            flap: 0.0,
            elevator: 0.0,
            circulation: [0.0; MAX_STRIPS],
            wake: [0.0; MAX_STRIPS],
            attached: [1.0; MAX_STRIPS],
            tyres: [DVec2::ZERO; MAX_CONTACTS],
            core: 0.0,
            jets: [Jet::default(); MAX_JETS],
            blade_pitch: 0.0,
            gear: 0.0,
            airbrake: 0.0,
            slats: [0.0; 2],
            cooling: 0.0,
            autobrake: 0.0,
            aileron: 0.0,
            rudder: 0.0,
            yaw_lasting: 0.0,
            stick: DVec3::ZERO,
            load_factor: 1.0,
            pitching: 0.0,
            rotors: Rotors::default(),
            used: [0.0; MAX_TANKS],
            damage: Damage::default(),
            around: crate::wind::Around::starting(0.0),
        }
    }

    /// The same flight in the air with the engine's states at what the
    /// controls ask for, a governor's blades near where they hold its speed,
    /// and the gear and the flaps where their levers are: a start aloft.
    pub fn airborne(self, ac: &Aircraft, c: &Controls) -> State {
        let air = crate::atmosphere::air(0.0, 0.0);
        let drive = crate::propulsion::Drive {
            throttle: c.throttle,
            speed: self.engine_speed,
            air: &air,
            ram: 0.0,
            firing: !c.cutoff,
            mach: 0.0,
            equivalent_airspeed: self.vel.length(),
            core: 0.0,
            on_ground: false,
        };
        let engine_speed = match ac.rotor.governor {
            Some(g) => g.set(c.throttle),
            None if ac.rotor.present() => self.engine_speed,
            None => ac.helicopter.as_ref().map_or(0.0, |h| h.description.throttle.speed),
        };
        let mach = self.vel.length() / air.speed_of_sound;
        State {
            core: ac.engine.map_or(0.0, |e| e.core_target(&drive).0),
            jets: std::array::from_fn(|i| {
                ac.jets.get(i).map_or(Jet::default(), |j| j.engine.steady(&air, mach, c.throttle, !c.cutoff && !c.shut[i]))
            }),
            engine_speed,
            rotors: self.rotors.turning(ac),
            blade_pitch: ac.rotor.pitch_along(self.vel.length(), engine_speed),
            gear: if ac.gear_time.is_some() { c.gear.clamp(0.0, 1.0) } else { 0.0 },
            flap: c.flaps.clamp(0.0, 1.0),
            ..self
        }
    }

    /// Standing still on level ground with its weight on its wheels.
    pub fn parked(ac: &Aircraft, earth: &Earth, lat: f64, lon: f64, heading: f64) -> State {
        let ground = (earth.ground)(lat, lon);
        let gravity = normal_gravity(to_ecef(Geodetic { lat, lon, height: ground })).length();
        let stance = stance(ac, gravity);
        let height = ground + stance.height;
        let att = DQuat::from_euler(EulerRot::ZYX, heading, stance.pitch, stance.roll);
        let level = State::at(Geodetic { lat, lon, height }, 0.0, 0.0);
        State {
            att: level.att * att,
            // Idling, near enough; the engine settles it.
            engine_speed: match (&ac.helicopter, ac.engine) {
                (Some(h), _) => h.description.throttle.speed,
                (None, e) => e.map_or(0.0, |e| crate::propulsion::rad_per_s(700.0).min(0.5 * e.rated_speed())),
            },
            rotors: Rotors::default().turning(ac),
            jets: std::array::from_fn(|i| {
                ac.jets.get(i).map_or(Jet::default(), |j| Jet { speed: j.engine.idle_speed(), ..Jet::default() })
            }),
            ..level
        }
    }
}

impl State {
    /// At rest where it is put, held by `c` (its brakes), its flaps where
    /// `c` has the lever: on whatever
    /// ground is there, sloping or not, its weight, the idling
    /// propeller's thrust and the air's forces balanced by its gear and
    /// its tyres, and its engine idling steadily. `parked` stands it as
    /// on level ground with its tyres relaxed and its engine at a guess,
    /// which is not at rest on a slope, nor against a propeller whose
    /// thrust is still changing: started there it lurches on its gear
    /// and tyres while they take up the load, at 0.05 m/s on the 0.7% of
    /// Palo Alto's runway 31 and at tenths of a metre a second on steeper
    /// ground.
    ///
    /// Solved on the simulation's own forces (`dynamics::rates`) by
    /// Newton's method, for the height of the centre of gravity above
    /// the ground under it, the pitch and roll, the tyres' deflections
    /// (those of a small move of the whole aircraft along the ground
    /// since they were relaxed: along, across and a turn about the
    /// vertical) and the engine's speed, or a helicopter's twist grip, whose
    /// rotors turn as fast as the governor holds them. Where it stands and which way it
    /// points are as asked. Between solves the states that relax (the
    /// propeller's induced velocity, the circulations, a turbine's gas
    /// generator) are let settle where it stands. A governed propeller's
    /// blades are at their low stop, where an idling governor leaves
    /// them. If nothing holds it (no brakes on a slope) there is no rest,
    /// and it is left where the forces were least.
    ///
    /// Solved at once it takes 500 evaluations of the forces. `Rest`
    /// solves it a round at a time.
    pub fn at_rest(ac: &Aircraft, earth: &Earth, lat: f64, lon: f64, heading: f64, c: &Controls) -> State {
        let mut rest = Rest::start(ac, earth, lat, lon, heading, c);
        loop {
            if let Some(state) = rest.outcome() {
                return state;
            }
            rest = rest.advance(ac, earth);
        }
    }
}

/// `State::at_rest` being solved: plain data, so that a page can solve a
/// round of it in each frame.
#[derive(Clone, Copy, Debug)]
pub struct Rest {
    lat: f64,
    lon: f64,
    heading: f64,
    controls: Controls,
    /// The height of the ground under the centre of gravity, m.
    ground: f64,
    /// What is solved for: see `NUDGE`.
    x: [f64; N],
    base: State,
    rounds: u32,
    done: Option<State>,
}

impl Rest {
    /// Nothing solved yet.
    pub fn start(ac: &Aircraft, earth: &Earth, lat: f64, lon: f64, heading: f64, c: &Controls) -> Rest {
        let parked = State::parked(ac, earth, lat, lon, heading);
        let earth = &earth.steady(parked.pos);
        let ground = (earth.ground)(lat, lon);
        let gravity = normal_gravity(to_ecef(Geodetic { lat, lon, height: ground })).length();
        let stance = stance(ac, gravity);
        // The ground's slope under the wheels, to start from.
        let here = geodesy::local(parked.pos);
        let (sin, cos) = heading.sin_cos();
        let (forward, right) = (DVec3::new(cos, sin, 0.0), DVec3::new(-sin, cos, 0.0));
        let rise = |along: DVec3, half: f64| {
            let at = |d: f64| {
                let p = here.offset(along * d);
                (earth.ground)(p.lat, p.lon)
            };
            (at(half) - at(-half)) / (2.0 * half)
        };
        let length = ac.contacts.iter().map(|k| k.pos.x.abs()).fold(0.5, f64::max);
        let width = ac.contacts.iter().map(|k| k.pos.y.abs()).fold(0.5, f64::max);
        let (up_ahead, up_right) = (rise(forward, length).atan(), rise(right, width).atan());
        let x = [
            stance.height / (up_ahead.cos() * up_right.cos()),
            stance.pitch + up_ahead,
            stance.roll - up_right,
            0.0,
            0.0,
            0.0,
            if ac.helicopter.is_some() { 0.0 } else { parked.engine_speed },
        ];
        let blade_pitch = ac.rotor.governor.map_or(0.0, |g| g.low_stop(true, c.throttle));
        // A helicopter without fuel has let its rotors run down.
        let stopped = ac.helicopter.is_some() && c.cutoff;
        let turning = State { engine_speed: 0.0, rotors: Default::default(), ..parked };
        let base = State { blade_pitch, flap: c.flaps, ..if stopped { turning } else { parked } };
        // A rotor's air is moving before its thrust is asked for: without it
        // the tail rotor pushes three times as hard, and turns the skids.
        let base = if ac.helicopter.is_some() { breathed(ac, earth, base, c) } else { base };
        let base = crate::dynamics::spooled(ac, earth, &base, c);
        Rest { lat, lon, heading, controls: *c, ground, x, base, rounds: 0, done: None }
    }

    /// The state at rest, once it is solved.
    pub fn outcome(&self) -> Option<State> {
        self.done
    }

    /// The solve one round further on.
    pub fn advance(self, ac: &Aircraft, earth: &Earth) -> Rest {
        let Rest { lat, lon, heading, ground, mut x, base, rounds, .. } = self;
        let earth = &earth.steady(base.pos);
        let c = &self.controls;
        let level = ned_frame(lat, lon);
        let pose = |x: &[f64; N], base: &State| {
            let mut tyres = [DVec2::ZERO; MAX_CONTACTS];
            for (tyre, k) in tyres.iter_mut().zip(&ac.contacts) {
                *tyre = DVec2::new(x[3] - x[5] * k.pos.y, x[4] + x[5] * k.pos.x);
            }
            State {
                pos: to_ecef(Geodetic { lat, lon, height: ground + x[0] }),
                att: level * DQuat::from_euler(EulerRot::ZYX, heading, x[1], x[2]),
                tyres,
                ..match ac.helicopter {
                    Some(_) => State { rotors: Rotors { grip: GRIP * x[6], ..base.rotors }, ..*base },
                    None => State { engine_speed: x[6], ..*base },
                }
            }
        };
        // What is left of the accelerations: body axes, m/s^2 and
        // rad/s^2, and the shaft's, rad/s^2.
        let residual = |s: &State| {
            let r = crate::dynamics::rates(ac, earth, s, c);
            let a = s.att.conjugate() * r.acceleration;
            let w = r.angular_acceleration;
            // Rotors that stand still ask nothing of the grip.
            let shaft = if ac.helicopter.is_some() && s.engine_speed == 0.0 { s.rotors.grip } else { r.shaft_acceleration };
            [a.x, a.y, a.z, w.x, w.y, w.z, shaft]
        };
        let size = |r: &[f64; N]| r.iter().fold(0.0, |m: f64, v| m.max(v.abs()));

        let mut r = residual(&pose(&x, &base));
        if rounds < ROUNDS && size(&r) >= REST {
            for _ in 0..40 {
                if size(&r) < REST {
                    break;
                }
                let mut jacobian = [[0.0; N]; N];
                for j in 0..N {
                    let mut moved = x;
                    moved[j] += NUDGE[j];
                    let column = residual(&pose(&moved, &base));
                    for i in 0..N {
                        jacobian[i][j] = (column[i] - r[i]) / NUDGE[j];
                    }
                }
                let Some(dx) = solve(jacobian, r) else { break };
                // A short step, and halved until it helps: a tyre that
                // slides or a wheel that lifts bends the forces, and a
                // long step can carry it to a balance on its main wheels
                // with the nose in the air, which is a rest no aircraft
                // keeps.
                let mut scale = (0..N).map(|i| STRIDE[i] / dx[i].abs()).fold(1.0, f64::min);
                let better = loop {
                    let tried: [f64; N] = std::array::from_fn(|i| x[i] - scale * dx[i]);
                    let left = residual(&pose(&tried, &base));
                    if size(&left) < size(&r) {
                        break Some((tried, left));
                    }
                    scale *= 0.5;
                    if scale < 1e-3 {
                        break None;
                    }
                };
                let Some((tried, left)) = better else { break };
                (x, r) = (tried, left);
            }
            // The air's states settle where it stands, a second of them,
            // and the gas generator goes to what the engine asks of it.
            let settled = breathed(ac, earth, pose(&x, &base), c);
            return Rest { x, base: crate::dynamics::spooled(ac, earth, &settled, c), rounds: rounds + 1, ..self };
        }
        let s = pose(&x, &base);
        // A wheel off the ground has no deflection.
        let loads = crate::dynamics::rates(ac, earth, &s, c).ground;
        let mut tyres = s.tyres;
        for (i, tyre) in tyres.iter_mut().enumerate() {
            if !crate::ground::touching(&loads, i) {
                *tyre = DVec2::ZERO;
            }
        }
        Rest { done: Some(State { tyres, ..s }), ..self }
    }
}

/// `s` once the air's states have settled where it stands.
fn breathed(ac: &Aircraft, earth: &Earth, s: State, c: &Controls) -> State {
    (0..SETTLE.0).fold(s, |s, _| {
        let e = crate::dynamics::rates(ac, earth, &s, c).evaluation;
        crate::dynamics::relaxed(ac, &s, &e, SETTLE.1)
    })
}

/// What `State::at_rest` solves for, and how far each is nudged to see
/// what it does: m, rad, m, rad/s.
pub(crate) const N: usize = 7;
const NUDGE: [f64; N] = [1e-6, 1e-6, 1e-6, 1e-6, 1e-6, 1e-6, 1e-4];
/// The longest step Newton's method takes in each.
const STRIDE: [f64; N] = [0.01, 0.01, 0.01, 0.002, 0.002, 0.002, 50.0];

/// The turn of a helicopter's twist grip for each of the last of them.
const GRIP: f64 = 0.01;

/// Accelerations below which an aircraft counts as at rest, m/s^2 and
/// rad/s^2.
const REST: f64 = 1e-6;

/// The most rounds of a solve.
const ROUNDS: u32 = 8;

/// Steps the air's states are let settle for in a round, and the length
/// of one, s. The length does not change where they settle: at 0.004 s
/// (`dynamics::DT`) the rest is the same to 4e-8 m and 1e-7 rad. At
/// 0.06 s a turbine's idle no longer settles.
const SETTLE: (usize, f64) = (50, 0.02);

/// Solves `a x = b` by Gaussian elimination with partial pivoting.
pub(crate) fn solve(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for col in 0..N {
        let pivot = (col..N).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..N {
            let k = a[row][col] / a[col][col];
            for j in col..N {
                a[row][j] -= k * a[col][j];
            }
            b[row] -= k * b[col];
        }
    }
    let mut x = [0.0; N];
    for row in (0..N).rev() {
        let sum: f64 = (row + 1..N).map(|j| a[row][j] * x[j]).sum();
        x[row] = (b[row] - sum) / a[row][row];
    }
    Some(x)
}

/// How an aircraft stands on level ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stance {
    /// Height of the centre of gravity above the ground, m.
    pub height: f64,
    /// Rad.
    pub pitch: f64,
    pub roll: f64,
}

/// Where the gear springs carry the aircraft's weight with no moment left
/// over: the height and attitude it settles at.
///
/// For small angles the force of a spring that bears is linear in all
/// three, so for a given set of bearing contacts this is one 3 x 3 solve.
/// Which contacts bear is not known beforehand (a tail skid does not), so
/// every set is tried; the right one is the one whose own contacts are all
/// pressed into the ground and whose others are all clear of it. There is
/// only one, because the springs' energy is convex. With nothing to stand
/// on, the wheels just touch. `gravity` is its strength where the
/// aircraft stands, m/s^2.
pub fn stance(ac: &Aircraft, gravity: f64) -> Stance {
    let weight = ac.mass * gravity;
    let touching = Stance {
        height: ac.contacts.iter().map(|c| c.pos.z).fold(0.0, f64::max),
        pitch: 0.0,
        roll: 0.0,
    };
    // How far below the ground a contact is: z - height - x pitch + y roll.
    let slope = |c: &Contact| DVec3::new(-1.0, -c.pos.x, c.pos.y);
    let solve = |bearing: &dyn Fn(usize) -> bool| {
        // Vertical force, pitching moment and rolling moment, each as
        // coefficients of (height, pitch, roll) and a constant.
        let (matrix, constant) = ac
            .contacts
            .iter()
            .enumerate()
            .filter(|(i, _)| bearing(*i))
            .fold((DMat3::ZERO, DVec3::ZERO), |(m, k), (_, c)| {
                let lever = DVec3::new(1.0, c.pos.x, c.pos.y);
                let row = |i: usize| slope(c) * (c.stiffness * lever[i]);
                (
                    m + DMat3::from_cols(row(0), row(1), row(2)).transpose(),
                    k + lever * (c.stiffness * c.pos.z),
                )
            });
        (matrix.determinant().abs() > 1e-6)
            .then(|| matrix.inverse() * (DVec3::new(weight, 0.0, 0.0) - constant))
    };
    let linear = (1u32..1 << ac.contacts.len())
        .filter(|set| set.count_ones() >= 3)
        .find_map(|set| {
            let bearing = |i: usize| set & (1 << i) != 0;
            let solved = solve(&bearing)?;
            let consistent = ac.contacts.iter().enumerate().all(|(i, c)| {
                let depth = c.pos.z + slope(c).dot(solved);
                (depth > 0.0) == bearing(i)
            });
            consistent.then_some(solved)
        });
    match linear {
        Some(start) => {
            let exact = refine(ac, weight, start);
            Stance { height: exact.x, pitch: exact.y, roll: exact.z }
        }
        None => touching,
    }
}

/// The stance without the small-angle approximation: the contacts where
/// pitch and roll put them, each spring with its own law, solved by
/// Newton's method from the linear solution `start` (height, pitch,
/// roll). For an aircraft that stands pitched, the contacts' height
/// times the pitch moves their lever arms by centimetres.
fn refine(ac: &Aircraft, weight: f64, start: DVec3) -> DVec3 {
    // Vertical force, pitching and rolling moments left over, N and N m.
    let residual = |x: DVec3| {
        let (sp, cp) = x.y.sin_cos();
        let (sr, cr) = x.z.sin_cos();
        ac.contacts.iter().fold(DVec3::new(-weight, 0.0, 0.0), |sum, c| {
            // Body to level axes: roll about x, then pitch about y.
            let (y1, z1) = (c.pos.y * cr - c.pos.z * sr, c.pos.y * sr + c.pos.z * cr);
            let (x2, z2) = (c.pos.x * cp + z1 * sp, -c.pos.x * sp + z1 * cp);
            let depth = z2 - x.x;
            if depth <= 0.0 {
                return sum;
            }
            let force = c.spring(depth);
            sum + DVec3::new(force, force * x2, -force * y1)
        })
    };
    let mut x = start;
    for _ in 0..20 {
        let r = residual(x);
        if r.x.abs() < 1e-6 * weight && r.y.abs() < 1e-6 * weight && r.z.abs() < 1e-6 * weight {
            break;
        }
        let h = 1e-6;
        let column = |d: DVec3| (residual(x + d) - r) / h;
        let jacobian = DMat3::from_cols(column(DVec3::X * h), column(DVec3::Y * h), column(DVec3::Z * h));
        if jacobian.determinant().abs() < 1e-12 {
            break;
        }
        x -= jacobian.inverse() * r;
    }
    x
}
