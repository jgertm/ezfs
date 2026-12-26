//! A round of Air Combat, `Combat`, and how it advances: `tick`.
//!
//! The clock is the round's own, in the simulation's steps (`DT`): a
//! round goes on while a crashed aircraft lies still, and the same
//! inputs give the same round again. Within a frame the aircraft is
//! taken to move in a straight line from where the frame found it to
//! where it left it.

use std::f64::consts::{FRAC_PI_2, TAU};

use glam::{DQuat, DVec3};
use noise::{COMBAT_PILOT, GUN_DISPERSION, GUN_RATE, Stream, xxh32};
use serde::{Deserialize, Serialize};
use sim::armament::{Guns, Round};
use sim::atmosphere::Air;
use sim::damage::{Damage, Part};
use sim::geodesy;
use sim::{Aircraft, DT, Earth, State};

use crate::enemy::{Enemy, Hazard, Mind, Player, Post};
use crate::field::{self, Place, WAVES};
use crate::health::{HEALS, Health, WAITS};
use crate::look::Light;

/// What the time bonus starts from, and when it reaches zero, s.
pub const BONUS: u32 = 5000;
pub const PAR: f64 = 1200.0;

/// How long a round is followed, s: it is then slower than sound and
/// several hundred metres below where it was aimed.
const ROUND_LIFE: f64 = 4.0;

/// Steps between two looks at the ground under a round.
const GROUND_EVERY: u32 = 8;

/// How long what happened is kept, s.
const REMEMBERED: f64 = 8.0;

/// How many of the last shots' times are kept, for the sound: more than
/// leave in a slow frame.
pub const RECENT: usize = 16;

/// The most puffs there are at once.
const PUFFS: usize = 500;

/// The smoke of an enemy that has taken a share of what it can: from which
/// share on, and its radius, m; and from which share it is in flames.
const TRAILS: [(f64, f64); 3] = [(0.2, 0.7), (0.5, 1.5), (0.75, 2.4)];
const FLAMES: f64 = 0.75;

/// How long after a wave the next one comes, s.
const PAUSE: f64 = 3.0;

/// How soon after another a target must go down to count for more, s, and
/// the most times its points it can count.
const SERIES: f64 = 30.0;
const TIMES: u32 = 5;

/// The hits of a 20 mm explosive shell that the player's aircraft takes:
/// three times an enemy's (`Kind::strength`), a game's number.
const HOLDS: f64 = 10.0;

/// The share of that which it can lose at once, and how fast it can lose
/// more, 1/s. A burst that sits does thirty hits in half a second: it is a
/// warning, and who then stays there is lost by the next ones.
const AT_ONCE: f64 = 0.25;
const REGAINS: f64 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Balloon,
    Zeppelin,
    /// An aircraft as the player's, flown by `enemy`.
    Enemy,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Balloon => "BALLOON",
            Kind::Zeppelin => "ZEPPELIN",
            Kind::Enemy => "ENEMY",
        }
    }

    pub fn points(self) -> u32 {
        match self {
            Kind::Balloon => 100,
            Kind::Zeppelin => 500,
            Kind::Enemy => 1000,
        }
    }

    /// Half its length, width and height, m, an ellipsoid's. The balloon
    /// is of about 3000 m^3, as one for eight passengers. The zeppelin is
    /// as long and as thick as LZ 120 Bodensee, 120.8 m by 18.7 m
    /// (D. H. Robinson, "Giants in the Sky", 1973, appendix A). An
    /// enemy's is about the points of its hull.
    pub fn half(self, ac: &Aircraft) -> DVec3 {
        match self {
            Kind::Balloon => DVec3::new(8.5, 8.5, 10.0),
            Kind::Zeppelin => DVec3::new(60.4, 9.35, 9.35),
            Kind::Enemy => ac.hull.points.iter().fold(DVec3::ONE, |most, p| most.max(p.abs())),
        }
    }

    /// The hits of a 20 mm explosive shell it takes (`Round::damage`). A
    /// real balloon stays up with a few holes in it: a game's numbers. A
    /// fighter's is estimated.
    fn strength(self) -> f64 {
        match self {
            Kind::Balloon => 6.0,
            Kind::Zeppelin => 70.0,
            Kind::Enemy => 3.0,
        }
    }

    /// How fast it goes down at last, m/s, and how soon it does, s. An
    /// enemy falls as an aircraft does (`Enemy::falls`).
    fn sinking(self) -> (f64, f64) {
        match self {
            Kind::Balloon => (24.0, 3.0),
            Kind::Zeppelin | Kind::Enemy => (22.0, 7.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub kind: Kind,
    /// Its middle, ECEF, m, and its axes (forward, right, down) to ECEF.
    pub pos: DVec3,
    pub att: DQuat,
    /// How it moves over the earth, m/s and m/s^2.
    #[serde(default)]
    pub vel: DVec3,
    #[serde(default)]
    pub acc: DVec3,
    /// What it has taken, of what it can take: 1 brings it down.
    pub damage: f64,
    /// When it was shot down, on the round's clock.
    pub down: Option<f64>,
    /// It has reached the ground and is gone.
    pub gone: bool,
}

impl Target {
    pub fn up(&self) -> bool {
        self.down.is_none()
    }

    /// Where it will be in `time` s if it goes on as it does.
    pub fn after(&self, time: f64) -> DVec3 {
        self.pos + self.vel * time + self.acc * (0.5 * time * time)
    }

    /// The share of the way from `a` to `b` at which a point first
    /// touches it, if it does.
    pub fn crossed(&self, ac: &Aircraft, a: DVec3, b: DVec3) -> Option<f64> {
        self.met(ac, self, a, b).map(|(at, _)| at)
    }

    /// The same while it moves from `before` to here, and the part of an
    /// aircraft that is touched.
    fn met(&self, ac: &Aircraft, before: &Target, a: DVec3, b: DVec3) -> Option<(f64, Part)> {
        let own = |t: &Target, p: DVec3| t.att.conjugate() * (p - t.pos);
        let half = self.kind.half(ac);
        let (a, b) = (own(before, a), own(self, b));
        // Outside the box about its middle all the way.
        if (0..3).any(|i| a[i].min(b[i]) > half[i] + 1.0 || a[i].max(b[i]) < -half[i] - 1.0) {
            return None;
        }
        if self.kind == Kind::Enemy { ac.met(a, b) } else { ellipsoid(a / half, b / half).map(|at| (at, Part::Fuselage)) }
    }
}

/// A round in flight.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub pos: DVec3,
    pub vel: DVec3,
    /// Steps since it was fired.
    pub age: u32,
    pub tracer: bool,
    /// Which of the aircraft's armaments fired it, and which of that
    /// one's kinds of guns.
    #[serde(default)]
    pub armament: usize,
    #[serde(default)]
    pub battery: usize,
    /// It is an enemy's.
    #[serde(default)]
    pub theirs: bool,
}

/// What a round does where it hits an aircraft.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wound {
    pub part: Part,
    /// The share of the part's work that is lost.
    pub worn: f64,
    /// What it sets on fire.
    pub fire: Option<Part>,
}

