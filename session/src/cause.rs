//! Why a flight ended: the occurrence category of the proximate cause of
//! a crash.
//!
//! The categories are those of the CAST/ICAO Common Taxonomy Team, whose
//! definitions are quoted at `Cause`: "Aviation Occurrence Categories,
//! Definitions and Usage Notes", version 4.7, December 2017
//! (<https://www.icao.int/sites/default/files/APAC/Meetings/2024/2024%20NASP%20Workshop/Supporting%20Documents/CAST-ICAO-Taxonomy-Occurrences.pdf>).
//!
//! `Past` is what a flight remembers of itself: how long it has been out of
//! control, its last roll on its wheels, for how long nothing has pushed
//! it, and the first thing that went wrong (`End`). `cause` names the
//! category from that and from the runways. Both are pure.
//!
//! The taxonomy leaves to an investigator what a simulator must decide by
//! numbers. Each such number here is an estimate, except where a source is
//! given.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use sim::geodesy::{self, Geodetic};
use sim::{Aircraft, Controls, Earth, Part, State, Telemetry};

use crate::airport::Site;

/// The categories, with their definitions and the usage notes that decide
/// between two of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cause {
    /// Controlled flight into terrain: "In-flight collision or near
    /// collision with terrain, water, or obstacle without indication of
    /// loss of control."
    Cfit,
    /// Loss of control, in flight: "Loss of aircraft control while, or
    /// deviation from intended flightpath, in flight." "Stalls are
    /// considered loss of control and are included here."
    LocI,
    /// Loss of control, ground: "Loss of aircraft control while the
    /// aircraft is on the ground."
    LocG,
    /// Abnormal runway contact: "Any landing or takeoff involving abnormal
    /// runway or landing surface contact." A runway here is one "in its
    /// broadest sense", a field too.
    Arc,
    /// Runway excursion: "A veer off or overrun off the runway surface."
    Re,
    /// Undershoot or overshoot: "A touchdown off the runway/helipad/helideck
    /// surface."
    Usos,
    /// Collision with obstacles during takeoff and landing: "Collision with
    /// obstacle(s) during takeoff or landing while airborne."
    Ctol,
    /// Ground collision: "Collision while taxiing to or from a runway in
    /// use."
    Gcol,
    /// System or component failure or malfunction, non-powerplant: "Failure
    /// or malfunction of an aircraft system or component other than the
    /// powerplant." It includes parts that separate from the aircraft, and
    /// takes the place of LOC-I where the failure is why control was lost.
    ScfNp,
    /// The same, powerplant: "Failure or malfunction of an aircraft system
    /// or component related to the powerplant."
    ScfPp,
    /// Fuel related: "One or more powerplants experienced reduced or no
    /// power output due to fuel exhaustion, fuel starvation/mismanagement".
    Fuel,
    /// Fire or smoke, non-impact: a fire "which is not the result of
    /// impact".
    FNi,
    /// Turbulence encounter: "In-flight turbulence encounter." It includes
    /// turbulence "in clear air, mountain wave, mechanical, and/or
    /// cloud-associated". Here, a wing that it breaks. Control that is lost
    /// in it is `LocI`: CFIT's notes send control lost "(induced by crew,
    /// weather or equipment failure)" there. The steady sink behind a hill
    /// is no turbulence, and a flight that it carries into the ground is
    /// `Cfit`.
    Turb,
    /// Midair collisions: "collisions between aircraft in flight".
    Mac,
    /// Shot down. This is no category of the taxonomy, which would have acts
    /// of war under "Security related" (SEC). It is what fighter pilots say
    /// on the radio, "Target destroyed" (Multi-Service Brevity Codes,
    /// FM 1-02.1, June 2005: SPLASH(ED), air to air).
    Splashed,
    /// Unknown or undetermined: the flight was wrecked before it was seen.
    Unk,
}

impl Cause {
    pub const ALL: [Cause; 16] = [
        Cause::Cfit, Cause::LocI, Cause::LocG, Cause::Arc, Cause::Re, Cause::Usos, Cause::Ctol, Cause::Gcol,
        Cause::ScfNp, Cause::ScfPp, Cause::Fuel, Cause::FNi, Cause::Turb, Cause::Mac, Cause::Splashed, Cause::Unk,
    ];

