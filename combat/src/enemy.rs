//! An enemy aircraft and its pilot. The aircraft is one as the player's
//! and flies by the same `sim::step`; the pilot has the same stick,
//! pedals and throttle, and no force on it but the air's.
//!
//! The pilot works at three rates, each by the round's steps:
//!
//! - `think`, ten times a second: what to do (`Mind`), and thus the way
//!   to go (`Order`). It patrols round its post. It goes after a player
//!   it sees, and shoots at it in bursts, by the gunsight's sum
//!   (`sight::lead`) and an eye that errs. It breaks away from one that
//!   aims at it, once it has noticed. One that it no longer sees, behind a
//!   hill or in a cloud (`look`), it follows for some seconds to where it
//!   should be. It keeps clear of what is in the way, and of the ground,
//!   above all.
//! - `hands`, fifty times a second: the bank, the load factor and the
//!   rudder that go that way, and the forces on the controls that give
//!   them. The forces are found as the autopilot finds them, by
//!   incremental nonlinear dynamic inversion (Sieberling, Chu and
//!   Mulder, J. Guidance, Control and Dynamics 33(6), 2010), from the
//!   aircraft's own model: no gains for each aircraft.
//! - `sim::step`, each step.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use glam::{DQuat, DVec3};
use noise::{COMBAT_PILOT, xxh32};
use serde::{Deserialize, Serialize};
use sim::armament::Guns;
use sim::atmosphere::G0;
use sim::geodesy::gravity::normal_gravity;
use sim::geodesy::{self, Geodetic};
use sim::wind::{Around, Slow};
use sim::{Aircraft, Controls, DT, Earth, State};

use crate::round::Gun;
use crate::{look, sight};

/// Steps between two thoughts, and between two moves of the hands.
const THINKS: u64 = 25;
const MOVES: u64 = 5;

/// How far an enemy sees the player, m: ahead of its wings, and behind; and
/// what share of the second a beginner does.
const SEES: f64 = 4500.0;
const SEES_BEHIND: f64 = 1500.0;
const BEGINS: f64 = 0.4;

/// How far it sees one that it is after, m.
pub const KEEPS: f64 = 6300.0;

/// From how far off one on patrol comes to the player, m: a game's number.
const COMES: f64 = 3000.0;

/// How long it follows one that it no longer sees, s: a beginner, and what
/// an ace adds.
const LOSES: f64 = 1.0;
const LOSES_ACE: f64 = 7.0;

/// The area of an aircraft as another sees it, from any side, as a share of
/// its wing's: a flat plate's mean (Cauchy). The fuselage is left out.
const SEEN: f64 = 0.5;

/// A turn at more than so many g tires it. How long it keeps that up, s, a
/// beginner, and what an ace adds; how long it then rests; and at how many
/// g it turns meanwhile. Two who circle after each other would else do so
/// for ever: who holds on gets a shot. A game's numbers.
const TIRING: f64 = 2.0;
const TIRES: f64 = 12.0;
const TIRES_ACE: f64 = 24.0;
const RESTS: f64 = 7.0;
const RESTING: f64 = 1.6;

/// How near, m, and how well aimed, rad, a player behind it is a threat.
const THREAT: f64 = 1100.0;
const AIMED: f64 = 0.2;

/// How long a beginner takes to notice one, s.
const NOTICES: f64 = 5.0;

/// How long before they meet a beginner turns off from a player that comes
/// head on, s; one of the skill `BOLD` does not.
const SHIES: f64 = 8.0;
const BOLD: f64 = 0.5;

/// The load factor a beginner pulls, in a propeller aircraft and in a jet,
/// and an ace: estimates. The circle at the same load factor is as much
/// wider as the square of the speed, and with it the time that a player
/// needs to come round behind.
const TIMID: f64 = 3.5;
const TIMID_JET: f64 = 2.0;
const HARD: f64 = 6.5;

/// How near it shoots from, m, a beginner and what an ace adds, and how
/// much sooner at one that comes nearer, s; how well it must think it aims
/// to begin a burst, rad, and to go on with it; and how far its eye is
/// off, rad.
const SHOOTS: f64 = 350.0;
const SHOOTS_ACE: f64 = 300.0;
const SOONER: f64 = 1.0;
const SURE: f64 = 0.04;
const GOES_ON: f64 = 0.09;
const ERRS: f64 = 0.045;
const ERRS_ACE: f64 = 0.003;

/// What the guns do in a second, in hits of a 20 mm shell, with which a
/// burst is as long as that; weaker guns fire longer, up to twice. The six
/// guns of the Corsair do 28.
const WEIGHT: f64 = 28.0;