impl Wound {
    /// By a round of `damage` at a point of `part`, body axes. One in four
    /// shells by a tank or on an engine starts a fire: `luck` is 0 to 1.
    fn new(ac: &Aircraft, part: Part, at: DVec3, damage: f64, luck: f64) -> Wound {
        let engine = (Part::Engine1..=Part::Engine4).contains(&part).then_some(part);
        Wound { part, worn: damage / holds(part), fire: ac.tank_near(at, 0.5).or(engine).filter(|_| luck < 0.25 * damage) }
    }

    pub(crate) fn on(self, ac: &Aircraft, damage: Damage) -> Damage {
        let worn = damage.struck(ac, self.part, self.worn);
        self.fire.map_or(worn, |part| worn.lit(part, 0.5))
    }
}

/// The round and the aircraft after the hits of the last frame: lost, once
/// it has taken all that it can, or a little nearer to whole (`health`). A
/// new wave fills its tanks, and all of its damage begins to heal.
pub fn suffered(c: Combat, ac: &Aircraft, s: &State) -> (Combat, State) {
    if s.crashed || c.struck {
        let damage = c.wounds.iter().fold(s.damage, |damage, wound| wound.on(ac, damage));
        return (c, State { damage, crashed: true, ..*s });
    }
    let s = if c.mended { sim::fuel::refilled(*s) } else { *s };
    let was = c.health.clone();
    let was = if c.mended { was.eased(&s.damage) } else { was };
    let (health, damage) = was.after(ac, &s.damage, &c.wounds, c.time());
    (Combat { health, ..c }, State { damage, ..s })
}

/// A gun, by the round's clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Gun {
    /// When it can next fire.
    pub next: f64,
    /// When it last fired, if it has.
    #[serde(default)]
    pub last: f64,
    pub shots: u32,
    /// Its trigger is held.
    #[serde(default)]
    pub held: bool,
}

impl Gun {
    /// How long ago it last fired, s.
    pub fn since(&self, now: f64) -> Option<f64> {
        (self.shots > 0).then_some(now - self.last)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Smoke {
    /// A shell bursting on a target.
    Hit,
    /// A shell in the ground.
    Dust,
    /// What something throws up out of water.
    Spray,
    Fire,
    Smoke,
    /// A target's or the aircraft's explosion.
    Blast,
}

impl Smoke {
    /// How long it is seen, s.
    pub fn life(self) -> f64 {
        match self {
            Smoke::Hit => 0.35,
            Smoke::Dust => 1.2,
            Smoke::Spray => 1.6,
            Smoke::Fire => 1.3,
            Smoke::Smoke => 7.0,
            Smoke::Blast => 2.2,
        }
    }
}

/// A flash, a flame or a cloud of smoke, from when and where it was
/// made: the drawing works out what it is now.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Puff {
    pub what: Smoke,
    pub pos: DVec3,
    /// m/s, ECEF.
    pub vel: DVec3,
    pub born: f64,
    /// Its radius at its largest, m.
    pub size: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Happened {
    Hit,
    /// The player's aircraft is hit.
    Struck,
    /// `points` is with all `times` that the target counts.
    Down {
        points: u32,
        #[serde(default = "once")]
        times: u32,
    },
    /// A wave has come: 2 for the second.
    Wave { number: u32 },
    Cleared { bonus: u32 },
    Lost,
}

fn once() -> u32 {
    1
}

/// Something that happened, for the callouts and the sound.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub what: Happened,
    pub time: f64,
    pub pos: DVec3,
}

/// Shots of one kind of guns: how many, and the last instants, the newest last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Volley {
    pub fired: u32,
    pub recent: Vec<f64>,
}

/// How a round ended.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Over {
    Cleared { time: f64, bonus: u32 },
    /// The aircraft crashed.
    Lost { time: f64 },
}

/// The targets the player has gone through from the middle of the view
/// outwards, and when the last one was chosen, on the round's clock.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sweep {
    pub been: Vec<usize>,
    pub at: f64,
}

