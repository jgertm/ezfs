//! The fuel: which tank feeds which engine, what is left, and where.
//!
//! The tanks are the loading stations with a `Feed`, in their order, and
//! hold what the loading puts there: usable fuel. `State::used` counts what
//! has left each, burnt or leaked, so a new state has them as loaded.
//! `mass` takes it from the aircraft at the tank's place.
//!
//! An engine draws from its own tanks, or from all of them if none is its
//! own, equally from each that has fuel. When its own are dry it draws from
//! the others: the pilot of a T-38A opens the crossfeed valve for that. With
//! no fuel anywhere it stops.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::aircraft::Aircraft;
use crate::damage::Part;
use crate::jet::MAX_JETS;
use crate::state::State;

/// The most tanks an aircraft may have.
pub const MAX_TANKS: usize = 4;

/// How a loading station feeds the engines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Feed {
    /// The one engine it is for, in the order of the aircraft's jets.
    #[serde(default)]
    pub engine: Option<usize>,
    /// The least before the pilot is warned, kg.
    #[serde(default)]
    pub low: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tank {
    /// Its loading station.
    pub station: usize,
    /// Body axes, m.
    pub at: DVec3,
    /// What it holds as loaded, kg.
    pub holds: f64,
    pub feed: Feed,
}

/// What leaves a tank with nothing left of its walls, kg/s. An estimate: by
/// Torricelli's law a hole of 12.7 mm under 0.3 m of fuel loses 0.13 kg/s,
/// and eight such holes empty the walls of what they do.
const LEAK: f64 = 1.0;

/// What is left in each tank, kg. A wing that is gone took its fuel along.
pub fn left(ac: &Aircraft, s: &State) -> [f64; MAX_TANKS] {
    std::array::from_fn(|i| match ac.tanks.get(i) {
        Some(t) if !ac.in_wing(t.at).is_some_and(|wing| s.damage.gone(wing)) => (t.holds - s.used[i]).max(0.0),
        _ => 0.0,
    })
}

/// `s` with each tank as loaded.
pub fn refilled(s: State) -> State {
    State { used: Default::default(), ..s }
}

/// The tanks an engine draws from.
fn feeding(ac: &Aircraft, left: &[f64; MAX_TANKS], engine: usize) -> [bool; MAX_TANKS] {
    let with = |own: bool| -> [bool; MAX_TANKS] {
        std::array::from_fn(|i| left[i] > 0.0 && (!own || ac.tanks[i].feed.engine.is_none_or(|e| e == engine)))
    };
    let own = with(true);
    if own.contains(&true) { own } else { with(false) }
}

/// Whether there is fuel for the engines. An aircraft without tanks in its
/// description never runs out.
pub fn supplied(ac: &Aircraft, s: &State) -> bool {
    ac.tanks.is_empty() || left(ac, s).iter().any(|&kg| kg > 0.0)
}

/// Whether a tank that was loaded is as low as its warning.
pub fn low(ac: &Aircraft, s: &State) -> bool {
    let left = left(ac, s);
    ac.tanks.iter().zip(left).any(|(t, left)| t.holds > 0.0 && left <= t.feed.low)
}

/// `State::used` after `dt` seconds, with each engine burning `flow` kg/s.
pub fn after(ac: &Aircraft, s: &State, flow: &[f64; MAX_JETS], dt: f64) -> [f64; MAX_TANKS] {
    if ac.tanks.is_empty() {
        return s.used;
    }
    let left = left(ac, s);
    let mut used = s.used;
    for (engine, &flow) in flow.iter().enumerate().filter(|&(_, &flow)| flow > 0.0) {
        let from = feeding(ac, &left, engine);
        let share = flow * dt / from.iter().filter(|&&f| f).count().max(1) as f64;
        for (used, _) in used.iter_mut().zip(from).filter(|&(_, f)| f) {
            *used += share;
        }
    }
    for (i, tank) in ac.tanks.iter().enumerate() {
        used[i] = (used[i] + LEAK * s.damage.worn(Part::tank(i)) * dt).min(tank.holds);
    }
    used
}
