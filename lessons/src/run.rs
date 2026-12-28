//! A lesson under way. The page, the native program and the tests start a
//! step with `begin`, tell the enemy what to do with `told` before each
//! frame of the round, and go on with `advance` after it.

use combat::enemy::{self, Post};
use combat::field::Place;
use combat::{Combat, Over};
use serde::{Deserialize, Serialize};
use sim::armament::Guns;
use sim::geodesy::{self, Geodetic};
use sim::{Aircraft, Earth, State};

use crate::broke::{Broke, HARD, Slip};
use crate::coach::{Coach, Cost, Flown};
use crate::guide;
use crate::limits::{Limits, Turn, beside};
use crate::plan::{Done, GUIDED, Guide, Hint, LESSONS, Lesson, Step};
use crate::script::{self, Script};
use crate::situation::Situation;

/// How long an enemy must stay before the nose, s, and how many hits are a
/// mistake.
const SHAKES: f64 = 1.5;
const HITS: u32 = 2;

/// How long the picture holds on a mistake, and how long at the start of a
/// step so that its words are read, s.
pub const AGAIN: f64 = 3.0;
pub const READS: f64 = 3.0;

/// How long it stands after a mistake where the coach says what cost the
/// most, s.
const TOLD: f64 = 3.0;

/// How long the flight goes on after a repetition that is done, and how
/// long it then stands at the start of the next, s.
const WON: f64 = 1.3;
const READY: f64 = 3.0;

/// How much farther or nearer, and faster or slower, a repetition starts.
const NEARER: f64 = 0.12;
const FASTER: f64 = 0.04;

/// How long a hint stays, s, and how long it must be so before it shows.
const HINTED: f64 = 3.5;
const MEANT: f64 = 0.7;

/// How long to roll into a turn before it counts as too gentle, s.
const ROLLS: f64 = 2.5;

/// How long into a break it must be hard, s, and from how much of the stick
/// on a pilot cannot pull more.
const HARDENS: f64 = 1.5;
const BACK: f64 = 0.9;

/// How soon, s, one that comes too near is warned of its speed.
const SOON: f64 = 4.0;

/// How far ahead of an enemy that weaves is an overshoot, in the radii of
/// its turn.
const WEAVES: f64 = 0.6;

/// How far below the enemy a coached try is lost, in the same, and how far
/// from it, in the distances that it starts at.
const DEEP: f64 = 1.2;
const AWAY: f64 = 1.9;

/// The same from an attacker that has flown past, in the radii of its turn.
const LOSES: f64 = 3.5;

/// How long a repetition runs before a break counts, s: one who still pulls
/// from the last one lets go first.
const LETS_GO: f64 = 1.5;

/// As slow as this share of the enemy's speed is slow enough in the
/// scissors, and this share of the height of a yo-yo is down.
const SLOW: f64 = 0.9;
const LOW: f64 = 0.35;

/// How long a step runs before an overshoot counts, s.
const SETTLED: f64 = 1.0;

/// How long the enemy's turn is smoothed over for what is drawn, s.
const SMOOTHS: f64 = 0.6;

