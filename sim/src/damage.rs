//! What is broken on an aircraft, as plain data in its state, and the
//! rules that change it.
//!
//! `Damage` holds two numbers for each `Part`. `worn` is the share of the
//! part's work that is lost: 0 is whole, and 1 is off the aircraft, or
//! stopped for good for an engine. `fire` is how hard the part burns, 0 to
//! 1. An event (a hit, an overload, a collision) adds wear with `struck`
//! or a fire with `lit`. `step` advances the fires with `after`.
//!
//! What the damage does to the flight:
//!
//! - `aero`: a worn strip loses that share of its lift and gains the drag
//!   of holes; one that is gone has no force. A worn control surface turns
//!   the flow by that much less. Engines and the propeller lose that share
//!   of their output. A stopped engine holds its propeller.
//! - `mass`: a part that is gone takes its mass along, and one that is
//!   nearly gone most of it.
//! - `ground`: a gear leg that is gone carries nothing, and a hull point
//!   on a part that is gone touches nothing.
//!
//! A whole aircraft flies to the bit as it would without this module.

use std::collections::BTreeMap;

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::aircraft::{Aircraft, Input, Strip, StripControl};
use crate::state::Controls;

/// The parts that can break. Left and right are the pilot's. A wing
/// reaches from the root to its tip, which is a part of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    LeftWing,
    RightWing,
    LeftTip,
    RightTip,
    LeftAileron,
    RightAileron,
    LeftFlap,
    RightFlap,
    LeftTail,
    RightTail,
    Elevator,
    Fin,
    Rudder,
    Fuselage,
    Propeller,
    MainRotor,
    TailRotor,
    /// The engine of the propeller or the rotors, or the jets in the aircraft's order.
    Engine1,
    Engine2,
    Engine3,
    Engine4,
    /// The gear leg on the centreline: a nose wheel or a tail wheel.
    CentreGear,
    LeftGear,
    RightGear,
    /// The fuel tanks, in the order of `Aircraft::tanks`.
    Tank1,
    Tank2,
    Tank3,
    Tank4,
}

pub const PARTS: usize = 28;

impl Part {
    pub const ALL: [Part; PARTS] = {
        use Part::*;
        [
            LeftWing, RightWing, LeftTip, RightTip, LeftAileron, RightAileron, LeftFlap, RightFlap, LeftTail, RightTail,
            Elevator, Fin, Rudder, Fuselage, Propeller, MainRotor, TailRotor, Engine1, Engine2, Engine3, Engine4, CentreGear, LeftGear,
            RightGear, Tank1, Tank2, Tank3, Tank4,
        ]
    };

    /// The engine or jet `i`.
    pub fn engine(i: usize) -> Part {
        [Part::Engine1, Part::Engine2, Part::Engine3, Part::Engine4][i]
    }

    /// The tank `i` of `Aircraft::tanks`.
    pub fn tank(i: usize) -> Part {
        [Part::Tank1, Part::Tank2, Part::Tank3, Part::Tank4][i]
    }

    /// The left or the right part of a pair, for a place at `y`.
    pub(crate) fn side(y: f64, left: Part, right: Part) -> Part {
        if y < 0.0 { left } else { right }
    }

    /// The gear leg at `y`, m from the centreline.
    pub(crate) fn gear(y: f64) -> Part {
        if y.abs() < 0.3 { Part::CentreGear } else { Part::side(y, Part::LeftGear, Part::RightGear) }
    }

    /// The part that a control of a strip is. A trim that turns the whole
    /// surface is no part of the elevator, which can go without it.
    pub(crate) fn control(c: &StripControl, strip: &Strip) -> Part {
        let y = strip.at.y;
        match c.input {
            Input::ElevatorTrim if c.chord_fraction > 0.9 => strip.part,
            Input::Aileron | Input::Spoiler | Input::FlightSpoiler | Input::GroundSpoiler => Part::side(y, Part::LeftAileron, Part::RightAileron),
            Input::Flap | Input::Slat => Part::side(y, Part::LeftFlap, Part::RightFlap),
            Input::Elevator | Input::ElevatorTrim => Part::Elevator,
            Input::Rudder => Part::Rudder,
        }
    }

    /// Whether it stays in the aircraft when nothing is left of its work.
    fn stays(self) -> bool {
        self.is_engine() || self == Part::Fuselage || self as usize >= Part::Tank1 as usize
    }

