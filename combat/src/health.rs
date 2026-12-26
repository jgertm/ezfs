//! What the enemies' rounds do to the player's aircraft, and how it heals.
//!
//! `Health` keeps apart what the rounds and their fires took of each part
//! from what the pilot broke: an overload or a collision does not heal.
//! `WAITS` after the last hit the fires go out and every part gets its work
//! back, all of them by `HEALS` later. What came off is there again with
//! none of its work, and gets that back in the same way: its forces grow
//! from zero. A new hit stops the healing, and the wait begins again.
//!
//! No round takes off what the aircraft cannot fly without (`spared`). It
//! is lost when it has taken `round::HOLDS` in all, less what has healed.
//!
//! The numbers are a game's.

use serde::{Deserialize, Serialize};
use sim::damage::{Damage, PARTS, Part};
use sim::{Aircraft, Controls};

use crate::round::Wound;

/// How long after the last hit it begins to heal, s, how long all of a
/// part's work, or all that the aircraft can take, needs to come back, and
/// how long the hardest fire takes to go out. The wait is longer than all
/// but beginners take from one burst to the next (`enemy::think`): who has
/// one behind does not heal.
pub const WAITS: f64 = 7.0;
pub const HEALS: f64 = 18.0;
const DOUSES: f64 = 2.5;

/// The share of its work with which a part that came off is seen whole.
const GROWN: f64 = 0.2;

/// The share of a part's wear by a round that the player's aircraft takes.
const SOFTENS: f64 = 0.5;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Health {
    /// What the rounds and their fires took.
    pub shot: Damage,
    /// The parts that came off and are growing back.
    pub grows: Vec<Part>,
    /// The last hit, and up to when this is, on the round's clock, s.
    pub hit: Option<f64>,
    pub time: f64,
}

/// The most that the rounds wear a part that the aircraft cannot fly
/// without, or 1 for one that can come off.
fn spared(part: Part) -> f64 {
    match part {
        Part::LeftWing | Part::RightWing => 0.3,
        Part::LeftTail | Part::RightTail | Part::Elevator | Part::Fin | Part::Propeller => 0.5,
        Part::Engine1 | Part::Engine2 | Part::Engine3 | Part::Engine4 | Part::Fuselage => 0.6,
        _ => 1.0,
    }
}

impl Health {
    /// Whether it heals at its time.
    pub fn heals(&self) -> bool {
        self.hit.is_some_and(|hit| self.time - hit >= WAITS)
    }

    /// How much of a part is seen, 0 to 1, once it is on the aircraft
    /// again.
    pub fn grown(&self, damage: &Damage, part: Part) -> f64 {
        if !self.grows.contains(&part) {
            return 1.0;
        }
        let x = (damage.left(part) / GROWN).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }

    /// The same with all damage counted as the rounds', and healing from
    /// now on: a new wave makes the aircraft ready.
    pub fn eased(self, damage: &Damage) -> Health {
        Health { shot: *damage, hit: Some(self.time - WAITS), ..self }
    }

    /// The health and the damage at `now`, after `wounds`. `damage` is what
    /// the flight made of it since then.
    pub(crate) fn after(self, ac: &Aircraft, damage: &Damage, wounds: &[Wound], now: f64) -> (Health, Damage) {
        let dt = (now - self.time).max(0.0);
        let was = self.shot;
        let mut h = Health { time: now, ..self };
        let mut d = *damage;
        if d.is_whole() && wounds.is_empty() {
            return (Health { time: now, ..Health::default() }, d);
        }
        // The fires of the rounds have burnt on.
        let burnt = h.shot.after(ac, &Controls::default(), dt);
        for p in Part::ALL {
            let i = p as usize;
            // One that the pilot broke off stays off.
            let broken = d.gone(p) && !h.shot.gone(p);
            h.shot.worn[i] = if broken { 0.0 } else { burnt.worn[i].min(d.worn[i]) };
            h.shot.fire[i] = if broken { 0.0 } else { burnt.fire[i].min(d.fire[i]) };
        }
        for wound in wounds {
            let room = spared(wound.part) - if spared(wound.part) < 1.0 { d.worn(wound.part) } else { 0.0 };
            let next = Wound { worn: (SOFTENS * wound.worn).min(room.max(0.0)), ..*wound }.on(ac, d);
            for i in 0..PARTS {
                let gone = next.worn[i] >= 1.0 && d.worn[i] < 1.0;
                h.shot.worn[i] = if gone { 1.0 } else { h.shot.worn[i] + next.worn[i] - d.worn[i] };
                h.shot.fire[i] = if next.fire[i] > d.fire[i] { next.fire[i] } else { h.shot.fire[i].min(next.fire[i]) };
            }
            (d, h.hit) = (next, Some(now));
        }
        let heals = h.heals();
        for p in Part::ALL {
            let i = p as usize;
            let was_off = d.off(p);
            // What the rounds and the fires have just added past the most.
            let over = (d.worn[i] - spared(p)).clamp(0.0, (h.shot.worn[i] - was.worn[i]).max(0.0));
            let less = if heals { (dt / HEALS).max(over).min(h.shot.worn[i]) } else { over };
            h.shot.worn[i] -= less;
            d.worn[i] = if d.worn[i] - less < 1e-9 { 0.0 } else { d.worn[i] - less };
            if heals {
                let out = (dt / DOUSES).min(h.shot.fire[i]);
                h.shot.fire[i] -= out;
                d.fire[i] = if d.fire[i] - out < 1e-9 { 0.0 } else { d.fire[i] - out };
            }
            if was_off && !d.off(p) && !h.grows.contains(&p) {
                h.grows.push(p);
            }
        }
        h.grows.retain(|&p| !d.off(p) && d.left(p) < GROWN);
        (h, d)
    }
}