/// How near behind the player it settles, m, and within what angle of the
/// player's tail, rad; how long until it is settled, s, and how long until
/// that is gone when it is shaken off. One settled turns as hard as an ace,
/// does not tire, and shoots from as far off. A worse one than `ADEPT`
/// settles in part only. Who leaves an enemy there is shot down, and who
/// breaks away seldom is: a game's numbers.
const BEHIND: f64 = 1200.0;
const ASTERN: f64 = 1.0;
const SETTLES: f64 = 7.0;
const SHAKES: f64 = 1.0;
const ADEPT: f64 = 0.5;

/// Once settled, how long from one burst to the next, s, how much longer a
/// burst is, s, and what share of the error of its eye is left.
const LOOKS: f64 = 0.4;
const HOLDS_ON: f64 = 1.5;
const STEADY: f64 = 0.4;

/// How fast it brings the sight to the player, 1/s.
const TRACKS: f64 = 2.0;

/// The most guns an enemy has.
pub const GUNS: usize = 8;

/// How much of what the airframe bears it uses, load and speed: an
/// estimate.
const SPARES: f64 = 0.92;

/// How long it goes on breaking away after the last threat, s.
const SHAKEN: f64 = 3.0;

/// How long before they meet it turns off from a player that comes head on,
/// s: one to roll, and the others to be 50 m aside, whatever the player
/// does. An estimate.
const PASSES: f64 = 3.2;

/// The least height it keeps above the ground ahead of it, m.
const CLEAR: f64 = 200.0;

/// The steepest climb it counts on to clear the ground: a slope that a
/// piston fighter holds for a minute.
const CLIMBS: f64 = 0.12;

/// The load factor it counts on to come out of a dive, and the rate it
/// rolls at first, rad/s.
const PULLS: f64 = 3.0;
const ROLLS: f64 = 1.0;

/// How fast it counts on to slow down, m/s^2: what an idling jet does.
const SLOWS: f64 = 1.5;

/// The most it turns at a time, rad.
const ROUND: f64 = 1.4;

/// The attached share of the wing's flow under which it eases the pull: in
/// the buffet, short of the stall at 0.6 (`sim::telemetry`). The autopilot
/// stops sooner (`session::autopilot::PROTECT`).
const PROTECT: f64 = 0.78;

/// The most lift coefficient it asks of a wing: short of that of a plain
/// one's stall, 1.4 to 1.6.
const LIFT: f64 = 1.2;

/// The share of it that a beginner dares.
const SHY: f64 = 0.7;

/// How fast the hand moves a force, of the most it has, 1/s, and the
/// force the controls' effect is measured with.
const FORCE_RATE: f64 = 4.0;
const PROBE: f64 = 0.05;
const LEAST_EFFECT: f64 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mind {
    /// Round its post.
    Patrol,
    /// After the player.
    Attack,
    /// Away from the player's guns.
    Evade,
}

/// What the pilot is about to do with the aircraft.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Order {
    /// The way to go, a unit vector, ECEF.
    pub way: DVec3,
    /// The most load factor for it.
    pub pull: f64,
    /// The true airspeed, m/s.
    pub speed: f64,
}

/// Who decides where an enemy goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Role {
    /// Its own mind.
    #[default]
    Fight,
    /// A lesson does: it goes the way of the order, and holds the trigger
    /// or not. It still keeps clear of the ground and of other aircraft.
    Told { order: Order, fires: bool },
}

/// Where an enemy patrols: a circle about a point, ECEF, m, at the
/// point's height, to the right or to the left.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Post {
    pub at: DVec3,
    pub radius: f64,
    pub right: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Enemy {
    /// Its place in `Combat::targets`, which its position and its
    /// damage are in too.
    pub target: usize,
    pub state: State,
    pub controls: Controls,
    pub post: Post,
    /// 0 for a beginner to 1 for an ace.
    pub skill: f64,
    #[serde(default)]
    pub role: Role,
    pub mind: Mind,
    pub order: Order,
    /// When it was last aimed or shot at, on the round's clock, and since
    /// when it has been.
    pub threatened: Option<f64>,
    pub since: Option<f64>,
    /// When it last saw the player, and how it flew.
    #[serde(default)]
    pub saw: Option<Seen>,
    /// How tired it is of hard turns, 0 to 1, and whether it rests.
    #[serde(default)]
    pub tired: f64,
    #[serde(default)]
    pub rests: bool,
    /// How well settled it is behind the player, 0 to 1.
    #[serde(default)]
    pub settled: f64,
    /// Its finger is on the trigger.
    pub fires: bool,
    /// When its last burst began.
    #[serde(default)]
    pub burst: Option<f64>,
    pub guns: [Gun; GUNS],
    /// The angular acceleration for all the force there is, pitch, roll
    /// and yaw, rad/s^2, as last measured.
    effect: [f64; 3],
    /// The lift coefficient it dares, learnt as the flow lets go.
    lift: f64,
}