    pub(crate) fn is_gear(self) -> bool {
        matches!(self, Part::CentreGear | Part::LeftGear | Part::RightGear)
    }

    fn is_engine(self) -> bool {
        matches!(self, Part::Engine1 | Part::Engine2 | Part::Engine3 | Part::Engine4)
    }
}

/// See the top of this file. Written as the parts that are not whole.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "BTreeMap<Part, [f64; 2]>", into = "BTreeMap<Part, [f64; 2]>")]
pub struct Damage {
    /// By `Part as usize`.
    pub worn: [f64; PARTS],
    pub fire: [f64; PARTS],
}

impl Default for Damage {
    fn default() -> Damage {
        Damage { worn: [0.0; PARTS], fire: [0.0; PARTS] }
    }
}

impl From<BTreeMap<Part, [f64; 2]>> for Damage {
    fn from(parts: BTreeMap<Part, [f64; 2]>) -> Damage {
        parts.into_iter().fold(Damage::default(), |mut d, (part, [worn, fire])| {
            d.worn[part as usize] = worn;
            d.fire[part as usize] = fire;
            d
        })
    }
}

impl From<Damage> for BTreeMap<Part, [f64; 2]> {
    fn from(d: Damage) -> Self {
        Part::ALL.into_iter().map(|p| (p, [d.worn(p), d.fire(p)])).filter(|(_, v)| *v != [0.0; 2]).collect()
    }
}

/// Seconds that a fire at its hardest takes to destroy the part that
/// burns, and for a fire in a tank or an engine, the structure around it.
/// Estimates: a fuel fire weakens aluminium in about a minute.
const BURN_TIME: f64 = 40.0;
const SPREAD_TIME: f64 = 80.0;
/// Time constant with which an engine fire dies without fuel, s.
const FIRE_DIES: f64 = 5.0;
/// The share of its work below which a part comes to pieces: a choice.
const RAGS: f64 = 0.2;
/// How long a worn engine misses at a time, s, and the share of its power
/// that it then has. Estimates.
const MISS: f64 = 0.12;
const MISSING: f64 = 0.3;

impl Damage {
    pub fn is_whole(&self) -> bool {
        *self == Damage::default()
    }

    pub fn worn(&self, part: Part) -> f64 {
        self.worn[part as usize]
    }

    pub fn fire(&self, part: Part) -> f64 {
        self.fire[part as usize]
    }

    /// Whether the part is off the aircraft, or stopped for good.
    pub fn gone(&self, part: Part) -> bool {
        self.worn(part) >= 1.0
    }

    /// Whether the part is no longer on the aircraft.
    pub fn off(&self, part: Part) -> bool {
        self.gone(part) && !part.stays()
    }

    /// The share of its work that a part still does.
    pub fn left(&self, part: Part) -> f64 {
        1.0 - self.worn(part)
    }

    /// How much of the part itself is still there, to drag and to weigh:
    /// all of it until little of its work is left (`RAGS`), and then as
    /// much less, so that none of its forces ends or begins with a jump.
    pub fn there(&self, part: Part) -> f64 {
        (self.left(part) / RAGS).min(1.0)
    }

    /// What is left of the power at the propeller's shaft at a time: nothing
    /// without a propeller to turn. A worn engine runs rough: it misses for
    /// `MISS` at a time, the more often the more it is worn.
    pub fn shaft(&self, time: f64) -> f64 {
        let worn = self.worn(Part::Engine1);
        if self.gone(Part::Propeller) {
            return 0.0;
        }
        if worn == 0.0 {
            return 1.0;
        }
        let random = f64::from(noise::xxh32(noise::ENGINE_MISSES.key().0, &[(time / MISS) as u32])) / 4_294_967_296.0;
        (1.0 - worn) * if random < 0.5 * worn { MISSING } else { 1.0 }
    }

    /// The damage with another `share` of a part's work lost. A part that
    /// goes takes along what it carries.
    pub fn struck(mut self, ac: &Aircraft, part: Part, share: f64) -> Damage {
        let worn = &mut self.worn[part as usize];
        *worn = (*worn + share.max(0.0)).min(1.0);
        if *worn < 1.0 {
            return self;
        }
        // What leaves takes its fire along. An engine or a tank that is
        // spent stays, and burns on.
        let carried = ac.carried(part);
        for off in carried.iter().copied().chain((!part.stays()).then_some(part)) {
            self.fire[off as usize] = 0.0;
        }
        carried.into_iter().fold(self, |d, on| if d.gone(on) { d } else { d.struck(ac, on, 1.0) })
    }