/// How long a stall lasts to be a mistake, s.
const STALLED: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// Its place in `LESSONS`, and the step's in its steps.
    pub lesson: usize,
    pub step: usize,
    /// The repetition, from 0.
    #[serde(default)]
    pub rep: usize,
    /// How long the flight still goes on, the repetition done, s.
    #[serde(default)]
    pub won: f64,
    /// A mistake was made in this repetition.
    #[serde(default)]
    pub erred: bool,
    /// How long the step has run, and what ends it has held, s.
    pub since: f64,
    pub held: f64,
    pub stalled: f64,
    /// The most height over the enemy since the last start, m.
    pub top: f64,
    /// What the player has done wrong, and how long TRY AGAIN still shows, s.
    pub fault: Option<Fault>,
    pub again: f64,
    /// How long the flight still stands for the words to be read, s.
    pub reads: f64,
    pub mistakes: u32,
    /// The step is still to be put at its start.
    pub place: bool,
    #[serde(skip)]
    pub hint: Option<Hint>,
    /// How long the hint has been meant, and has been shown, s.
    pub hinted: f64,
    /// How fast the enemy turns, rad/s (`guide::turns`), smoothed.
    pub rate: f64,
    /// The step whose manoeuvre the player is to fly: in the free try, the
    /// guided ones in turn, as each is done.
    #[serde(default)]
    pub at: usize,
    #[serde(default)]
    pub coach: Coach,
    /// What the repetition before cost, or this one until its mistake.
    #[serde(default)]
    pub cost: Option<Cost>,
    /// The break turn of this repetition, and until it begins, of the one before.
    #[serde(default)]
    pub broke: Broke,
    /// What the step's words ask for first is done: the others are said.
    #[serde(default)]
    pub then: bool,
    pub ended: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fault {
    /// Flew out ahead of the enemy.
    Overshot,
    /// The enemy has got behind the player.
    Beaten,
    /// Hit by the enemy.
    Hit,
    Crashed,
    Stalled,
    /// Far below the enemy, or far from it: there is no way back in time.
    Deep,
    Away,
    /// Turned hard before the attacker was near, not at all, away from it,
    /// or so that it could follow.
    Early,
    Late,
    Wrong,
    Followed,
    /// No fault of the player's: the enemy is lost.
    Lost,
}

impl Run {
    /// A lesson to begin at a repetition, which is still to be placed.
    pub fn new(lesson: usize, rep: usize) -> Run {
        let step = if rep < GUIDED { 0 } else { LESSONS[lesson].steps.len() - 1 };
        let reads = if rep == 0 || rep == GUIDED { READS } else { READY };
        Run { lesson, step, rep, won: 0.0, erred: false, since: 0.0, held: 0.0, stalled: 0.0, top: 0.0, fault: None, again: 0.0, reads, mistakes: 0, place: true, hint: None, hinted: 0.0, rate: 0.0, at: if rep < GUIDED { step } else { 0 }, coach: Coach::default(), cost: None, broke: Broke::default(), then: false, ended: false }
    }

    pub fn lesson(&self) -> &'static Lesson {
        &LESSONS[self.lesson]
    }

    pub fn step(&self) -> &'static Step {
        &self.lesson().steps[self.step]
    }

    /// This repetition from its start again.
    pub fn restarted(&self) -> Run {
        Run { mistakes: self.mistakes, erred: self.erred, cost: self.cost, broke: self.broke, ..Run::new(self.lesson, self.rep) }
    }

    /// Whether the words of the step are said: not each time again.
    pub fn says(&self) -> bool {
        self.won <= 0.0 && (self.rep == 0 || self.rep == GUIDED || self.erred)
    }

    /// Whether the enemy holds its fire.
    pub fn peaceful(&self) -> bool {
        !self.fights() && !self.hunted()
    }

    /// Whether an attacker comes from behind: the break turn.
    pub fn hunted(&self) -> bool {
        self.step().script == Script::Attacks
    }

    /// Whether it is the free fight.
    pub fn fights(&self) -> bool {
        self.step().script == Script::Fights
    }

    /// Whether the enemy turns right.
    pub fn right(&self, place: &Place) -> bool {
        self.step().right != (self.rep > 0 && chance(place, self, 0) < 0.5)
    }

    /// Whether the flight and the round stand still.
    pub fn stands(&self) -> bool {
        self.place || self.again > 0.0 || self.reads > 0.0
    }

    /// The step that this one starts again from: the last with a start.
    pub fn from(&self) -> usize {
        (0..=self.step).rev().find(|&n| self.lesson().steps[n].start.is_some()).unwrap_or(0)
    }
}

/// The world's random number for a repetition at a place, 0 to 1.
fn chance(place: &Place, run: &Run, value: u32) -> f64 {
    let [a, b, c] = combat::field::seed(place);
    noise::xxh32(noise::LESSON_START.key().0, &[a, b, c, run.lesson as u32, run.rep as u32, value]) as f64 / 4_294_967_296.0
}