/// A round of Air Combat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Combat {
    pub place: [u32; 3],
    /// Steps since the start.
    pub steps: u64,
    pub targets: Vec<Target>,
    /// The aircraft among them, and their pilots.
    #[serde(default)]
    pub enemies: Vec<Enemy>,
    /// The wave they are of, 0 for the first, and when the next one comes.
    #[serde(default)]
    pub wave: usize,
    #[serde(default)]
    pub next: Option<f64>,
    /// Where the later waves come from, ECEF, and the posts they fly to.
    /// A round without gates has one wave.
    #[serde(default)]
    pub gates: Vec<DVec3>,
    #[serde(default)]
    pub posts: Vec<Post>,
    /// The time, UTC, for the clouds that hide the aircraft from them.
    /// None while the clouds are not drawn.
    #[serde(default)]
    pub utc: Option<f64>,
    /// The light they see by.
    #[serde(default)]
    pub light: Light,
    /// They do not shoot.
    #[serde(default)]
    pub peace: bool,
    /// Whether the aircraft was made whole in the last frame, the hits it
    /// took in it (`suffered`), and how many it has taken.
    #[serde(default)]
    pub mended: bool,
    #[serde(default)]
    pub wounds: Vec<Wound>,
    #[serde(default)]
    pub taken: u32,
    /// What it has taken, of what it can take, as a target's.
    #[serde(default)]
    pub hurt: f64,
    /// How much of that is so recent that it counts against `AT_ONCE`.
    #[serde(default)]
    pub fresh: f64,
    /// How its aircraft heals.
    #[serde(default)]
    pub health: Health,
    /// The enemies' shots: how many, the last instants, and which of them
    /// fired the last.
    #[serde(default)]
    pub fired_at: u32,
    #[serde(default)]
    pub recent_at: Vec<f64>,
    #[serde(default)]
    pub shooter: usize,
    /// The guns of the armament the aircraft carries, `armament`. A round
    /// saved without one has the aircraft's guns from its next step on
    /// (`tick`).
    pub guns: Vec<Gun>,
    #[serde(default)]
    pub armament: Option<usize>,
    pub shots: Vec<Shot>,
    pub puffs: Vec<Puff>,
    pub events: Vec<Event>,
    /// Points for targets, without the time's bonus.
    pub score: u32,
    /// How many went down, each within `SERIES` of the one before.
    #[serde(default)]
    pub series: u32,
    /// Rounds fired, and rounds that hit.
    pub fired: u32,
    pub hits: u32,
    /// When the last `RECENT` rounds left, the newest last.
    #[serde(default)]
    pub recent: Vec<f64>,
    /// The shots of the guns of a second kind, which `fired` and `fired_at`
    /// count too and `recent` and `recent_at` do not: the player's and the
    /// enemies'.
    #[serde(default)]
    pub second: [Volley; 2],
    /// The target the player has chosen, by its place in `targets`.
    pub chosen: Option<usize>,
    /// The player's way through the targets (`outward`).
    #[serde(default)]
    pub sweep: Sweep,
    pub over: Option<Over>,
    /// The aircraft flew into a target.
    pub struck: bool,
    /// When the aircraft was wrecked, on the round's clock.
    #[serde(default)]
    pub wrecked: Option<f64>,
}

impl Volley {
    fn add(&mut self, time: f64) {
        self.fired += 1;
        self.recent.push(time);
    }
}

impl Combat {
    pub fn time(&self) -> f64 {
        self.steps as f64 * DT
    }

    pub fn left(&self) -> usize {
        self.targets.iter().filter(|t| t.up()).count()
    }

    /// How many waves the round has.
    pub fn waves(&self) -> usize {
        if self.gates.is_empty() { 1 } else { WAVES.len() }
    }

    /// The points with the bonus of a round that is over.
    pub fn total(&self) -> u32 {
        self.score + if let Some(Over::Cleared { bonus, .. }) = self.over { bonus } else { 0 }
    }

    /// Whether a gun has fired in the last eighth of a second, within
    /// which each one does while its trigger is held.
    pub fn firing(&self) -> bool {
        self.guns.iter().filter_map(|g| g.since(self.time())).any(|since| since < 0.125)
    }
}

/// The bonus for clearing the sky in `time` s: falls evenly to zero.
pub fn bonus(time: f64) -> u32 {
    ((BONUS as f64 * (1.0 - time / PAR).max(0.0)) / 10.0).round() as u32 * 10
}

/// The guns of the armament the aircraft carries, none of them fired.
fn armed(ac: &Aircraft) -> Vec<Gun> {
    vec![Gun::default(); ac.batteries().map(|g| g.muzzles.len()).sum()]
}

/// A target as it is at first.
fn whole(kind: Kind, pos: DVec3, att: DQuat) -> Target {
    Target { kind, pos, att, vel: DVec3::ZERO, acc: DVec3::ZERO, damage: 0.0, down: None, gone: false }
}

/// The target that a new enemy is.
fn target(e: &Enemy) -> Target {
    shown(e, whole(Kind::Enemy, e.state.pos, e.state.att))
}

/// A round about to start at a place.
pub fn begin(ac: &Aircraft, earth: &Earth, place: &Place) -> Combat {
    let mut targets: Vec<Target> = field::targets(earth, place).into_iter().map(|(kind, pos, att)| whole(kind, pos, att)).collect();
    let posts = field::posts(earth, place);
    let enemies = field::enemies(ac, earth, place, &posts, targets.len());
    targets.extend(enemies.iter().map(target));
    Combat { gates: field::gates(earth, place), posts, ..of(ac, field::seed(place), targets, enemies) }
}

/// A round against these enemies alone: nothing floats, and no wave comes
/// after them. Each one's `target` is its place among them.
pub fn duel(ac: &Aircraft, place: [u32; 3], enemies: Vec<Enemy>) -> Combat {
    of(ac, place, enemies.iter().map(target).collect(), enemies)
}

fn of(ac: &Aircraft, place: [u32; 3], targets: Vec<Target>, enemies: Vec<Enemy>) -> Combat {
    Combat {
        place,
        steps: 0,
        chosen: (!targets.is_empty()).then_some(0),
        targets,
        enemies,
        wave: 0,
        next: None,
        gates: Vec::new(),
        posts: Vec::new(),
        utc: None,
        light: Light::default(),
        peace: false,
        mended: false,
        wounds: Vec::new(),
        taken: 0,
        hurt: 0.0,
        fresh: 0.0,
        health: Health::default(),
        series: 0,
        fired_at: 0,
        recent_at: Vec::new(),
        shooter: 0,
        guns: armed(ac),
        armament: ac.description.fitted,
        shots: Vec::new(),
        puffs: Vec::new(),
        events: Vec::new(),
        score: 0,
        fired: 0,
        hits: 0,
        recent: Vec::new(),
        sweep: Sweep::default(),
        second: Default::default(),
        over: None,
        struck: false,
        wrecked: None,
    }
}