    /// The category's code, and the word for one that was shot down.
    pub fn code(self) -> &'static str {
        match self {
            Cause::Cfit => "CFIT",
            Cause::LocI => "LOC-I",
            Cause::LocG => "LOC-G",
            Cause::Arc => "ARC",
            Cause::Re => "RE",
            Cause::Usos => "USOS",
            Cause::Ctol => "CTOL",
            Cause::Gcol => "GCOL",
            Cause::ScfNp => "SCF-NP",
            Cause::ScfPp => "SCF-PP",
            Cause::Fuel => "FUEL",
            Cause::FNi => "F-NI",
            Cause::Turb => "TURB",
            Cause::Mac => "MAC",
            Cause::Splashed => "SPLASHED",
            Cause::Unk => "UNK",
        }
    }
}

/// How long the aircraft must be out of control, s, for that to be the
/// cause, and how long under control again for it to be over. A pull that
/// stalls the wing in the last moment before a hill is no loss of control.
const ADRIFT: f64 = 1.0;
const RECOVERED: f64 = 3.0;

/// An attitude that no pilot means near the ground, with the wing not
/// stalled: a spiral dive, banked more than 60 degrees with the nose more
/// than 10 below the horizon, or the nose more than 45 below it. 60 degrees
/// is where 14 CFR 91.307(c) begins to ask for parachutes, and 10 where the
/// Airplane Upset Recovery Training Aid (revision 2, 2008) begins an
/// upset; that they are asked for together, and the 45, are estimates.
const BANKED: f64 = 60.0;
const DIVES: f64 = 10.0;
const PLUNGES: f64 = 45.0;

/// How long nothing has pushed an aircraft that is down for want of power, s.
const POWERLESS: f64 = 5.0;

/// How long after its wheels met the ground a landing still is one, s, and
/// how long in the air ends a roll: a bounce is shorter.
const LANDS: f64 = 3.0;
const BOUNCES: f64 = 1.0;

/// For how long after it one that rolled off an edge is still on its way
/// down, s. Nearly fast enough to fly, it falls slowly.
const FALLS: f64 = 10.0;
/// How far down an edge goes, m: no runway falls so far in a bounce.
const EDGE: f64 = 0.5;

/// How long after the wheels have left the ground a take-off still is one, s.
const TAKES_OFF: f64 = 60.0;

/// The fastest a landing is, over the speed at which the aircraft stalls
/// (`flight::stall_speed`): an approach is flown at 1.3 of it. And the
/// steepest its path to the surface, and the surface itself, degrees.
const FAST: f64 = 1.8;
const SLOPES: f64 = 12.0;
const STEEP: f64 = 15.0;

/// How far off a runway a landing is still meant for it, m.
const SHORT: f64 = 1000.0;

/// After so long in the air under control, s, what broke did not end the
/// flight.
const FLOWN: f64 = 20.0;

/// What the aircraft met first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Met {
    /// The ground or the water.
    Ground,
    /// A building, a tree, a bridge.
    Obstacle,
    /// Nothing: it broke in the air.
    Air,
    /// Nothing: a gust broke a wing that would have borne the rest.
    Gust,
    /// Nothing: a fire took a part.
    Fire,
    Aircraft,
    Rounds,
}

/// Why nothing pushes the aircraft.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Powerless {
    /// The tanks are dry, or the pilot shut the fuel off.
    Fuel,
    /// An engine or a propeller that is no more.
    Broken,
    /// The same, by an enemy's rounds.
    Shot,
}

/// A roll on the wheels: where it began, rad, whether from the air, and
/// then as in a landing (`End::lands`), how long it has lasted, s, and how
/// high it was at last, m over the ellipsoid.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Roll {
    pub from: [f64; 2],
    pub landed: bool,
    pub lands: bool,
    pub lasted: f64,
    pub height: f64,
}

impl Roll {
    /// Whether it is more than a landing that has just touched down.
    fn taxied(&self) -> bool {
        !self.landed || self.lasted >= LANDS
    }

    /// Whether the aircraft, so long after it, s, and so high, has not flown
    /// since but rolled off an edge.
    fn dropped(&self, aloft: f64, height: f64) -> bool {
        aloft < FALLS && height < self.height - EDGE
    }
}

/// How a flight was as the first thing went wrong with it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct End {
    pub met: Met,
    /// Where, latitude and longitude, rad.
    pub at: [f64; 2],
    /// It was out of control.
    pub adrift: bool,
    /// Nothing had pushed it for long.
    pub powerless: Option<Powerless>,
    /// It was on its wheels, or had just been.
    pub roll: Option<Roll>,
    /// It had just taken off.
    pub takeoff: bool,
    /// It was as slow as in a landing, and its path as shallow.
    pub lands: bool,
}