/// Where the player was and how it moved, when an enemy last saw it, ECEF.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub time: f64,
    pub pos: DVec3,
    pub vel: DVec3,
}

/// What of the player an enemy goes by.
#[derive(Clone, Copy, Debug)]
pub struct Player {
    pub pos: DVec3,
    pub vel: DVec3,
    /// m/s^2.
    pub acc: DVec3,
    pub att: DQuat,
    pub flies: bool,
    /// It is shot at.
    pub game: bool,
    /// Others enough go after it.
    pub hunted: bool,
    /// The time, UTC, that the clouds between are by, and the light
    /// (`look::sees`).
    pub utc: Option<f64>,
    /// What changes slowly of the air about it, which its enemies fly in too:
    /// a session record holds the player's, so a replay is exact.
    pub air: Option<Slow>,
    pub light: look::Light,
}

/// Something to keep clear of: where it is, how fast it moves, and how
/// far to pass from its middle.
#[derive(Clone, Copy, Debug)]
pub struct Hazard {
    pub pos: DVec3,
    pub vel: DVec3,
    pub radius: f64,
    /// How long before it meets it it turns away, s.
    pub look: f64,
}

/// The speed at which the aircraft can just pull `load`, m/s: with the
/// lift coefficient `LIFT`.
fn corner(ac: &Aircraft, density: f64, load: f64) -> f64 {
    (2.0 * load * ac.mass * G0 / (density * ac.wing_area * LIFT)).sqrt()
}

/// A start in the air: level at a height, a heading and a true airspeed,
/// not in trim: the pilot has it so within a second.
pub fn start(ac: &Aircraft, target: usize, at: Geodetic, heading: f64, speed: f64, post: Post, skill: f64) -> Enemy {
    let gear = if ac.gear_time.is_some() { 1.0 } else { 0.0 };
    let controls = Controls { throttle: 0.85, gear, ..Controls::default() };
    let state = State::at(at, heading, speed).airborne(ac, &controls);
    Enemy {
        target,
        state,
        controls,
        post,
        skill,
        role: Role::Fight,
        tired: 0.0,
        rests: false,
        settled: 0.0,
        mind: Mind::Patrol,
        order: Order { way: state.vel.normalize(), pull: 2.0, speed },
        threatened: None,
        since: None,
        saw: None,
        fires: false,
        burst: None,
        guns: [Gun::default(); GUNS],
        effect: [1.0; 3],
        lift: LIFT,
    }
}

impl Enemy {
    /// Whether it thinks at a step: not all enemies at the same one.
    pub fn thinks(&self, step: u64) -> bool {
        (step + 3 * self.target as u64) % THINKS == 0 || step == 0
    }

    /// A step further on. `step` is the round's count, and `hazards`
    /// are asked for as it thinks.
    pub fn advance(self, ac: &Aircraft, earth: &Earth, player: &Player, hazards: &[Hazard], place: [u32; 3], step: u64) -> Enemy {
        let thinks = self.thinks(step);
        let e = if thinks { think(self, ac, earth, player, hazards, place, step as f64 * DT) } else { self };
        let e = if thinks || (step + 3 * e.target as u64) % MOVES == 0 { hands(e, ac, earth, thinks) } else { e };
        Enemy { state: flown(ac, earth, e.state, &e.controls, player.air), ..e }
    }

    /// Shot down: a step further on, its engine stopped and nobody at
    /// the controls, which lie where they fell.
    pub fn falls(self, ac: &Aircraft, earth: &Earth, player: &Player, place: [u32; 3]) -> Enemy {
        let lies = random(place, self.target, 0, 9) - 0.5;
        let controls = Controls { throttle: 0.0, cutoff: true, pitch: -0.15, roll: 0.5 * lies.signum() + 0.4 * lies, yaw: 0.0, ..self.controls };
        Enemy { state: flown(ac, earth, self.state, &controls, player.air), controls, fires: false, ..self }
    }
}

/// `s` a step further on, in the player's air (`Player::air`).
fn flown(ac: &Aircraft, earth: &Earth, s: State, controls: &Controls, air: Option<Slow>) -> State {
    let s = State { around: air.map_or(s.around, |air| Around::of(air, s.time)), ..s };
    sim::step(ac, earth, &s, controls, DT)
}

/// A number from 0 to 1 for an enemy's choice, from the world's seed.
fn random(place: [u32; 3], target: usize, turn: u32, value: u32) -> f64 {
    xxh32(COMBAT_PILOT.key().0, &[place[0], place[1], place[2], target as u32, turn, value]) as f64 / 4_294_967_296.0
}