/// How an aircraft's way bends, m/s^2: by its weight and its load factor.
fn pulls(s: &State) -> DVec3 {
    geodesy::gravity::normal_gravity(s.pos) - s.att * DVec3::Z * (s.load_factor * sim::atmosphere::G0)
}

/// The target that an enemy is.
fn shown(e: &Enemy, t: Target) -> Target {
    let s = &e.state;
    let (vel, acc) = if s.crashed { (DVec3::ZERO, DVec3::ZERO) } else { (s.vel, pulls(s)) };
    Target { pos: s.pos, att: s.att, vel, acc, ..t }
}

/// The share of the way from `a` to `b` at which a point enters the unit
/// sphere, if it does.
fn ellipsoid(a: DVec3, b: DVec3) -> Option<f64> {
    let d = b - a;
    let (qa, qb, qc) = (d.length_squared(), a.dot(d), a.length_squared() - 1.0);
    if qc <= 0.0 {
        return Some(0.0);
    }
    let root = qb * qb - qa * qc;
    if qa <= 0.0 || root < 0.0 {
        return None;
    }
    Some((-qb - root.sqrt()) / qa).filter(|t| (0.0..=1.0).contains(t))
}

/// The hits of a 20 mm explosive shell that end a part's work. Estimates,
/// about `Kind::strength` for what holds the aircraft together.
fn holds(part: Part) -> f64 {
    match part {
        Part::LeftWing | Part::RightWing | Part::Fuselage => 5.0,
        Part::LeftTip | Part::RightTip | Part::LeftTail | Part::RightTail | Part::Fin | Part::Propeller => 3.0,
        Part::Engine1 | Part::Engine2 | Part::Engine3 | Part::Engine4 => 2.5,
        _ => 2.0,
    }
}

/// Whether an aircraft can still fight.
pub fn fights(ac: &Aircraft, s: &State) -> bool {
    use Part::{Elevator, Fin, Fuselage, LeftTail, LeftTip, LeftWing, Propeller, RightTail, RightTip, RightWing};
    let engines = if ac.jets.is_empty() { 1 } else { ac.jets.len() };
    let whole = [LeftWing, RightWing, LeftTip, RightTip, LeftTail, RightTail, Elevator, Fin, Fuselage, Propeller];
    !whole.into_iter().any(|p| s.damage.gone(p)) && (0..engines).any(|i| !s.damage.gone(Part::engine(i)))
}

/// The way a fighter flies to come round by a radian, m: a turn at 120
/// m/s and 2 g is 850 m in radius, and one behind is not dead ahead at
/// the turn's end.
const TURN: f64 = 1500.0;

/// The next target after the one chosen, in the order in which the
/// aircraft would reach them, one ahead before one as near behind, and
/// round again to the first.
pub fn next_target(targets: &[Target], chosen: Option<usize>, state: &State) -> Option<usize> {
    let nose = state.att * DVec3::X;
    let way = |i: usize| {
        let to = targets[i].pos - state.pos;
        to.length() + TURN * to.angle_between(nose)
    };
    let mut up: Vec<usize> = (0..targets.len()).filter(|&i| targets[i].up()).collect();
    up.sort_by(|&a, &b| way(a).total_cmp(&way(b)));
    let now = up.iter().position(|&i| Some(i) == chosen);
    now.map_or(up.first(), |n| up.get((n + 1) % up.len())).copied()
}

/// How long after a choice the next one still goes on outwards, s: a
/// choice. After it the view's middle counts again.
const SWEEP: f64 = 3.0;

/// The round with the next target the player asks for: the nearest to the
/// middle of the view, by the angle seen from `eye` along `gaze`, and with
/// each choice that follows soon the next one outwards, then the middle
/// again. Never the one already chosen, while another is up.
///
/// With the view `locked` on the target chosen, that is always the middle:
/// however late a choice follows, it goes on to those not chosen yet.
pub fn outward(c: Combat, eye: DVec3, gaze: DVec3, locked: bool) -> Combat {
    let now = c.time();
    let off = |i: usize| (c.targets[i].pos - eye).angle_between(gaze);
    let nearest = |been: &[usize]| (0..c.targets.len()).filter(|i| c.targets[*i].up() && !been.contains(i)).min_by(|&a, &b| off(a).total_cmp(&off(b)));
    let goes_on = locked || (!c.sweep.been.is_empty() && (0.0..SWEEP).contains(&(now - c.sweep.at)));
    // The one chosen when another went down, or by a tap, has had its turn.
    let been: Vec<usize> = c.sweep.been.iter().copied().chain(c.chosen.filter(|i| goes_on && !c.sweep.been.contains(i))).collect();
    let next = nearest(if goes_on { &been } else { &[] });
    let sweep = match next {
        Some(i) if goes_on => Some((i, [&been[..], &[i]].concat())),
        // From the middle: past the one there, if it is chosen already.
        // A locked view's middle is the one chosen, though the neck does not
        // reach it.
        _ if locked && been.len() > 1 => {
            let now = Vec::from_iter(c.chosen);
            nearest(&now).map(|i| (i, [&now[..], &[i]].concat()))
        }
        _ => nearest(&[]).map(|first| {
            let second = if c.chosen == Some(first) { nearest(&[first]) } else { None };
            second.map_or((first, vec![first]), |i| (i, vec![first, i]))
        }),
    };
    match sweep {
        Some((i, been)) => Combat { chosen: Some(i), sweep: Sweep { been, at: now }, ..c },
        None => c,
    }
}

/// The aircraft over a frame, from `before` to `after`.
#[derive(Clone, Copy)]
pub struct Flown<'a> {
    pub before: &'a State,
    pub after: &'a State,
}