/// What a flight remembers for `cause`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Past {
    /// How long it has been out of control, s, and how long not since.
    pub adrift: f64,
    pub steady: f64,
    /// How long nothing has pushed it in the air, s, and why.
    pub silent: f64,
    pub powerless: Option<Powerless>,
    /// The last roll on its wheels, and how long since, s.
    pub roll: Option<Roll>,
    pub aloft: f64,
    /// An enemy's rounds have hurt it.
    pub hit: bool,
    /// The first thing that went wrong.
    pub first: Option<End>,
}

/// Whether nobody would fly so on purpose.
fn out_of_control(t: &Telemetry) -> bool {
    // A main rotor so slow that its blades stall.
    if t.rotor.is_some_and(|r| r.stalled) {
        return true;
    }
    let (bank, down) = (t.roll.to_degrees().abs(), -t.pitch.to_degrees());
    t.stalled || (bank > BANKED && down > DIVES) || down > PLUNGES
}

/// Why nothing pushes the aircraft, if nothing does.
fn powerless(ac: &Aircraft, s: &State, c: &Controls, hit: bool) -> Option<Powerless> {
    let broken = if hit { Powerless::Shot } else { Powerless::Broken };
    if !sim::fuel::supplied(ac, s) {
        return Some(if hit { Powerless::Shot } else { Powerless::Fuel });
    }
    let dead = |i: usize| s.damage.gone(Part::engine(i));
    if ac.jets.is_empty() {
        let gone = ac.engine.is_some() && (dead(0) || s.damage.gone(Part::Propeller));
        return if gone { Some(broken) } else { c.cutoff.then_some(Powerless::Fuel) };
    }
    let shut = |i: usize| c.cutoff || c.shut[i];
    let engines = 0..ac.jets.len();
    if !engines.clone().all(|i| dead(i) || shut(i)) {
        return None;
    }
    Some(if engines.into_iter().any(dead) { broken } else { Powerless::Fuel })
}

/// Whether a wing went only because the air moves otherwise than its mean:
/// what the pilot asked of it would have done it no harm. The gust's share
/// of the lift is that of a steady gust on a straight wing, 2 pi A / (A + 2)
/// for each radian (L. Prandtl's lifting line).
fn gusts(ac: &Aircraft, earth: &Earth, (before, after): (&State, &State), dt: f64) -> bool {
    let wings = [Part::LeftWing, Part::RightWing];
    if !wings.into_iter().any(|p| after.damage.gone(p) && !before.damage.gone(p)) {
        return false;
    }
    let local = geodesy::local(before.pos);
    let moved = sim::aero::air_at(ac, earth, before, &local);
    let mean = sim::aero::air_data(before, moved.air, earth.wind_near(&before.around, before.time, before.pos));
    let aspect = ac.wing_span * ac.wing_span / ac.wing_area;
    let slope = std::f64::consts::TAU * aspect / (aspect + 2.0);
    let weight = sim::mass::properties(ac, before).mass * sim::atmosphere::G0;
    let gust = slope * (moved.alpha - mean.alpha) * moved.qbar * ac.wing_area / weight;
    let strain = sim::structure::strain(ac, before, before.load_factor - gust, mean.qbar, mean.mach);
    let without = sim::structure::after_strain(ac, before.damage, &strain, dt);
    wings.into_iter().all(|p| without.worn(p) <= before.damage.worn(p))
}

/// Whether `after` has lost a part that `before` still had, `any` or one
/// that the aircraft needs to fly. Without power it glides (`powerless`).
fn lost(before: &State, after: &State, any: bool) -> bool {
    use Part::*;
    let needs = |p| any || matches!(p, Fuselage | LeftWing | RightWing | LeftTip | RightTip | LeftTail | RightTail | Fin | Elevator | Rudder | LeftAileron | RightAileron | MainRotor | TailRotor);
    Part::ALL.into_iter().any(|p| needs(p) && after.damage.gone(p) && !before.damage.gone(p))
}

impl Past {
    fn is_adrift(&self) -> bool {
        self.adrift >= ADRIFT && self.steady < RECOVERED
    }