/// What it does next, and the way there.
fn think(e: Enemy, ac: &Aircraft, earth: &Earth, player: &Player, hazards: &[Hazard], place: [u32; 3], now: f64) -> Enemy {
    let s = &e.state;
    let here = geodesy::local(s.pos);
    let g = here.geodetic;
    let up = here.frame * DVec3::NEG_Z;
    let density = earth.weather.air(earth.altitude(g.lat, g.lon, g.height)).density;
    let timid = if ac.jets.is_empty() { TIMID } else { TIMID_JET };
    let most = timid + (HARD - timid) * e.skill.max(e.settled);
    let corner = corner(ac, density, most);
    if let Role::Told { order, fires } = e.role {
        let near = Hazard { pos: player.pos, vel: player.vel, radius: 45.0, look: 2.0 };
        let way = hazards.iter().chain([&near]).fold(order.way.normalize(), |way, h| past(way, s, up, h));
        let (way, pull, _) = clear(way, order.pull, most, s, earth, &here, e.order.way, corner);
        return Enemy { mind: Mind::Attack, fires, order: Order { way, pull, speed: order.speed }, ..e };
    }

    // One behind its wings it sees near only.
    let sees_behind = SEES_BEHIND * (BEGINS + (1.0 - BEGINS) * e.skill);
    let within = if (player.pos - s.pos).dot(s.vel) > 0.0 { KEEPS } else { sees_behind };
    let sees = player.flies && player.pos.distance(s.pos) < within && look::sees(earth, player.utc, &player.light, s.pos, &look::Sought { pos: player.pos, area: SEEN * ac.wing_area, lit: player.light.lit });
    let saw = if sees { Some(Seen { time: now, pos: player.pos, vel: player.vel }) } else { e.saw };
    // Where it takes the player to be: on from where it last saw it.
    let taken = saw.filter(|_| !sees).map(|saw| Player { pos: saw.pos + saw.vel * (now - saw.time), vel: saw.vel, acc: DVec3::ZERO, ..*player });
    let real = player;
    let player = taken.as_ref().unwrap_or(player);

    let to = player.pos - s.pos;
    let far = to.length().max(1.0);
    let sight = to / far;
    let ahead = s.vel.normalize();
    // The player's guns on it, from behind or from the side.
    let aimed = sees && far < THREAT && (player.att * DVec3::X).angle_between(-sight) < AIMED && sight.dot(ahead) < 0.5;
    let threatened = if aimed { Some(now) } else { e.threatened };
    // It has come round to who was behind it: over.
    let threatened = threatened.filter(|t| now - t < SHAKEN && sight.dot(ahead) < 0.3);
    let since = threatened.map(|t| e.since.unwrap_or(t));
    // A beginner takes a while to notice.
    let shaken = since.is_some_and(|t| now - t >= NOTICES * (1.0 - e.skill).powi(2));
    // And does not like to meet one head on.
    let closes = (s.vel - player.vel).dot(sight);
    let comes = sees && player.game && sight.dot(ahead) > 0.0 && (player.att * DVec3::X).angle_between(-sight) < AIMED;
    let shies = comes && e.mind != Mind::Patrol && far < closes * SHIES * (1.0 - e.skill / BOLD);
    let seen = sees && far < if sight.dot(ahead) > 0.0 { SEES } else { sees_behind };
    let mind = match e.mind {
        _ if shaken || shies => Mind::Evade,
        Mind::Patrol if !seen || player.hunted => Mind::Patrol,
        Mind::Attack | Mind::Evade if !player.flies || saw.is_none_or(|saw| now - saw.time > LOSES + LOSES_ACE * e.skill) => Mind::Patrol,
        _ => Mind::Attack,
    };

    let beat = THINKS as f64 * DT;
    let astern = mind == Mind::Attack && sees && far < BEHIND && sight.angle_between(player.vel.normalize_or_zero()) < ASTERN && sight.dot(ahead) > 0.5;
    // Left alone behind the player, it settles there.
    let settled = (e.settled + if astern { beat / SETTLES } else { -beat / SHAKES }).clamp(0.0, (e.skill / ADEPT).min(1.0));
    let e = Enemy { settled, ..e };
    let s = &e.state;

    let aim = ac.guns().filter(|_| mind == Mind::Attack && far < 1200.0 && sight.dot(ahead) > 0.75).map(|guns| aim(&e, guns, earth, player, place, now));
    let near = SHOOTS + SHOOTS_ACE * e.skill.max(settled) + SOONER * closes.max(0.0);
    // A burst of a third of a second to nearly one, as soon as it is on the
    // player, then a while to look.
    let again = 10.0 - 7.5 * e.skill;
    let again = again + (LOOKS - again) * settled;
    let shoots = |within: f64| player.game && sees && far < near && aim.is_some_and(|(_, off)| off < within);
    let burst = e.burst.filter(|b| now - b < again).or_else(|| shoots(SURE).then_some(now));
    let fires = burst.is_some_and(|b| now - b < (0.35 + 0.5 * e.skill + HOLDS_ON * settled) * longer(ac)) && shoots(GOES_ON);

    // One that crosses faster than it can turn is not to be aimed at: it
    // would fly by outside the turn. It goes for the player's tail instead.
    let moves = player.vel - s.vel;
    let crosses = (moves - sight * moves.dot(sight)).length() / far;
    let speed = s.vel.length();
    let turns = (most * (speed / corner).powi(2) * e.lift / LIFT).min(most) * G0 / speed;
    let follows = crosses < 0.7 * turns;

    let (way, pull, speed) = match mind {
        // It comes to a player who is far off, so that nobody has to
        // look for it. `seen` says when it attacks.
        Mind::Patrol if real.flies && real.pos.distance(s.pos) > COMES => {
            let to = real.pos - s.pos;
            let flat = to - up * to.dot(up);
            (flat.normalize_or(ahead) + up * (to.dot(up) / 1200.0).clamp(-0.15, 0.15), 2.5, 1.35 * corner)
        }
        Mind::Patrol => {
            // Along the circle, and back to it, at its height.
            let out = s.pos - e.post.at;
            let flat = out - up * out.dot(up);
            let from = flat.normalize_or(ahead);
            let round = if e.post.right { from.cross(up) } else { up.cross(from) };
            let back = ((e.post.radius - flat.length()) / 800.0).clamp(-2.0, 1.0);
            let climb = (-out.dot(up) / 1200.0).clamp(-0.15, 0.15);
            ((round + from * back).normalize() + up * climb, 2.5, 1.05 * corner)
        }
        Mind::Attack if follows && aim.is_some() => (aim.expect("it is").0, most, (player.vel.length() + 0.06 * (far - 220.0)).max(0.75 * corner)),
        Mind::Attack => {
            // To where the player will be; from behind and near, a little
            // short of it, so as to stay behind.
            let chases = sight.dot(player.vel.normalize_or_zero()) > 0.6;
            let lead = if !follows && far < 1500.0 { 0.0 } else if chases && far < 700.0 { -0.4 } else { (far / 400.0).min(3.0) };
            let behind = if !follows && far < 1500.0 { (0.6 * far).min(500.0) } else if chases { 180.0 } else { 0.0 };
            let at = to + player.vel * lead - player.vel.normalize_or_zero() * behind;
            // From behind, no faster than it can slow down again by there.
            let fast = (1.35 * corner).max(player.vel.length() + 40.0);
            let closing = if sight.dot(player.vel.normalize_or_zero()) > 0.3 { (player.vel.length() + (2.0 * SLOWS * (far - 250.0).max(0.0)).sqrt()).min(fast) } else { 1.35 * corner };
            (at.normalize(), most, closing.max(0.75 * corner))
        }
        Mind::Evade => {
            // Across the line to the player, at its hardest, and round to
            // the side it is on; one dead behind, to either, for some
            // seconds.
            let turn = (now / (5.0 + 3.0 * random(place, e.target, 0, 0))) as u32;
            let right = ahead.cross(up).normalize_or(ahead);
            let either = if random(place, e.target, turn, 1) < 0.5 { -1.0 } else { 1.0 };
            // From one that comes head on, as `past`.
            let side = if heads_on(ahead, player.vel) { passes(s, right) } else if sight.dot(right).abs() > 0.15 { sight.dot(right).signum() } else { either };
            let across = right * side;
            let dip = 0.5 * random(place, e.target, turn, 2) - 0.3;
            ((across + ahead * 0.4 + up * dip).normalize(), most, 1.3 * corner)
        }
    };
    let way = way.normalize();
    let way = hazards.iter().chain((mind != Mind::Patrol).then_some(&Hazard { pos: real.pos, vel: real.vel, radius: 45.0, look: if heads_on(ahead, real.vel) { PASSES } else { 2.0 } })).fold(way, |way, h| past(way, s, up, h));
    // Tired, it turns less hard, but for the ground.
    let hard = mind != Mind::Patrol && !e.rests && settled < 0.5 && s.load_factor > TIRING;
    let tired = (e.tired + if hard { beat / (TIRES + TIRES_ACE * e.skill) } else { -beat / RESTS }).clamp(0.0, 1.0);
    let rests = settled < 0.5 && (tired >= 1.0 || (e.rests && tired > 0.0));
    let (way, pull, near) = clear(way, pull, most, s, earth, &here, e.order.way, corner);
    let pull = if rests && !near { pull.min(RESTING) } else { pull };
    Enemy { tired, rests, mind, threatened, since, saw, fires, burst, order: Order { way, pull, speed }, ..e }
}