/// What the starts at a place share: the ground there, m, the aircraft's
/// mass, kg, where the fight is and what the aircraft can do there. To work
/// it out takes the time of several frames.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Known {
    place: Place,
    ground: f64,
    mass: f64,
    at: Geodetic,
    pub limits: Limits,
}

/// How a step starts.
#[derive(Clone, Debug)]
pub struct Beginning {
    pub known: Known,
    pub at: Geodetic,
    pub heading: f64,
    /// True airspeed, m/s.
    pub speed: f64,
    pub combat: Combat,
}

/// How far about the start the ground is cleared, m, and by how many of the
/// turn's radii and how much more.
const ABOUT: f64 = 2500.0;
const CLEAR: f64 = 600.0;
const RADII: f64 = 2.5;

/// The places whose ground a lesson needs, rad.
pub fn ground_points(place: &Place) -> Vec<(f64, f64)> {
    let from = Geodetic { lat: place.lat, lon: place.lon, height: 0.0 };
    let steps = [-2.0, -1.0, 0.0, 1.0, 2.0];
    steps.iter().flat_map(|&n| steps.map(|e| beside(from, 0.0, [n * ABOUT, e * ABOUT, 0.0]))).map(|p| (p.lat, p.lon)).collect()
}

/// What a start at a place needs: `known`, if it is that still.
fn known(ac: &Aircraft, earth: &Earth, place: &Place, known: Option<Known>) -> Known {
    let ground = ground_points(place).into_iter().map(|(lat, lon)| (earth.ground)(lat, lon).max((earth.sea_level)(lat, lon))).fold(f64::NEG_INFINITY, f64::max);
    if let Some(k) = known.filter(|k| k.place == *place && (k.ground - ground).abs() < 50.0 && k.mass == ac.mass) {
        return k;
    }
    let over = |height: f64| Geodetic { lat: place.lat, lon: place.lon, height };
    let wide = Limits::of(ac, earth, over(ground + 2000.0)).sustained.radius();
    let at = over(ground + CLEAR + RADII * wide);
    Known { place: *place, ground, mass: ac.mass, at, limits: Limits::of(ac, earth, at) }
}

/// The start of the run's step at a place: high enough for all of it to be
/// flown clear of the ground. `before`: what the start before knew.
pub fn begin(run: &Run, ac: &Aircraft, earth: &Earth, place: &Place, before: Option<Known>) -> Beginning {
    let known = known(ac, earth, place, before);
    let Known { at, limits, .. } = known;
    let step = &run.lesson().steps[run.from()];
    let turn = step.script.turn(&limits);
    let start = step.start.unwrap_or(crate::plan::Start { ranges: 2.0, ..crate::plan::BEHIND });
    let varied = |value, by: f64| 1.0 + by * (2.0 * chance(place, run, value) - 1.0);
    let from = start.place(ac.guns().map_or(300.0, |g| g.converge), turn.radius()) * varied(1, NEARER);
    let post = Post { at: geodesy::to_ecef(at), radius: turn.radius(), right: run.right(place) };
    let enemy = enemy::start(ac, 0, at, place.heading, turn.speed, post, if run.fights() { script::SKILL } else { 1.0 });
    let combat = Combat { peace: run.peaceful(), ..combat::duel(ac, combat::field::seed(place), vec![enemy]) };
    let side = if run.right(place) { 1.0 } else { -1.0 };
    let heading = place.heading + side * (start.turned - start.round);
    Beginning { known, at: beside(at, place.heading, [from.x, side * from.y, 0.0]), heading, speed: (start.speed * turn.speed).min(limits.fast) * varied(2, FASTER), combat }
}