    /// The past `dt` seconds later, in which the flight went from `before`
    /// to `after`, where the instruments show `t`.
    pub fn after(self, ac: &Aircraft, earth: &Earth, (before, after): (&State, &State), controls: &Controls, t: &Telemetry, dt: f64) -> Past {
        if before.crashed || dt <= 0.0 {
            return self;
        }
        // The first that went wrong counts, not the last. A leg or a flap
        // that is lost in the air is not what ends a flight.
        let ends = |end: &End| after.crashed || lost(before, after, !matches!(end.met, Met::Air | Met::Fire | Met::Rounds));
        let first = self.first.or_else(|| (after.crashed || lost(before, after, true)).then(|| self.end(ac, earth, before, after, dt)).filter(ends));
        if after.crashed || first != self.first {
            return Past { first, ..self };
        }
        let mut next = self;
        if t.on_ground {
            let at = [t.lat, t.lon];
            let height = geodesy::from_ecef(after.pos).height;
            let begun = self.roll.filter(|roll| self.aloft < BOUNCES || roll.dropped(self.aloft, height));
            // The first thing seen of a flight that starts on its wheels
            // is no landing.
            let roll = begun.unwrap_or_else(|| Roll { from: at, landed: self.aloft > 0.0, lands: lands(ac, earth, before), lasted: 0.0, height: 0.0 });
            next.roll = Some(Roll { lasted: roll.lasted + dt, height, ..roll });
            next.aloft = 0.0;
            next.steady += dt;
            if roll.lasted > LANDS {
                (next.adrift, next.silent, next.powerless) = (0.0, 0.0, None);
            }
        } else {
            next.aloft += dt;
            if out_of_control(t) {
                (next.adrift, next.steady) = (self.adrift + dt, 0.0);
            } else {
                next.steady += dt;
                next.adrift = if next.steady < RECOVERED { self.adrift } else { 0.0 };
            }
            next.powerless = powerless(ac, after, controls, self.hit);
            next.silent = if next.powerless.is_some() { self.silent + dt } else { 0.0 };
            if next.steady.min(next.aloft) > FLOWN {
                next.first = None;
            }
        }
        if after.damage.is_whole() {
            (next.hit, next.first) = (false, None);
        }
        next
    }

    /// How the flight was before what happens between two states `dt`
    /// seconds apart.
    fn end(&self, ac: &Aircraft, earth: &Earth, before: &State, after: &State, dt: f64) -> End {
        let was = sim::telemetry(ac, earth, before);
        // Where it would be had nothing stopped it.
        let on = State { pos: before.pos + before.vel * dt, damage: before.damage, ..*before };
        // On a slope the ground beside it is the nearer.
        let near = |s: &State| {
            let (local, reach) = (geodesy::local(s.pos), ac.skeleton.reach);
            [[0.0, 0.0], [reach, 0.0], [-reach, 0.0], [0.0, reach], [0.0, -reach]].into_iter().any(|[north, east]| {
                let at = local.offset(DVec3::new(north, east, 0.0));
                local.geodetic.height - (earth.ground)(at.lat, at.lon) < reach
            })
        };
        let met = if sim::solid::strikes(ac, earth.solids, before, &on) {
            Met::Obstacle
        } else if was.on_ground || near(before) || near(&on) || near(after) {
            Met::Ground
        } else if self.hit {
            Met::Rounds
        } else if before.damage.fire.iter().any(|&fire| fire > 0.0) {
            Met::Fire
        } else if gusts(ac, earth, (before, after), dt) {
            Met::Gust
        } else {
            Met::Air
        };
        self.met(ac, earth, before, &was, met, after.damage.gone(Part::MainRotor))
    }

    fn met(&self, ac: &Aircraft, earth: &Earth, before: &State, was: &Telemetry, met: Met, bumped: bool) -> End {
        let height = geodesy::from_ecef(before.pos).height;
        // Or it has just rolled off an edge, and falls.
        let rolls = was.on_ground || self.roll.is_some_and(|r| (r.landed && r.lasted < LANDS && self.aloft < BOUNCES) || r.dropped(self.aloft, height));
        End {
            met,
            at: [was.lat, was.lon],
            // Nothing but the way it is flown breaks a main rotor in the air.
            adrift: self.is_adrift() || (met == Met::Air && bumped),
            powerless: self.powerless.filter(|_| self.silent >= POWERLESS),
            // One that touches down as it breaks has not rolled yet.
            roll: self.roll.filter(|_| rolls),
            takeoff: self.roll.is_some_and(|roll| roll.taxied()) && self.aloft < TAKES_OFF,
            lands: lands(ac, earth, before),
        }
    }

    /// The past of a flight that an enemy's rounds (`Met::Rounds`) or
    /// another aircraft took from `before` to `after`.
    pub fn fought(self, ac: &Aircraft, earth: &Earth, (before, after): (&State, &State), met: Met) -> Past {
        let hit = self.hit || (met == Met::Rounds && before.damage != after.damage);
        let ends = after.crashed && !before.crashed;
        if ends || (self.first.is_none() && lost(before, after, false)) {
            let end = self.met(ac, earth, before, &sim::telemetry(ac, earth, before), met, false);
            return Past { hit, first: Some(end), ..self };
        }
        Past { hit, ..self }
    }
}