/// Advances a round by `steps` steps of the simulation, in which the
/// aircraft flew `flown`, its trigger held or not. One that carries
/// another armament than before has its guns from here on; the rounds in
/// flight stay as they were fired.
pub fn tick(c: Combat, ac: &Aircraft, earth: &Earth, flown: Flown, trigger: bool, steps: usize) -> Combat {
    let c = if c.armament == ac.description.fitted { c } else { Combat { guns: armed(ac), armament: ac.description.fitted, ..c } };
    let c = Combat { wounds: Vec::new(), mended: false, ..c };
    let c = (0..steps).fold(c, |c, i| {
        let at = |i: usize| i as f64 / steps as f64;
        one(c, ac, earth, flown, trigger, (at(i), at(i + 1)))
    });
    let now = c.time();
    let rests = c.health.hit.is_none_or(|hit| now - hit >= WAITS);
    let hurt = if rests && c.wounds.is_empty() && !matches!(c.over, Some(Over::Lost { .. })) { (c.hurt - steps as f64 * DT / HEALS).max(0.0) } else { c.hurt };
    let latest = |mut recent: Vec<f64>| {
        recent.sort_by(f64::total_cmp);
        recent.drain(..recent.len().saturating_sub(RECENT));
        recent
    };
    let (recent, recent_at) = (latest(c.recent), latest(c.recent_at));
    let second = c.second.map(|v| Volley { recent: latest(v.recent), ..v });
    let mut puffs = c.puffs;
    puffs.retain(|p| now - p.born < p.what.life());
    let extra = puffs.len().saturating_sub(PUFFS);
    puffs.drain(..extra);
    let mut events = c.events;
    events.retain(|e| now - e.time < REMEMBERED);
    // With the target chosen shot down, the first to be reached is next.
    let chosen = match c.chosen {
        Some(i) if c.targets[i].up() => Some(i),
        _ => next_target(&c.targets, None, flown.after),
    };
    Combat { hurt, puffs, events, chosen, recent, recent_at, second, ..c }
}

/// A round as it is once the aircraft has flown `seconds` straight to
/// where it is in `state`, its guns firing all the way: a fight under
/// way, for a picture of one.
pub fn rehearse(c: Combat, ac: &Aircraft, earth: &Earth, state: &State, seconds: f64) -> Combat {
    let frames = (seconds * 60.0).round() as usize;
    let steps = (1.0 / (60.0 * DT)).round() as usize;
    let at = |n: usize| State { pos: state.pos - state.vel * ((frames - n) * steps) as f64 * DT, ..*state };
    (0..frames).fold(c, |c, n| tick(c, ac, earth, Flown { before: &at(n), after: &at(n + 1) }, true, steps))
}

/// A number above 0 and below 1 for a gun's shot, from the world's seed.
fn random(stream: Stream, place: [u32; 3], gun: usize, shot: u32, value: u32) -> f64 {
    (xxh32(stream.key().0, &[place[0], place[1], place[2], gun as u32, shot, value]) as f64 + 0.5) / 4_294_967_296.0
}

/// A standard normal pair for a shot (Box and Muller, 1958).
fn normal(stream: Stream, place: [u32; 3], gun: usize, shot: u32) -> (f64, f64) {
    let (sin, cos) = (TAU * random(stream, place, gun, shot, 1)).sin_cos();
    let r = (-2.0 * random(stream, place, gun, shot, 0).ln()).sqrt();
    (r * cos, r * sin)
}

/// The time from a gun's shot to its next, s: by the rate that is that
/// gun's own, and by the shot. Nothing keeps two guns in step.
fn interval(guns: &Guns, place: [u32; 3], gun: usize, shot: u32) -> f64 {
    // Value 2 of the shots is not `normal`'s; the first stands for the gun.
    let own = random(GUN_RATE, place, gun, 0, 2);
    let rate = guns.rate[0] + (guns.rate[1] - guns.rate[0]) * own;
    let uneven = normal(GUN_RATE, place, gun, shot).0.clamp(-3.0, 3.0);
    (1.0 + guns.jitter * uneven) / rate
}

/// What carries guns, over a step: where it is after a share of it, and
/// the number of its first gun, which its shots' chances are by.
struct Mount<'a> {
    pose: &'a dyn Fn(f64) -> (DVec3, DQuat),
    vel: DVec3,
    omega: DVec3,
    number: usize,
    theirs: bool,
}

/// The guns of an armament over a step, each kind by `fire`; `left` has the
/// kind and the time of each shot.
#[allow(clippy::too_many_arguments)]
fn salvo(ac: &Aircraft, firing: &mut [Gun], held: bool, mount: &Mount, when: ([u32; 3], f64, DVec3), air: &dyn Fn(DVec3) -> Air, shots: &mut Vec<Shot>, mut left: impl FnMut(usize, f64)) {
    let (armament, mut rest, mut number) = (ac.description.fitted.unwrap_or(0), firing, mount.number);
    for (battery, guns) in ac.batteries().enumerate() {
        let (own, others) = std::mem::take(&mut rest).split_at_mut(guns.muzzles.len());
        fire(guns, (armament, battery), own, held, &Mount { number, ..*mount }, when, air, shots, |ready| left(battery, ready));
        (rest, number) = (others, number + guns.muzzles.len());
    }
}