/// How much longer its bursts are for what its guns are (`WEIGHT`).
fn longer(ac: &Aircraft) -> f64 {
    let does: f64 = ac.batteries().map(|g| g.muzzles.len() as f64 * 0.5 * (g.rate[0] + g.rate[1]) * g.round.damage).sum();
    (WEIGHT / does).clamp(1.0, 2.0)
}

/// The way that brings the sight to where it sees the player, and keeps it
/// there; and how far off it thinks it is, rad.
fn aim(e: &Enemy, guns: &Guns, earth: &Earth, player: &Player, place: [u32; 3], now: f64) -> (DVec3, f64) {
    let s = &e.state;
    let to = player.pos - s.pos;
    let far = to.length().max(1.0);
    let sight = sight::lead(guns, earth, s, |time| player.pos + player.vel * time + player.acc * (0.5 * time * time)).at - s.pos;
    // Its eye wanders, from one place to another each second.
    let beat = now / 1.2;
    let wanders = |axis: u32| {
        let at = |n: f64| 2.0 * random(place, e.target, n as u32, 20 + axis) - 1.0;
        let t = beat.fract();
        at(beat.floor()) + (at(beat.floor() + 1.0) - at(beat.floor())) * t * t * (3.0 - 2.0 * t)
    };
    let errs = ERRS_ACE + ERRS * (1.0 - e.skill).powf(1.5) * (1.0 - (1.0 - STEADY) * e.settled);
    let sees = to / far + s.att * DVec3::new(0.0, wanders(0), wanders(1)) * errs;
    let off = sees.normalize() - sight.normalize();
    let ahead = s.vel.normalize();
    // The way turns by its angle each second (`hands`): by as much as the
    // player goes round, and more to close.
    let moves = player.vel - s.vel;
    let round = (moves - to * (moves.dot(to) / (far * far))) / far;
    ((ahead + off * TRACKS + round).normalize(), off.length())
}

