//! What an aircraft can be armed with, its fixed forward guns, and the
//! flight of the rounds they fire: plain data from the aircraft's flight model file, and pure
//! functions. A round is a point mass with drag, in still or moving air,
//! under gravity and the earth's rotation (`Round::acceleration`). Its
//! spin, and thus its drift and jump, are not modelled.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::atmosphere::Air;
use crate::loading::PointMass;
use geodesy::gravity::{ROTATION, normal_gravity};

/// One of the armaments an aircraft can have, of which it carries one
/// (`Aircraft::armed`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Armament {
    /// As the settings and the model's parts name it: `browning`.
    pub id: String,
    /// As the display names it: `6 X .50 CAL`.
    pub name: String,
    /// With its ammunition, kg, shared equally by the points `at` (body
    /// axes). The description's own mass is without it.
    pub mass: f64,
    #[serde(default)]
    pub at: Vec<DVec3>,
    #[serde(default)]
    pub guns: Option<Guns>,
    /// Guns of a second kind on the same trigger. The sight is for `guns`.
    #[serde(default)]
    pub second: Option<Guns>,
}

/// Fixed guns of one kind, on one trigger. Each fires by itself: at a
/// rate of its own, which is not even either.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guns {
    /// Rounds a second, each gun: the least and the most that one of its
    /// kind fires.
    pub rate: [f64; 2],
    /// The standard deviation of the time between two of a gun's rounds,
    /// as a share of its mean.
    pub jitter: f64,
    /// The first round leaves no later than this after the trigger, s.
    pub delay: f64,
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
    /// The energy with which it bursts where it hits, J.
    #[serde(default)]
    pub burst: f64,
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
    /// Its guns by their kind, the sight's first.
    pub fn batteries(&self) -> impl Iterator<Item = &Guns> {
        self.guns.iter().chain(&self.second)
    }

    /// The mass as points.
    pub(crate) fn points(&self) -> impl Iterator<Item = PointMass> + '_ {
        self.at.iter().map(|&at| PointMass { mass: self.mass / self.at.len() as f64, at })
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        if !(self.mass >= 0.0) || (self.mass > 0.0 && self.at.is_empty()) {
            return Err(format!("the armament {:?} needs a mass, and a place for it", self.id));
        }
        if self.second.is_some() && self.guns.is_none() {
            return Err(format!("the armament {:?} has a second kind of guns, and no first", self.id));
        }
        self.batteries().try_for_each(Guns::check)
    }

    /// The same armament seen from a centre of gravity moved by `-shift`.
    pub(crate) fn shift(&mut self, shift: DVec3) {
        self.at.iter_mut().for_each(|p| *p += shift);
        for guns in self.guns.iter_mut().chain(&mut self.second) {
            guns.sight += shift;
            guns.muzzles.iter_mut().for_each(|m| *m += shift);
        }
    }
}

impl Guns {
    /// The energy of a round at the muzzle, J.
    pub fn energy(&self) -> f64 {
        0.5 * self.round.mass * self.round.muzzle_velocity * self.round.muzzle_velocity
    }

    /// The way each gun points, a unit vector in body axes: at the point
    /// of the sight line `converge` ahead, and up by what a round falls
    /// on the way there.
    pub fn bore(&self, gun: usize) -> DVec3 {
        let time = self.converge / self.round.muzzle_velocity;
        let fall = 0.5 * crate::atmosphere::G0 * time * time;
        (self.sight + DVec3::new(self.converge, 0.0, -fall) - self.muzzles[gun]).normalize()
    }

    /// Whether the numbers can fire.
    fn check(&self) -> Result<(), String> {
        let positive = [self.rate[0], self.converge, self.range, self.round.mass, self.round.calibre, self.round.muzzle_velocity, self.round.damage];
        if self.muzzles.is_empty() || self.tracer == 0 || positive.iter().any(|v| !(*v > 0.0)) || !(self.dispersion >= 0.0 && self.delay >= 0.0) || !(self.rate[1] >= self.rate[0]) || !(0.0..0.2).contains(&self.jitter) {
            return Err("the armament needs guns, and numbers above zero".into());
        }
        if self.round.drag.is_empty() || self.round.drag.windows(2).any(|w| w[1][0] <= w[0][0]) {
            return Err("the round's drag needs points in order of Mach number".into());
        }
        Ok(())
    }
}