/// The guns over a step from `now`: each shot from where its muzzle is at
/// its own instant. They begin almost together, and then each keeps its
/// own time.
#[allow(clippy::too_many_arguments)]
fn fire(guns: &Guns, (armament, battery): (usize, usize), firing: &mut [Gun], held: bool, mount: &Mount, (place, now, wind): ([u32; 3], f64, DVec3), air: &dyn Fn(DVec3) -> Air, shots: &mut Vec<Shot>, mut left: impl FnMut(f64)) {
    let then = now + DT;
    for (i, slot) in firing.iter_mut().enumerate().take(guns.muzzles.len()) {
        let gun = *slot;
        let number = mount.number + i;
        let begins = now + guns.delay * random(GUN_RATE, place, number, gun.shots, 3);
        let ready = if gun.held { gun.next.max(now) } else { gun.next.max(begins) };
        *slot = Gun { next: if held { ready } else { gun.next }, held, ..gun };
        if !held || ready >= then {
            continue;
        }
        let (pos, att) = (mount.pose)((ready - now) / DT);
        let bore = guns.bore(i);
        let (right, up) = normal(GUN_DISPERSION, place, number, gun.shots);
        let way = (bore + DVec3::new(0.0, right, up) * guns.dispersion).normalize();
        let muzzle = guns.muzzles[i];
        let own = mount.vel + att * mount.omega.cross(muzzle);
        let from = pos + att * muzzle;
        let vel = own + att * way * guns.round.muzzle_velocity;
        let (to, vel) = guns.round.fly(from, vel, &air(from), wind, then - ready);
        shots.push(Shot { pos: to, vel, age: 0, tracer: gun.shots % guns.tracer == i as u32 % guns.tracer, armament, battery, theirs: mount.theirs });
        *slot = Gun { next: ready + interval(guns, place, number, gun.shots), last: ready, shots: gun.shots + 1, held };
        left(ready);
    }
}

/// What a shot is.
fn fired<'a>(ac: &'a Aircraft, shot: &Shot) -> Option<&'a Round> {
    Some(&ac.description.armaments.get(shot.armament)?.batteries().nth(shot.battery)?.round)
}

fn one(mut c: Combat, ac: &Aircraft, earth: &Earth, flown: Flown, trigger: bool, share: (f64, f64)) -> Combat {
    let (before, after) = (flown.before, flown.after);
    let pose = |t: f64| (before.pos.lerp(after.pos, t), before.att.slerp(after.att, t));
    let now = c.time();
    let then = now + DT;
    let (pos, att) = pose(share.1);
    let wind = earth.wind_near(&after.around, after.time, pos);
    let mean = |p: DVec3| {
        let g = geodesy::from_ecef(p);
        (g, earth.altitude(g.lat, g.lon, g.height))
    };

    // The enemies fly, and with them the targets that they are.
    let were = c.targets.clone();
    if !c.enemies.is_empty() {
        let player = Player { pos, vel: after.vel, acc: pulls(after), att, flies: !after.crashed && !c.struck, game: !c.peace, hunted: false, utc: c.utc, air: after.around.at(after.time), light: Light { lit: c.light.lit || trigger, ..c.light } };
        c = fly(c, ac, earth, &player, wind, then);
    }

    c.fresh = (c.fresh - REGAINS * DT).max(0.0);

    // The rounds in flight, each along the line it covers in this step.
    let rounds = std::mem::take(&mut c.shots);
    for shot in rounds {
        let Some(round) = fired(ac, &shot) else { continue };
        let (g, altitude) = mean(shot.pos);
        let air = earth.weather.air(altitude);
        let (to, vel) = round.fly(shot.pos, shot.vel, &air, wind, DT);
        if shot.theirs {
            let (was, turned) = pose(share.0);
            let (a, b) = (turned.conjugate() * (shot.pos - was), att.conjugate() * (to - pos));
            let near = |p: DVec3| p.length_squared() < (ac.wing_span + 10.0).powi(2);
            if let Some((at, part)) = Some((a, b)).filter(|_| !after.crashed && near(a)).and_then(|(a, b)| ac.met(a, b)) {
                let loses = (round.damage / HOLDS).min(AT_ONCE - c.fresh).max(0.0);
                // Its parts wear by as much as its health.
                c.wounds.push(Wound::new(ac, part, a.lerp(b, at), loses * HOLDS, random(COMBAT_PILOT, c.place, 99, c.taken, 10)));
                c.taken += 1;
                (c.hurt, c.fresh) = (c.hurt + loses, c.fresh + loses);
                let at = shot.pos.lerp(to, at);
                c.puffs.push(Puff { what: Smoke::Hit, pos: at, vel: after.vel, born: then, size: 1.6 });
                c.events.push(Event { what: Happened::Struck, time: then, pos: at });
                continue;
            }
        }
        let struck = c.targets.iter().enumerate().filter(|(_, t)| !shot.theirs && t.up()).filter_map(|(i, t)| Some((i, t.met(ac, &were[i], shot.pos, to)?))).min_by(|a, b| a.1.0.total_cmp(&b.1.0));
        if let Some((i, (at, part))) = struck {
            c = hit(c, i, ac, (shot.pos.lerp(to, at), part), round.damage, then, wind);
            continue;
        }
        if shot.age % GROUND_EVERY == 0 && g.height < (earth.ground)(g.lat, g.lon) {
            c.puffs.push(Puff { what: Smoke::Dust, pos: shot.pos, vel: wind, born: then, size: 2.5 });
            continue;
        }
        if f64::from(shot.age) * DT < ROUND_LIFE {
            c.shots.push(Shot { pos: to, vel, age: shot.age + 1, ..shot });
        }
    }

    // The guns, the player's and the enemies'.
    if ac.guns().is_some() {
        let from = |p: DVec3| earth.weather.air(mean(p).1);
        let held = trigger && !after.crashed && !matches!(c.over, Some(Over::Lost { .. }));
        let own = Mount { pose: &|t| pose(share.0 + (share.1 - share.0) * t), vel: after.vel, omega: after.omega, number: 0, theirs: false };
        let (mut firing, mut shots, mut recent) = (std::mem::take(&mut c.guns), std::mem::take(&mut c.shots), std::mem::take(&mut c.recent));
        let [mut second, mut second_at] = std::mem::take(&mut c.second);
        let before = shots.len();
        salvo(ac, &mut firing, held, &own, (c.place, now, wind), &from, &mut shots, |battery, ready| if battery == 0 { recent.push(ready) } else { second.add(ready) });
        c.fired += (shots.len() - before) as u32;
        for (n, e) in c.enemies.iter_mut().enumerate().filter(|(_, e)| e.fires || e.guns[0].held) {
            let s = e.state;
            let mount = Mount { pose: &|t| (s.pos + s.vel * ((t - 1.0) * DT), s.att), vel: s.vel, omega: s.omega, number: 16 * (n + 1), theirs: true };
            salvo(ac, &mut e.guns, e.fires, &mount, (c.place, now, wind), &from, &mut shots, |battery, ready| {
                if battery == 0 { c.recent_at.push(ready) } else { second_at.add(ready) }
                c.fired_at += 1;
                c.shooter = n;
            });
        }
        (c.guns, c.shots, c.recent, c.second) = (firing, shots, recent, [second, second_at]);
    }

    // The targets that go down.
    let mut puffs = std::mem::take(&mut c.puffs);
    c.targets = c.targets.into_iter().enumerate().map(|(i, t)| if t.kind == Kind::Enemy { t } else { falls(t, i, ac, earth, then, c.steps, wind, &mut puffs) }).collect();
    c.puffs = puffs;

    // The aircraft against them, by the points of its hull.
    let lost = matches!(c.over, Some(Over::Lost { .. }));
    if !lost && !after.crashed {
        let (from, turned) = pose(share.0);
        let solid = |t: &Target| t.up() || (t.kind != Kind::Balloon && !t.gone);
        let into = c.targets.iter().zip(&were).position(|(t, was)| solid(t) && ac.hull.points.iter().any(|&p| t.met(ac, was, from + turned * p, pos + att * p).is_some()));
        if let Some(i) = into {
            c.struck = true;
            // An aircraft flown into goes down as well, for no points.
            if c.targets[i].kind == Kind::Enemy {
                c.targets[i].down.get_or_insert(then);
            }
        }
    }
    c.struck |= c.hurt >= 1.0;
    if !lost && (c.struck || after.crashed) {
        let time = if let Some(Over::Cleared { time, .. }) = c.over { time } else { then };
        // A sky already cleared stays cleared.
        if c.over.is_none() {
            c.over = Some(Over::Lost { time });
            c.events.push(Event { what: Happened::Lost, time: then, pos });
        }
        if c.wrecked.is_none() {
            c.wrecked = Some(then);
            c.puffs.extend(blast(pos, wind, then, 9.0, 5));
        }
    }
    c = follow(c, ac, earth, pos, then);
    c.steps += 1;
    c
}