/// Whether one that flies as `vel` comes the other way.
fn heads_on(ahead: DVec3, vel: DVec3) -> bool {
    ahead.dot(vel.normalize_or_zero()) < -0.5
}

/// To which side it passes one that comes head on: 1 for the right. In a
/// turn it goes on with that, for it would else fly straight on while it
/// rolls over to the other side.
fn passes(s: &State, right: DVec3) -> f64 {
    let turns = s.load_factor * (s.att * DVec3::NEG_Z).dot(right);
    if turns < -1.0 { -1.0 } else { 1.0 }
}

/// `way`, turned away from a thing it would come too near to within the
/// next few seconds.
fn past(way: DVec3, s: &State, up: DVec3, h: &Hazard) -> DVec3 {
    let (to, vel) = (h.pos - s.pos, s.vel - h.vel);
    let when = to.dot(vel) / vel.length_squared().max(1.0);
    if !(0.0..h.look).contains(&when) {
        return way;
    }
    // Where it passes, from the thing's middle.
    let miss = vel * when - to;
    let near = miss.length();
    let room = h.radius + 25.0 * when.min(1.0);
    if near > room {
        return way;
    }
    // Of one that comes head on to its own right, as the rules of the air
    // have it (14 CFR 91.113(e)): both turn, and not into each other.
    let ahead = s.vel.normalize();
    let right = if heads_on(ahead, h.vel) {
        let right = ahead.cross(up);
        right * passes(s, right) * 30.0
    } else {
        DVec3::ZERO
    };
    let out = (miss + right).try_normalize().filter(|_| near > 5.0 || right != DVec3::ZERO).unwrap_or(up);
    (ahead + out * (0.5 + 0.5 * (room - near) / room)).normalize()
}