    /// The damage with a part that burns at least as hard as `heat`.
    pub fn lit(mut self, part: Part, heat: f64) -> Damage {
        let fire = &mut self.fire[part as usize];
        *fire = fire.max(heat.clamp(0.0, 1.0));
        self
    }

    /// The damage with every fire out.
    pub fn doused(self) -> Damage {
        Damage { fire: [0.0; PARTS], ..self }
    }

    /// The damage `dt` seconds later. A fire wears its part, and the one in
    /// a tank or an engine the structure around it too. An engine's fire
    /// dies without fuel: the handbooks' first action against it.
    pub fn after(self, ac: &Aircraft, c: &Controls, dt: f64) -> Damage {
        if self.fire == [0.0; PARTS] {
            return self;
        }
        Part::ALL.into_iter().filter(|&p| self.fire(p) > 0.0).fold(self, |d, part| {
            let heat = self.fire(part);
            let mut d = d.struck(ac, part, heat * dt / BURN_TIME);
            if let Some(near) = ac.around(part) {
                d = d.struck(ac, near, heat * dt / SPREAD_TIME);
            }
            let shut = part.is_engine() && (c.cutoff || c.shut.get(part as usize - Part::Engine1 as usize) == Some(&true));
            if shut {
                let less = heat * (-dt / FIRE_DIES).exp();
                d.fire[part as usize] = if less < 0.01 { 0.0 } else { less };
            }
            d
        })
    }
}

/// The thickness of a lifting surface over its chord, for what meets it,
/// and the step in which a line looks for the fuselage, m.
const PLATE: f64 = 0.12;
const MARCH: f64 = 0.1;

/// Where a line from `from` along `way` enters the cube from -1 to 1, as
/// the share of the way; 0 if it starts inside.
fn into_cube(from: DVec3, way: DVec3) -> Option<f64> {
    let (mut enter, mut leave) = (0.0f64, 1.0f64);
    for i in 0..3 {
        if way[i].abs() < 1e-12 {
            if from[i].abs() > 1.0 {
                return None;
            }
            continue;
        }
        let (t0, t1) = ((-1.0 - from[i]) / way[i], (1.0 - from[i]) / way[i]);
        enter = enter.max(t0.min(t1));
        leave = leave.min(t0.max(t1));
    }
    (enter <= leave).then_some(enter)
}

/// Where a tank counts as in a wing, m from the centreline.
const IN_WING: f64 = 0.5;

impl Aircraft {
    /// The parts that go with one that goes.
    pub fn carried(&self, part: Part) -> Vec<Part> {
        let tanks = |side: f64| {
            let on = move |at: &DVec3| at.y * side > IN_WING;
            self.tanks.iter().enumerate().filter(move |(_, t)| on(&t.at)).map(|(i, _)| Part::tank(i))
        };
        // The gear is on the wing if the wing is below the centre of
        // gravity; a high wing's gear is on the fuselage.
        let gear = |leg: Part| self.strips.iter().filter(|s| s.main).map(|s| s.at.z).sum::<f64>().gt(&0.0).then_some(leg);
        match part {
            Part::LeftWing => [Part::LeftTip, Part::LeftAileron, Part::LeftFlap].into_iter().chain(gear(Part::LeftGear)).chain(tanks(-1.0)).collect(),
            Part::RightWing => [Part::RightTip, Part::RightAileron, Part::RightFlap].into_iter().chain(gear(Part::RightGear)).chain(tanks(1.0)).collect(),
            Part::Fin => vec![Part::Rudder],
            _ => Vec::new(),
        }
    }

    /// The structure that a fire in a tank or an engine reaches.
    fn around(&self, part: Part) -> Option<Part> {
        if part.is_engine() {
            return Some(Part::Fuselage);
        }
        let tank = (part as usize).checked_sub(Part::Tank1 as usize)?;
        Some(self.in_wing(self.tanks.get(tank)?.at).unwrap_or(Part::Fuselage))
    }

    /// The wing that a tank at a point is in, if it is in one.
    pub(crate) fn in_wing(&self, at: DVec3) -> Option<Part> {
        (at.y.abs() > IN_WING).then(|| Part::side(at.y, Part::LeftWing, Part::RightWing))
    }

