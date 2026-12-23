//! An aircraft's fixed forward guns, and the flight of the rounds they
//! fire: plain data from the aircraft's flight model file, and pure
//! functions. A round is a point mass with drag, in still or moving air,
//! under gravity and the earth's rotation (`Round::acceleration`). Its
//! spin, and thus its drift and jump, are not modelled.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::atmosphere::Air;
use geodesy::gravity::{ROTATION, normal_gravity};

/// Fixed guns that fire together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Armament {
    /// As the display names them: `4 X 20 MM`.
    pub name: String,
    /// Rounds a second, each gun.
    pub rate: f64,
    /// The standard deviation of a round's direction about its gun's,
    /// each way, rad.
    pub dispersion: f64,
    /// How far ahead the lines of fire meet the sight line, m.
    pub converge: f64,
    /// How far the guns are of use, m: how near a target must be for
    /// the sight to work out where the rounds will be at it.
    pub range: f64,
    /// Each gun fires a tracer in this many rounds.
    pub tracer: u32,
    pub round: Round,
    /// Where each gun's muzzle is, body axes.
    pub muzzles: Vec<DVec3>,
    /// A point of the sight line, which is parallel to the x axis.
    pub sight: DVec3,
}

/// What a gun fires.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Round {
    /// kg.
    pub mass: f64,
    /// m.
    pub calibre: f64,
    /// Out of the muzzle, m/s.
    pub muzzle_velocity: f64,
    /// Drag coefficient on the calibre's area by Mach number, straight
    /// lines between, as [Mach, coefficient], Mach increasing.
    pub drag: Vec<[f64; 2]>,
    /// What it does to a target, in 20 mm explosive shells.
    pub damage: f64,
}

impl Round {
    pub fn drag_coefficient(&self, mach: f64) -> f64 {
        let table = &self.drag;
        let next = table.partition_point(|p| p[0] <= mach);
        match (next.checked_sub(1).map(|i| table[i]), table.get(next)) {
            (Some(a), Some(b)) => a[1] + (b[1] - a[1]) * (mach - a[0]) / (b[0] - a[0]),
            (Some(a), None) => a[1],
            (None, Some(b)) => b[1],
            (None, None) => 0.0,
        }
    }

    /// The acceleration of a round over the earth, ECEF, m/s^2. `wind`
    /// is the air's velocity over the earth.
    pub fn acceleration(&self, pos: DVec3, vel: DVec3, air: &Air, wind: DVec3) -> DVec3 {
        let through = vel - wind;
        let speed = through.length();
        let area = std::f64::consts::PI * self.calibre * self.calibre / 4.0;
        let drag = 0.5 * air.density * speed * area * self.drag_coefficient(speed / air.speed_of_sound) / self.mass;
        normal_gravity(pos) - 2.0 * ROTATION.cross(vel) - through * drag
    }

    /// A round's position and velocity `dt` later: the midpoint rule.
    pub fn fly(&self, pos: DVec3, vel: DVec3, air: &Air, wind: DVec3, dt: f64) -> (DVec3, DVec3) {
        let half = vel + self.acceleration(pos, vel, air, wind) * (0.5 * dt);
        let mid = pos + vel * (0.5 * dt);
        (pos + half * dt, vel + self.acceleration(mid, half, air, wind) * dt)
    }
}

impl Armament {
    /// The way each gun points, a unit vector in body axes: at the point
    /// of the sight line `converge` ahead, and up by what a round falls
    /// on the way there.
    pub fn bore(&self, gun: usize) -> DVec3 {
        let time = self.converge / self.round.muzzle_velocity;
        let fall = 0.5 * crate::atmosphere::G0 * time * time;
        (self.sight + DVec3::new(self.converge, 0.0, -fall) - self.muzzles[gun]).normalize()
    }

    /// Whether the numbers can fire.
    pub(crate) fn check(&self) -> Result<(), String> {
        let positive = [self.rate, self.converge, self.range, self.round.mass, self.round.calibre, self.round.muzzle_velocity, self.round.damage];
        if self.muzzles.is_empty() || self.tracer == 0 || positive.iter().any(|v| !(*v > 0.0)) || !(self.dispersion >= 0.0) {
            return Err("the armament needs guns, and numbers above zero".into());
        }
        if self.round.drag.is_empty() || self.round.drag.windows(2).any(|w| w[1][0] <= w[0][0]) {
            return Err("the round's drag needs points in order of Mach number".into());
        }
        Ok(())
    }

    /// The same guns seen from a centre of gravity moved by `-shift`.
    pub(crate) fn shift(&mut self, shift: DVec3) {
        self.sight += shift;
        for m in &mut self.muzzles {
            *m += shift;
        }
    }
}