/// The way, and the most load factor for it, that clears the ground, and
/// whether it is another way than it would be without the ground;
/// `last` is the way it was on, and `corner` the speed that `most` needs.
fn clear(way: DVec3, pull: f64, most: f64, s: &State, earth: &Earth, here: &geodesy::Local, last: DVec3, corner: f64) -> (DVec3, f64, bool) {
    let to_ned = here.frame.conjugate();
    let (vel, want) = (to_ned * s.vel, to_ned * way);
    let speed = vel.length();
    let height = here.geodetic.height;
    // At the corner speed it could pull `most`.
    let pulls = (0.8 * most * (speed / corner).powi(2)).clamp(1.5, PULLS);
    let top = |north: f64, east: f64| {
        let p = here.offset(DVec3::new(north, east, 0.0));
        (earth.ground)(p.lat, p.lon).max((earth.sea_level)(p.lat, p.lon)) + CLEAR
    };
    // The slope up from here that clears all the ground along a bearing,
    // and the highest there is within the next few seconds.
    let slope = |bearing: f64| {
        let (sin, cos) = bearing.sin_cos();
        [1.0, 2.0, 3.0, 4.5, 6.0, 8.0, 11.0, 15.0, 20.0, 27.0, 36.0, 48.0]
            .into_iter()
            .map(|t| {
                let d = t * speed;
                let h = top(d * cos, d * sin);
                ((h - height) / d, if t <= 6.0 { h } else { f64::NEG_INFINITY })
            })
            .fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |a, b| (a.0.max(b.0), a.1.max(b.1)))
    };
    let track = to_bearing(vel);
    let wanted = to_bearing(want);
    let on = slope(track);
    let there = slope(wanted);
    let off = wrapped(wanted - track);
    // On the way round, too.
    let half = slope(track + 0.5 * off);
    let steepest = there.0.max(half.0);
    // How steeply it may go down: it must come out of the dive above the
    // ground, once it has rolled upright, with what its wing can pull.
    let room = height - on.1.max(there.1).max(half.1).max(top(0.0, 0.0));
    let banked = (s.att * DVec3::NEG_Z).angle_between(here.frame * DVec3::NEG_Z);
    let upright = 0.8 + banked / ROLLS;
    let lost = |dive: f64| speed * speed * (1.0 - dive.cos()) / (G0 * (pulls - 1.0)) + upright * speed * dive.sin();
    let steep = (1..=14).map(|i| 0.1 * f64::from(i)).take_while(|&d| lost(d) < room).last().unwrap_or(0.0);
    let dives = (vel.z / speed.max(1.0)).asin();
    // Too low, or in a dive too steep for the height: up, and nothing
    // else but the easier of the ways ahead.
    if room < 0.0 || (dives > 0.05 && lost(dives) > room) {
        let ways = [0.0, 0.35, -0.35, 0.7, -0.7].map(|by: f64| (track + by, slope(track + by).0, by.abs()));
        let (bearing, least, _) = ways.into_iter().min_by(|a, b| (a.1 + 0.4 * a.2).total_cmp(&(b.1 + 0.4 * b.2))).expect("ways");
        let (sin, cos) = bearing.sin_cos();
        return (here.frame * DVec3::new(cos, sin, -(least + 0.15).clamp(0.35, 1.2)).normalize(), most, true);
    }
    // Too steep that way: the first bearing that is not, from the one it is
    // on already to those further off, or the least steep of all.
    let (bearing, least) = if steepest <= CLIMBS {
        (wanted, steepest)
    } else {
        let ways = [to_bearing(to_ned * last)].into_iter().chain([0.0, 0.4, -0.4, 0.8, -0.8, 1.3, -1.3, 2.0, -2.0, 2.7, -2.7].map(|by| track + by)).map(|b| (b, slope(b).0));
        ways.clone().find(|w| w.1 <= CLIMBS).unwrap_or_else(|| ways.min_by(|a, b| a.1.total_cmp(&b.1)).expect("ways"))
    };
    let level = want.truncate().length();
    let asked = -want.z / level.max(0.05);
    let safe = -steep.min(FRAC_PI_2 - 0.1).tan();
    let rise = asked.max(safe).max(if on.0 > 0.0 { on.0 + 0.03 } else { on.0 }).max(least).min(1.2);
    let turn = wrapped(bearing - track);
    if bearing == wanted && rise <= asked + 1e-9 && turn.abs() <= ROUND {
        return (way, pull, false);
    }
    // Something behind is turned to on the level: the shortest arc there
    // goes through the ground. The turn goes on as it began.
    let began = wrapped(to_bearing(to_ned * last) - track);
    let turn = if turn.abs() > 2.6 && began.abs() > 0.3 { turn.abs().copysign(began) } else { turn };
    let (sin, cos) = (track + turn.clamp(-ROUND, ROUND)).sin_cos();
    let flat = if bearing == wanted { level.max(0.3) } else { 1.0 };
    (here.frame * DVec3::new(flat * cos, flat * sin, -rise * flat).normalize(), if bearing == wanted { pull } else { most }, bearing != wanted || rise > asked + 1e-9)
}

/// The bearing of a way, north, east and down.
fn to_bearing(way: DVec3) -> f64 {
    way.y.atan2(way.x)
}