    /// Where a part is, body axes from the centre of gravity: where its fire
    /// burns.
    pub fn place(&self, part: Part) -> DVec3 {
        let middle = |of: &mut dyn Iterator<Item = DVec3>| {
            let (sum, n) = of.fold((DVec3::ZERO, 0.0), |(sum, n), at| (sum + at, n + 1.0));
            if n > 0.0 { sum / n } else { DVec3::ZERO }
        };
        if let Some(tank) = (part as usize).checked_sub(Part::Tank1 as usize).and_then(|i| self.tanks.get(i)) {
            return tank.at;
        }
        if part.is_engine() {
            let jet = self.jets.get(part as usize - Part::Engine1 as usize);
            // Behind the propeller, or where a jet's flame comes out.
            let engine = || self.helicopter.as_ref().map_or(self.rotor.hub - DVec3::X, |h| 0.4 * h.main.hub - DVec3::X);
            return jet.map_or_else(engine, |j| j.nozzle);
        }
        if part.is_gear() {
            return middle(&mut self.contacts.iter().filter(|k| k.part() == part).map(|k| k.pos));
        }
        let moves = |s: &Strip| s.part == part || s.controls.iter().flatten().any(|c| Part::control(c, s) == part);
        match part {
            Part::Propeller => self.rotor.hub,
            Part::MainRotor => self.helicopter.as_ref().map_or(DVec3::ZERO, |h| h.main.hub),
            Part::TailRotor => self.helicopter.as_ref().map_or(DVec3::ZERO, |h| h.tail.hub),
            _ => middle(&mut self.strips.iter().filter(|s| moves(s)).map(|s| s.at)),
        }
    }

    /// The tank nearest to a point, if one is within `reach` metres. Body
    /// axes, from the centre of gravity.
    pub fn tank_near(&self, point: DVec3, reach: f64) -> Option<Part> {
        let (i, at) = self.tanks.iter().map(|t| t.at).enumerate().min_by(|a, b| a.1.distance(point).total_cmp(&b.1.distance(point)))?;
        (at.distance(point) < reach).then(|| Part::tank(i))
    }

    /// The part at a point on the aircraft, body axes from the centre of
    /// gravity: the fuselage or an engine inside the fuselage's circles, a
    /// lifting surface or the control on it near its strips, and a gear
    /// leg near its wheel. A point off them all belongs to the nearest.
    pub fn part_at(&self, point: DVec3) -> Part {
        let body = self.bodies.iter().find(|b| b.profile.len() > 1);
        let section = body.and_then(|b| {
            let p = &b.profile;
            let (nose, tail) = (p[0], p[p.len() - 1]);
            let x = point.x.clamp(tail[0], nose[0]);
            let i = p.windows(2).position(|w| x <= w[0][0] && x >= w[1][0])?;
            let t = (x - p[i][0]) / (p[i + 1][0] - p[i][0]);
            let lerp = |k: usize| p[i][k] + t * (p[i + 1][k] - p[i][k]);
            let off = DVec3::new(point.x - x, point.y - lerp(1), point.z - lerp(2)).length();
            Some((off - lerp(3), nose[0] - tail[0]))
        });
        if let Some((_, length)) = section.filter(|(off, _)| *off < 0.05) {
            return self.inside(point, length);
        }
        // How far off a strip's skin the point is, and which part is there.
        let strip = |s: &Strip| {
            let (a, b) = (s.horseshoe.a, s.horseshoe.b);
            let along = b - a;
            let t = ((point - a).dot(along) / along.length_squared()).clamp(0.0, 1.0);
            let from = point - (a + along * t);
            let u = from.dot(s.chord_dir) / s.chord + 0.25;
            let near = a + along * t + s.chord_dir * ((u.clamp(0.0, 1.0) - 0.25) * s.chord);
            let control = s.controls.iter().flatten().find(|c| c.chord_fraction < 0.9 && u > 1.0 - c.chord_fraction);
            (point.distance(near), control.map_or(s.part, |c| Part::control(c, s)))
        };
        let surfaces = self.strips.iter().map(strip);
        let legs = self.contacts.iter().map(|k| ((point.distance(k.pos) - 0.3).max(0.0), k.part()));
        let around = section.map(|(off, length)| (off, self.inside(point, length)));
        surfaces.chain(legs).chain(around).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(Part::Fuselage, |(_, part)| part)
    }