/// Whether an aircraft that meets the surface lands on it.
fn lands(ac: &Aircraft, earth: &Earth, s: &State) -> bool {
    let (path, slope) = steepness(earth, s);
    let slow = sim::telemetry(ac, earth, s).ias < FAST * crate::flight::stall_speed(ac);
    // A helicopter comes down as steeply as it likes.
    if ac.helicopter.is_some() {
        return slow && slope < SLOPES.to_radians();
    }
    path < STEEP.to_radians() && slope < SLOPES.to_radians() && slow
}

/// The angle between the path and the surface under the aircraft, rad: over
/// a slope that it flies into, more than its path's own. And how steep that
/// surface is.
fn steepness(earth: &Earth, s: &State) -> (f64, f64) {
    /// What a slope is measured over, m each way.
    const BASE: f64 = 5.0;
    let speed = s.vel.length();
    let local = geodesy::local(s.pos);
    let ahead = local.frame.conjugate() * (s.vel / speed.max(1.0));
    let ground = |north: f64, east: f64| {
        let at = local.offset(DVec3::new(north, east, 0.0));
        (earth.ground)(at.lat, at.lon)
    };
    let rise = DVec3::new(ground(BASE, 0.0) - ground(-BASE, 0.0), ground(0.0, BASE) - ground(0.0, -BASE), 0.0) / (2.0 * BASE);
    let out = DVec3::new(-rise.x, -rise.y, -1.0).normalize();
    ((-ahead.dot(out)).clamp(-1.0, 1.0).asin(), (-out.z).clamp(-1.0, 1.0).acos())
}

/// How far a place is from a runway's surface, m; 0 on it.
fn off(site: &Site, [lat, lon]: [f64; 2]) -> f64 {
    let from = site.frame.conjugate() * (geodesy::to_ecef(Geodetic { lat, lon, height: 0.0 }) - site.centre);
    let (sin, cos) = site.heading.sin_cos();
    let past = |along: f64, half: f64| (along.abs() - half).max(0.0);
    past(from.x * cos + from.y * sin, site.length / 2.0).hypot(past(from.y * cos - from.x * sin, site.width / 2.0))
}

/// The category of the proximate cause of a crash, from the flight's past
/// and the runways about the place.
pub fn cause(past: &Past, runways: &[Site]) -> Cause {
    let Some(end) = past.first else { return Cause::Unk };
    let nearest = |at| runways.iter().map(|site| off(site, at)).fold(f64::INFINITY, f64::min);
    let on = |at| nearest(at) == 0.0;
    match end.met {
        Met::Rounds => return Cause::Splashed,
        Met::Aircraft => return Cause::Mac,
        Met::Air if !end.adrift => return Cause::ScfNp,
        Met::Gust if !end.adrift => return Cause::Turb,
        Met::Fire if !end.adrift => return Cause::FNi,
        _ => {}
    }
    if end.adrift {
        return Cause::LocI;
    }
    if let Some(why) = end.powerless.filter(|_| !end.roll.is_some_and(|roll| roll.taxied())) {
        return match why {
            Powerless::Fuel => Cause::Fuel,
            Powerless::Broken => Cause::ScfPp,
            Powerless::Shot => Cause::Splashed,
        };
    }
    // Wheels that meet a hill in full flight are no landing.
    if let Some(roll) = end.roll.filter(|roll| roll.taxied() || roll.lands) {
        return match () {
            _ if on(roll.from) && !on(end.at) => Cause::Re,
            _ if !roll.taxied() => touchdown(nearest(roll.from)),
            _ if end.met == Met::Obstacle => Cause::Gcol,
            _ => Cause::LocG,
        };
    }
    let near = nearest(end.at) < SHORT;
    match end.met {
        Met::Obstacle if end.takeoff || (end.lands && near) => Cause::Ctol,
        Met::Obstacle => Cause::Cfit,
        _ if !end.lands => Cause::Cfit,
        _ if end.takeoff => Cause::Arc,
        _ => touchdown(nearest(end.at)),
    }
}

/// A landing that went wrong, so far off the nearest runway, m.
fn touchdown(off: f64) -> Cause {
    if off > 0.0 && off < SHORT { Cause::Usos } else { Cause::Arc }
}