/// An angle within half a turn, either way.
fn wrapped(angle: f64) -> f64 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// Moves the stick, the pedals, the trim and the throttle.
fn hands(e: Enemy, ac: &Aircraft, earth: &Earth, measures: bool) -> Enemy {
    let s = &e.state;
    let c = &e.controls;
    if s.crashed {
        return e;
    }
    let here = geodesy::local(s.pos);
    let air = sim::aero::air_at(ac, earth, s, &here);
    let r = sim::rates(ac, earth, s, c);
    let force = [c.pitch, c.roll, c.yaw];
    let with = |f: [f64; 3]| Controls { pitch: f[0], roll: f[1], yaw: f[2], ..*c };
    let have = [r.angular_acceleration.y, r.angular_acceleration.x, r.angular_acceleration.z];
    let effect = if measures {
        std::array::from_fn(|axis| {
            let mut f = force;
            let probe = if f[axis] > 0.0 { -PROBE } else { PROBE };
            f[axis] += probe;
            let moved = sim::rates(ac, earth, s, &with(f)).angular_acceleration;
            ([moved.y, moved.x, moved.z][axis] - have[axis]) / probe
        })
    } else {
        e.effect
    };

    let speed = air.tas.max(20.0);
    let gravity = normal_gravity(s.pos);
    let to_body = s.att.conjugate();
    let down = to_body * gravity;
    // The load factor there is: by the structure and the pilot, and by
    // the wing, whose flow is felt as it lets go.
    let attached = {
        let (area, sum) = ac.strips.iter().zip(&r.evaluation.attached).filter(|(strip, _)| strip.main).fold((0.0, 0.0), |(a, f), (strip, on)| (a + strip.area, f + strip.area * on));
        if area > 0.0 { sum / area } else { 1.0 }
    };
    // It rolls against all the stick there is: about to drop a wing.
    let strained = attached < PROTECT || (c.roll.abs() >= 1.0 && c.roll * s.omega.x < 0.0);
    let lift = (e.lift + if strained { -1.5 } else { 0.1 } * MOVES as f64 * DT).clamp(0.5, LIFT * (SHY + (1.0 - SHY) * e.skill));
    let load = r.load_factor();
    // What the wing that bears more of it now bears without harm.
    let used = r.strain.wings[0].max(r.strain.wings[1]);
    let bears = if load > 1.0 && used > 0.0 { SPARES * load / used } else { f64::INFINITY };
    let most = (lift * air.qbar * ac.wing_area / (ac.mass * G0)).min(e.order.pull).min(bears).max(0.3);

    // The acceleration across the path that turns it to the way, as much
    // of it as goes with the weight into the load factor.
    let ahead = s.vel.normalize();
    let axis = ahead.cross(e.order.way);
    let angle = ahead.angle_between(e.order.way);
    let axis = if angle > PI - 0.05 { s.att * DVec3::Y } else { axis.normalize_or_zero() };
    let across = (axis * angle.min(1.5)).cross(s.vel);
    let weight = gravity - ahead * gravity.dot(ahead);
    let (qa, qb, qc) = (across.length_squared(), -across.dot(weight), weight.length_squared() - (most * G0).powi(2));
    let share = if qa < 1e-9 {
        0.0
    } else if qc >= 0.0 {
        1.0
    } else {
        ((-qb + (qb * qb - qa * qc).sqrt()) / qa).min(1.0)
    };
    // Too slow to turn at all: straight on, and the nose down.
    let slow = most < 1.15;
    let lifts = to_body * (across * if slow { share.min(0.2) } else { share } - weight);
    let needed = lifts.y.hypot(lifts.z);
    let tilt = lifts.y.atan2(-lifts.z);
    let rolls = (3.0 * tilt).clamp(-2.2, 2.2) * (needed / (0.4 * G0)).min(1.0);
    let pulls = (needed / G0 * tilt.cos().max(0.0)).min(most);
    let mut pitches = (pulls * G0 - down.z + 1.5 * (pulls - load) * G0) / speed;
    if attached < PROTECT {
        pitches = pitches.min(-1.0 * (PROTECT - attached));
    }
    let yaws = (down.y - 2.0 * r.specific_force.y) / speed;

    let wanted = [4.0 * (pitches - s.omega.y), 6.0 * (rolls - s.omega.x), 2.0 * (yaws - s.omega.z)];
    let step = FORCE_RATE * MOVES as f64 * DT;
    let moved: [f64; 3] = std::array::from_fn(|axis| {
        let change = (wanted[axis] - have[axis]) / effect[axis].max(LEAST_EFFECT);
        (force[axis] + change.clamp(-step, step)).clamp(-1.0, 1.0)
    });
    // The throttle for the speed, and the airbrake where it is far off;
    // the trim follows what the hand holds.
    let over = if r.strain.speed > SPARES { f64::INFINITY } else { air.tas - e.order.speed };
    let throttle = (0.8 - 0.08 * over).clamp(0.0, 1.0);
    let airbrake = f64::from(u8::from(ac.airbrake_time.is_some() && over > 15.0));
    let trim = (c.trim + 0.15 * moved[0] * MOVES as f64 * DT).clamp(-1.0, 1.0);
    let controls = Controls { throttle, airbrake, trim, ..with(moved) };
    Enemy { controls, effect, lift, ..e }
}