/// The next wave, some time after the last enemy of this one is down. The
/// player's aircraft is whole again with it.
fn follow(mut c: Combat, ac: &Aircraft, earth: &Earth, player: DVec3, now: f64) -> Combat {
    if c.over.is_some() || c.wave + 1 >= c.waves() || c.enemies.iter().any(|e| c.targets[e.target].up()) {
        return c;
    }
    let next = *c.next.get_or_insert(now + PAUSE);
    if now < next {
        return c;
    }
    (c.wave, c.next) = (c.wave + 1, None);
    let come = field::wave(ac, earth, c.place, &c.posts, &c.gates, c.wave, c.targets.len(), player);
    c.targets.extend(come.iter().map(target));
    c.events.push(Event { what: Happened::Wave { number: c.wave as u32 + 1 }, time: now, pos: come.first().map_or(player, |e| e.state.pos) });
    c.enemies.extend(come);
    c.mended = true;
    c
}

/// The enemies a step further on: those that are up as their pilots have
/// them, the others as they fall, burning, until they reach the ground.
fn fly(mut c: Combat, ac: &Aircraft, earth: &Earth, player: &Player, wind: DVec3, now: f64) -> Combat {
    for n in 0..c.enemies.len() {
        let e = c.enemies[n];
        let Some(&t) = c.targets.get(e.target) else { continue };
        if t.gone {
            // The wreck slides on, until it lies still.
            c.enemies[n] = e.falls(ac, earth, player, c.place);
            continue;
        }
        let e = if t.up() {
            let others = c.targets.iter().enumerate().filter(|&(i, o)| i != e.target && !o.gone && o.pos.distance_squared(t.pos) < 4e6);
            let hazards: Vec<Hazard> = if e.thinks(c.steps) { others.map(|(_, o)| Hazard { pos: o.pos, vel: o.vel, radius: o.kind.half(ac).max_element() + 25.0, look: 5.0 }).collect() } else { Vec::new() };
            let after = c.enemies.iter().enumerate().filter(|&(m, o)| m != n && o.mind != Mind::Patrol && c.targets[o.target].up()).count();
            e.advance(ac, earth, &Player { hunted: after >= WAVES[c.wave].attackers, ..*player }, &hazards, c.place, c.steps)
        } else {
            e.falls(ac, earth, player, c.place)
        };
        c.enemies[n] = e;
        c.targets[e.target] = shown(&e, t);
        let every = |steps: u64| (c.steps + 7 * n as u64) % steps == 0;
        let tail = e.state.pos - e.state.att * DVec3::X * 2.0;
        if !t.up() && every(10) {
            c.puffs.push(Puff { what: Smoke::Fire, pos: tail, vel: e.state.vel * 0.6, born: now, size: 2.6 });
        }
        // The nearer to its end, the thicker the smoke, and at last flames.
        let worst = t.damage.max(if e.state.damage.fire.iter().any(|&f| f > 0.0) { 0.5 } else { 0.0 });
        let smoke = if t.up() { TRAILS.iter().rev().find(|s| worst >= s.0).map(|s| (s.1, 20)) } else { Some((4.0, 15)) };
        if let Some((size, _)) = smoke.filter(|s| every(s.1)) {
            c.puffs.push(Puff { what: Smoke::Smoke, pos: tail, vel: wind, born: now, size });
        }
        if t.up() && worst >= FLAMES && every(10) {
            c.puffs.push(Puff { what: Smoke::Fire, pos: tail, vel: e.state.vel * 0.8, born: now, size: 1.1 });
        }
        // A fire can do what the rounds did not.
        if t.up() && (e.state.crashed || (!e.state.damage.is_whole() && !fights(ac, &e.state))) {
            c = down(c, e.target, now, wind);
        }
        if e.state.crashed {
            c.targets[e.target].gone = true;
            c.puffs.extend(blast(e.state.pos, wind, now, 9.0, 5));
        }
    }
    c
}