/// The round with the enemy told what to do next.
pub fn told(run: &Run, limits: &Limits, guns: &Guns, player: &State, mut combat: Combat) -> Combat {
    let time = combat.time();
    for e in &mut combat.enemies {
        e.role = script::role(run.step().script, limits, guns, e, player, time);
    }
    combat
}

/// Whether the player sits behind the enemy, where the guns reach.
pub fn saddled(s: &Situation, reach: f64) -> bool {
    s.off_tail < 40f64.to_radians() && s.range > 50.0 && s.range < reach && s.closure.abs() < 0.15 * s.speed
}

/// Whether what a step holds for a while is so.
fn holds(done: Done, s: &Situation, guns: &Guns, turn: Turn) -> bool {
    // In range, or as near as the turn of the enemy lets one come.
    let near = guns.range.max(2.0 * turn.radius());
    match done {
        Done::Behind(_, nose) => saddled(s, guns.range) && s.off_nose < nose,
        Done::Before(_) => s.off_tail < 0.9 && s.off_nose < 0.9 && s.range < near,
        Done::Turned => s.off_nose < 0.35 && s.off_tail < 1.5,
        _ => false,
    }
}

/// How far from the enemy the repetition starts, m.
fn started(run: &Run, limits: &Limits, guns: &Guns) -> f64 {
    let step = &run.lesson().steps[run.from()];
    step.start.unwrap_or(crate::plan::BEHIND).place(guns.converge, step.script.turn(limits).radius()).length()
}

/// Whether a step is done, short of a kill.
pub fn met(step: &Step, limits: &Limits, guns: &Guns, run: &Run, s: &Situation, dt: f64) -> bool {
    let high = guide::height(limits, step.script);
    match step.done {
        Done::Near(ranges) => s.range < ranges * guns.converge && s.off_tail < 1.0,
        Done::Closed(share) => s.range < share * started(run, limits, guns),
        Done::Dipped(radii) => s.speed > s.enemy_speed || -s.above > radii * step.script.turn(limits).radius(),
        Done::Caught(radii) => s.range < radii * step.script.turn(limits).radius() && s.off_tail < 0.9,
        Done::Ahead(tail) => s.off_tail < tail && run.since > SETTLED,
        Done::Down => false,
        Done::Risen => run.top > high || (run.top > 0.3 * high && s.closure < 0.08 * s.speed),
        Done::Turned => holds(step.done, s, guns, step.script.turn(limits)) && run.held + dt >= SHAKES,
        Done::Behind(time, _) | Done::Before(time) => holds(step.done, s, guns, step.script.turn(limits)) && run.held + dt >= time,
        Done::Comes => run.broke.from.is_some() || s.range < script::COMMITS.0,
        Done::Passed => run.broke.from.is_some() && s.threat > script::PAST,
    }
}

/// Whether the first thing that a step's words say is done, and they are
/// others from here on (`words::said`): the enemy passed, the player as slow
/// as the scissors want, or down again near the enemy's height.
fn then(step: &Step, limits: &Limits, s: &Situation) -> bool {
    match step.guide {
        Guide::Meet => s.closure < 0.0,
        Guide::Weave => s.speed < SLOW * s.enemy_speed,
        Guide::Down => s.above < LOW * guide::height(limits, step.script),
        _ => false,
    }
}

/// The hint that the situation calls for.
fn hint(run: &Run, limits: &Limits, me: &Flown, s: &Situation, firing: bool, (near, reach): (f64, f64)) -> Option<Hint> {
    let step = run.step();
    let Flown { state: player, controls, stalled } = *me;
    let (best, hard) = (limits.sustained.speed, limits.sustained.load);
    step.hints.iter().copied().find(|h| match h {
        Hint::Stall => stalled,
        Hint::Close => s.range < 0.35 * near && s.closure > 0.0,
        Hint::Fast => s.range - 0.5 * near < SOON * s.closure && s.closure > 0.15 * s.enemy_speed,
        Hint::Far => s.range > 1.3 * reach && s.closure < 0.05 * s.speed,
        Hint::Slow => run.since > ROLLS && s.speed < 0.82 * best,
        Hint::Harder if run.hunted() => run.lesson().steps[run.at].done == Done::Passed && run.broke.ago > HARDENS && run.broke.load < HARD * run.broke.gives && controls.pitch < BACK,
        Hint::Harder => run.since > ROLLS && run.held <= 0.0 && player.load_factor < 0.6 * (hard * (s.speed / best).powi(2)).min(hard),
        Hint::Fire => s.range < 1.3 * near && s.off_nose < 0.12 && !firing,
    })
}

