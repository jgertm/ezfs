//! Simulation state and pilot controls. Both are plain serializable data:
//! a snapshot of `State` is everything needed to resume a flight.
//!
//! The world frame is ECEF (see `geodesy`). The body frame is FRD
//! (forward, right, down).

use glam::{DMat3, DQuat, DVec2, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::aircraft::{Aircraft, Contact, MAX_STRIPS};
use crate::earth::Earth;
use crate::ground::MAX_CONTACTS;
use geodesy::gravity::normal_gravity;
use geodesy::{Geodetic, ned_frame, to_ecef};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// Seconds since the start of the flight.
    pub time: f64,
    /// Position of the centre of gravity, ECEF, m.
    pub pos: DVec3,
    /// Velocity relative to the earth, ECEF, m/s.
    pub vel: DVec3,
    /// Attitude: rotates body vectors into ECEF.
    pub att: DQuat,
    /// Angular velocity (roll, pitch, yaw rates), body frame, rad/s.
    pub omega: DVec3,
    pub crashed: bool,
    /// Speed of the engine's shaft, rad/s.
    pub engine_speed: f64,
    /// Velocity the propeller induces at its disc, m/s.
    pub induced: f64,
    /// Where the flaps are, 0 (up) to 1; they follow the lever.
    pub flap: f64,
    /// Where the elevator is, rad, positive trailing edge down. Not
    /// integrated: recorded each step for instruments and drawing.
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
    /// A governed propeller's blades, turned from their low pitch stop, rad.
    #[serde(default)]
    pub blade_pitch: f64,
    /// Retractable gear, 0 down and locked to 1 up; and an airbrake, 0
    /// stowed to 1 out. They follow their levers.
    #[serde(default)]
    pub gear: f64,
    #[serde(default)]
    pub airbrake: f64,
}

/// Engine speed a flight starts with in the air, rad/s (2300 rev/min);
/// it finds its own within a second or two.
const AIRBORNE_ENGINE_SPEED: f64 = 240.0;

/// Pilot inputs, already shaped. Stick axes are -1..1, the rest 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Controls {
    /// Positive pulls the stick back (nose up). 0 is hands off, with the
    /// elevator floating where the trim tab holds it; see `aero`.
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
    /// Gear lever, 0 down, 1 up. With weight on the wheels the gear does
    /// not retract: a squat switch, as retractable gear has.
    #[serde(default)]
    pub gear: f64,
    /// Airbrake switch, 0 in, 1 out.
    #[serde(default)]
    pub airbrake: f64,
}

impl State {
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
            induced: 0.0,
            flap: 0.0,
            elevator: 0.0,
            circulation: [0.0; MAX_STRIPS],
            wake: [0.0; MAX_STRIPS],
            attached: [1.0; MAX_STRIPS],
            tyres: [DVec2::ZERO; MAX_CONTACTS],
            core: 0.0,
            blade_pitch: 0.0,
            gear: 0.0,
            airbrake: 0.0,
        }
    }

    /// The same flight in the air with the engine's states at what the
    /// controls ask for and the gear up if it retracts: a start aloft.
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
        };
        let engine_speed = ac.rotor.governor.map_or(self.engine_speed, |g| crate::propulsion::rad_per_s(g.rpm));
        State {
            core: ac.engine.core_target(&drive).0,
            engine_speed,
            gear: if ac.gear_time.is_some() { c.gear.clamp(0.0, 1.0) } else { 0.0 },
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
            engine_speed: crate::propulsion::rad_per_s(700.0).min(0.5 * ac.engine.rated_speed()),
            ..level
        }
    }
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
    (1u32..1 << ac.contacts.len())
        .filter(|set| set.count_ones() >= 3)
        .find_map(|set| {
            let bearing = |i: usize| set & (1 << i) != 0;
            let solved = solve(&bearing)?;
            let consistent = ac.contacts.iter().enumerate().all(|(i, c)| {
                let depth = c.pos.z + slope(c).dot(solved);
                (depth > 0.0) == bearing(i)
            });
            consistent.then_some(Stance {
                height: solved.x,
                pitch: solved.y,
                roll: solved.z,
            })
        })
        .unwrap_or(touching)
}