/// A round hits a target.
fn hit(mut c: Combat, i: usize, ac: &Aircraft, (at, part): (DVec3, Part), damage: f64, now: f64, wind: DVec3) -> Combat {
    let t = c.targets[i];
    let sound = c.enemies.iter_mut().find(|e| e.target == i).is_none_or(|e| {
        let own = t.att.conjugate() * (at - t.pos);
        e.state.damage = Wound::new(ac, part, own, damage, random(COMBAT_PILOT, c.place, i, c.hits, 10)).on(ac, e.state.damage);
        // It knows now.
        (e.threatened, e.since) = (Some(now), Some(now - 10.0));
        fights(ac, &e.state)
    });
    let total = t.damage + damage / t.kind.strength();
    c.hits += 1;
    c.puffs.push(Puff { what: Smoke::Hit, pos: at, vel: DVec3::ZERO, born: now, size: 2.6 });
    c.targets[i].damage = if sound { total.min(1.0) } else { 1.0 };
    if total < 1.0 - 1e-9 && sound {
        c.events.push(Event { what: Happened::Hit, time: now, pos: at });
        return c;
    }
    down(c, i, now, wind)
}

/// A target goes down, for its points.
fn down(mut c: Combat, i: usize, now: f64, wind: DVec3) -> Combat {
    let t = c.targets[i];
    let last = c.targets.iter().filter_map(|t| t.down).fold(f64::NEG_INFINITY, f64::max);
    c.series = if now - last < SERIES { c.series + 1 } else { 1 };
    let times = c.series.min(TIMES);
    let points = t.kind.points() * times;
    c.targets[i].down = Some(now);
    c.score += points;
    c.events.push(Event { what: Happened::Down { points, times }, time: now, pos: t.pos });
    match t.kind {
        Kind::Balloon => c.puffs.extend(blast(t.pos, wind, now, 7.0, 3)),
        Kind::Enemy => c.puffs.extend(blast(t.pos, t.vel * 0.7, now, 8.0, 5)),
        // Along its hull.
        Kind::Zeppelin => (-2..=2).for_each(|n| c.puffs.extend(blast(t.pos + t.att * DVec3::new(20.0 * f64::from(n), 0.0, 0.0), wind, now, 16.0, 3))),
    }
    if c.over.is_none() && c.left() == 0 && c.wave + 1 == c.waves() {
        let bonus = bonus(now);
        c.over = Some(Over::Cleared { time: now, bonus });
        c.events.push(Event { what: Happened::Cleared { bonus }, time: now, pos: t.pos });
    }
    c
}

/// An explosion: a ball of fire, and fire thrown out of it.
pub fn blast(at: DVec3, wind: DVec3, now: f64, size: f64, parts: usize) -> impl Iterator<Item = Puff> {
    let up = at.normalize();
    let (east, north) = up.any_orthonormal_pair();
    let thrown = (0..parts).map(move |i| {
        let (sin, cos) = (TAU * i as f64 / parts as f64).sin_cos();
        let way = east * cos + north * sin + up * 0.7;
        Puff { what: Smoke::Fire, pos: at + way * size * 0.4, vel: wind + way * size, born: now, size: size * 0.5 }
    });
    let smoke = Puff { what: Smoke::Smoke, pos: at, vel: wind + up * 3.0, born: now, size: size * 1.3 };
    [Puff { what: Smoke::Blast, pos: at, vel: wind, born: now, size }, smoke].into_iter().chain(thrown)
}

/// A target shot down, a step later: it sinks, turns over, burns, and is
/// gone when it reaches the ground.
fn falls(t: Target, n: usize, ac: &Aircraft, earth: &Earth, now: f64, step: u64, wind: DVec3, puffs: &mut Vec<Puff>) -> Target {
    let Some(down) = t.down.filter(|_| !t.gone) else {
        return t;
    };
    let since = now - down;
    let up = t.pos.normalize();
    let (fastest, soon) = t.kind.sinking();
    let speed = fastest * (1.0 - (-since / soon).exp());
    let pos = t.pos - up * speed * DT;
    let att = match t.kind {
        Kind::Balloon => t.att,
        // Nose down by up to 30 degrees, about its own right.
        Kind::Zeppelin | Kind::Enemy => t.att * DQuat::from_rotation_y(-0.33 * FRAC_PI_2 * DT / soon * (-since / soon).exp()),
    };
    // The fire along it, and the smoke over it.
    let along = |k: u64, of: u64| t.kind.half(ac).x * 0.8 * (2.0 * ((k * 7) % of) as f64 / of as f64 - 1.0);
    let every = |steps: u64| (step + n as u64 * 5) % steps == 0;
    let turn = step / 5;
    let (fire, smoke) = match t.kind {
        Kind::Balloon => (every(20) && since < 6.0, every(30)),
        Kind::Zeppelin | Kind::Enemy => (every(16), every(50)),
    };
    let size = if t.kind == Kind::Balloon { 3.5 } else { 12.0 };
    if fire {
        let at = pos + att * DVec3::new(along(turn, 11), 0.0, -0.5 * t.kind.half(ac).z);
        puffs.push(Puff { what: Smoke::Fire, pos: at, vel: wind + up * 5.0, born: now, size });
    }
    if smoke {
        let at = pos + att * DVec3::new(along(turn, 5), 0.0, -t.kind.half(ac).z);
        puffs.push(Puff { what: Smoke::Smoke, pos: at, vel: wind + up * 6.0, born: now, size: size * 1.4 });
    }
    let g = geodesy::from_ecef(pos);
    let landed = step % 25 == 0 && g.height - 0.5 * t.kind.half(ac).z < (earth.ground)(g.lat, g.lon);
    if landed {
        puffs.extend(blast(pos, wind, now, 1.6 * size, 5));
    }
    Target { pos, att, gone: landed, ..t }
}
