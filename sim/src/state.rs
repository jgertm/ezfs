//! Simulation state and pilot controls. Both are plain serializable data:
//! a snapshot of `State` is everything needed to resume a flight.
//!
//! The world frame is ECEF (see `geodesy`). The body frame is FRD
//! (forward, right, down).

use glam::{DMat3, DQuat, DVec3, EulerRot};
use serde::{Deserialize, Serialize};

use crate::aircraft::{Aircraft, Contact};
use crate::earth::Earth;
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
}

/// Pilot inputs, already shaped. Stick axes are -1..1, the rest 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Controls {
    /// Positive pulls the stick back (nose up).
    pub pitch: f64,
    /// Positive rolls right.
    pub roll: f64,
    /// Positive is right pedal (nose right).
    pub yaw: f64,
    pub throttle: f64,
    pub brake: f64,
    /// Pitch trim, added to the pitch stick.
    pub trim: f64,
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