/// The break turn of an attacked player.
fn broken(run: &Run, limits: &Limits, enemy: &State, s: &Situation, player: &State, dt: f64) -> Broke {
    // What the hands still hold from before does not count.
    if run.since < LETS_GO && run.step == run.from() {
        return Broke::default();
    }
    let broke = run.broke;
    if !matches!(run.lesson().steps[run.at].done, Done::Comes | Done::Passed) {
        return broke.back(s, enemy, player);
    }
    let broke = broke.after(s, enemy, player, limits, dt);
    if broke.from.is_some() && s.threat > script::PAST { broke.passed(enemy, player) } else { broke }
}

/// The step that the player is to fly by, and the coach's word on it.
fn coached(run: Run, limits: &Limits, guns: &Guns, enemy: &State, s: &Situation, me: &Flown, dt: f64) -> Run {
    let steps = run.lesson().steps;
    let free = run.step + 1 == steps.len();
    let at = run.at + usize::from(free && run.at + 2 < steps.len() && met(&steps[run.at], limits, guns, &run, s, 0.0));
    let step = &steps[at];
    let cost = if run.since > READS { None } else { run.cost };
    let goal = run.lesson().coached.then(|| guide::goal(step.guide, step.script, limits, guns, (enemy, run.rate), me.state, run.broke.side)).flatten();
    let place = (guide::behind(limits, step.script, guns), step.script.turn(limits).radius());
    let coach = goal.map_or(run.coach, |goal| run.coach.after((step.guide, goal), (enemy, run.rate), me, limits, place, dt));
    Run { at, cost, coach, ..run }
}