    /// Where a line from `a` to `b` first meets the airframe, as the share
    /// of the way, and the part there. Body axes, from the centre of
    /// gravity. The airframe is its lifting surfaces, each strip a plate
    /// `PLATE` of its chord thick, and the fuselage's circles.
    pub fn met(&self, a: DVec3, b: DVec3) -> Option<(f64, Part)> {
        let way = b - a;
        let surfaces = self.strips.iter().filter(|s| s.chord > 0.0).filter_map(|s| {
            let along = s.horseshoe.b - s.horseshoe.a;
            let middle = s.at + s.chord_dir * (0.25 * s.chord);
            // The way in the plate's own axes, each over its half width.
            // The span may be swept, so its axis is not square to the
            // chord: the point's chord is taken from the swept line.
            let across = s.normal.cross(s.chord_dir);
            let half = 0.5 * along.dot(across);
            let sweep = along.dot(s.chord_dir) / along.dot(across);
            let scaled = |v: DVec3| {
                let y = v.dot(across);
                DVec3::new((v.dot(s.chord_dir) - y * sweep) / (0.5 * s.chord), y / half.abs(), v.dot(s.normal) / (0.5 * PLATE * s.chord))
            };
            let t = into_cube(scaled(a - middle), scaled(way))?;
            let u = scaled(a + way * t - middle).x;
            let control = s.controls.iter().flatten().find(|c| c.chord_fraction < 0.9 && 0.5 * (u + 1.0) > 1.0 - c.chord_fraction);
            Some((t, control.map_or(s.part, |c| Part::control(c, s))))
        });
        let body = self.bodies.iter().find(|b| b.profile.len() > 1).and_then(|body| {
            let p = &body.profile;
            // Marched: the circles between two stations are a cone with
            // its axis bent, and the way through one is some metres long.
            let steps = (way.length() / MARCH).ceil().max(1.0) as usize;
            let within = |q: DVec3| {
                p.windows(2).any(|w| {
                    q.x <= w[0][0] && q.x >= w[1][0] && {
                        let t = (q.x - w[0][0]) / (w[1][0] - w[0][0]);
                        let lerp = |k: usize| w[0][k] + t * (w[1][k] - w[0][k]);
                        (q.y - lerp(1)).hypot(q.z - lerp(2)) < lerp(3)
                    }
                })
            };
            // Nothing to march where the way passes clear of the body.
            let reach = p.iter().map(|c| c[3]).fold(0.0, f64::max);
            let (nose, tail) = (DVec3::new(p[0][0], p[0][1], p[0][2]), DVec3::new(p[p.len() - 1][0], p[p.len() - 1][1], p[p.len() - 1][2]));
            let centre = 0.5 * (nose + tail);
            let t = (-(a - centre).dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0);
            if (a + way * t).distance(centre) > 0.5 * nose.distance(tail) + 2.0 * reach {
                return None;
            }
            let length = nose.x - tail.x;
            (0..=steps).map(|i| i as f64 / steps as f64).find(|&t| within(a + way * t)).map(|t| (t, self.inside(a + way * t, length)))
        });
        surfaces.chain(body).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// The part inside the fuselage's outline at a point.
    fn inside(&self, point: DVec3, length: f64) -> Part {
        if self.rotor.present() {
            let behind = self.rotor.hub.x - point.x;
            if behind < 0.03 * length {
                return Part::Propeller;
            }
            // The engine, its mount and its accessories: a fifth of the
            // fuselage, as on the 172S, the PC-21 and the F4U.
            if behind < 0.2 * length {
                return Part::Engine1;
            }
        }
        // A helicopter's engine is behind its mast.
        if self.helicopter.as_ref().is_some_and(|h| point.x < h.main.hub.x - 0.1 * length) {
            return Part::Engine1;
        }
        // A jet fills the aft half of the way from its intake to its nozzle.
        let jet = self.jets.iter().enumerate().filter(|(_, j)| point.x < 0.5 * (j.intake.x + j.nozzle.x) && point.x > j.nozzle.x - 0.5);
        jet.min_by(|a, b| (a.1.nozzle.y - point.y).abs().total_cmp(&(b.1.nozzle.y - point.y).abs()))
            .map_or(Part::Fuselage, |(i, _)| Part::engine(i))
    }
}