/// The lesson `dt` later, the flight and the round as that frame left them.
pub fn advance(run: Run, ac: &Aircraft, limits: &Limits, me: &Flown, combat: &Combat, dt: f64) -> Run {
    let Flown { state: player, stalled, .. } = *me;
    if run.ended || run.place {
        return run;
    }
    if run.again > 0.0 {
        let again = (run.again - dt).max(0.0);
        return if again > 0.0 { Run { again, ..run } } else { Run { reads: if run.lesson().coached { TOLD } else { AGAIN }, erred: true, ..run.restarted() } };
    }
    if run.won > 0.0 {
        let won = run.won - dt;
        return match run.rep + 1 {
            _ if won > 0.0 => Run { won, ..run },
            rep if rep >= run.lesson().reps => Run { ended: true, ..run },
            rep => Run { mistakes: run.mistakes, cost: run.cost, broke: run.broke, ..Run::new(run.lesson, rep) },
        };
    }
    let turns = combat.enemies.first().map_or(0.0, |e| guide::turns(&e.state));
    if run.reads > 0.0 {
        // The turn that it is about to begin.
        let right = combat.enemies.first().is_none_or(|e| e.post.right);
        let turns = run.step().script.turn(limits).rate() * if right { 1.0 } else { -1.0 };
        return Run { reads: (run.reads - dt).max(0.0), rate: turns, ..run };
    }
    let (Some(e), Some(guns)) = (combat.enemies.first(), ac.guns()) else { return run };
    let s = Situation::of(player, &e.state);
    let step = run.step();
    let run = Run { since: run.since + dt, rate: run.rate + (turns - run.rate) * (dt / SMOOTHS).min(1.0), top: run.top.max(s.above), stalled: if stalled { run.stalled + dt } else { 0.0 }, ..run };
    let run = Run { then: run.then || then(step, limits, &s), ..run };
    let run = if run.hunted() { Run { broke: broken(&run, limits, &e.state, &s, player, dt), ..run } } else { run };
    let run = coached(run, limits, guns, &e.state, &s, me, dt);
    let phase = run.lesson().steps[run.at].done;
    let up = combat.targets.iter().all(|t| t.up());
    let shot = !up && combat.hits > 0 && !combat.struck;

    let holds = holds(step.done, &s, guns, step.script.turn(limits));
    let done = shot || met(step, limits, guns, &run, &s, dt);
    let shot_down = matches!(combat.over, Some(Over::Lost { .. })) && !player.crashed;
    let fault = if run.fights() && shot_down {
        Some(Fault::Hit)
    } else if matches!(combat.over, Some(Over::Lost { .. })) || player.crashed {
        Some(Fault::Crashed)
    } else if !run.fights() && combat.taken >= HITS {
        Some(if run.hunted() && run.broke.from.is_none() { Fault::Late } else { Fault::Hit })
    } else if up && !run.fights() && run.since > 4.0 && !run.hunted() && s.off_tail > 2.6 && s.threat < 0.35 && s.crossing < 0.5 && s.range < 1.5 * guns.range {
        Some(Fault::Beaten)
    } else if let Some(slip) = run.broke.slip(&s).filter(|_| run.hunted() && matches!(phase, Done::Comes | Done::Passed)) {
        Some(match slip {
            Slip::Early => Fault::Early,
            Slip::Late => Fault::Late,
            Slip::Wrong => Fault::Wrong,
            Slip::Followed => Fault::Followed,
        })
    } else if !up && !shot {
        Some(Fault::Lost)
    } else if run.stalled > STALLED {
        Some(Fault::Stalled)
    } else if run.lesson().coached && -s.above > DEEP * step.script.turn(limits).radius() {
        Some(Fault::Deep)
    } else if run.lesson().coached && s.range > AWAY * started(&run, limits, guns) {
        Some(Fault::Away)
    } else if run.hunted() && s.range > LOSES * step.script.turn(limits).radius() {
        Some(Fault::Away)
    } else if up && step.script == Script::Weaves && -s.range * s.off_tail.cos() > WEAVES * step.script.turn(limits).radius() {
        Some(Fault::Overshot)
    } else if up && step.done != Done::Turned && !matches!(step.script, Script::Attacks | Script::Weaves | Script::Meets | Script::Fights) && run.since > SETTLED && s.off_tail > 95f64.to_radians() && s.range < guns.range {
        Some(Fault::Overshot)
    } else {
        None
    };
    if let Some(fault) = fault {
        return Run { fault: Some(fault), again: AGAIN, mistakes: run.mistakes + u32::from(fault != Fault::Lost), hint: None, cost: run.lesson().coached.then(|| run.coach.cost()), ..run };
    }
    if done {
        // A kill ends what leads up to it as well.
        let last = shot || run.step + 1 >= run.lesson().steps.len() - 1;
        return if last { Run { won: WON, hint: None, cost: run.lesson().coached.then(|| run.coach.cost()), ..run } } else { Run { step: run.step + 1, at: run.step + 1, then: false, since: 0.0, held: 0.0, hint: None, hinted: 0.0, ..run } };
    }
    // A hint comes when it has been meant for a while, and then stays a while.
    let meant = hint(&run, limits, me, &s, combat.firing(), (guns.converge, guns.range));
    let (hint, hinted) = match (run.hint, meant) {
        (Some(h), m) if run.hinted < HINTED || m == Some(h) => (Some(h), run.hinted + dt),
        (_, None) => (None, 0.0),
        (Some(_), Some(m)) => (Some(m), 0.0),
        (None, Some(_)) if run.hinted < MEANT => (None, run.hinted + dt),
        (None, Some(m)) => (Some(m), 0.0),
    };
    Run { hint, hinted, held: if holds { run.held + dt } else { 0.0 }, ..run }
}
