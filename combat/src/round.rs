//! A round of Air Combat, `Combat`, and how it advances: `tick`.
//!
//! The clock is the round's own, in the simulation's steps (`DT`): a
//! round goes on while a crashed aircraft lies still, and the same
//! inputs give the same round again. Within a frame the aircraft is
//! taken to move in a straight line from where the frame found it to
//! where it left it.

use std::f64::consts::{FRAC_PI_2, TAU};

use glam::{DQuat, DVec3};
use noise::{GUN_DISPERSION, GUN_RATE, Stream, xxh32};
use serde::{Deserialize, Serialize};
use sim::armament::{Guns, Round};
use sim::geodesy;
use sim::{Aircraft, DT, Earth, State};

use crate::field::{self, Place};

/// What the time bonus starts from, and when it reaches zero, s.
pub const BONUS: u32 = 2000;
pub const PAR: f64 = 360.0;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Balloon,
    Zeppelin,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Balloon => "BALLOON",
            Kind::Zeppelin => "ZEPPELIN",
        }
    }

    pub fn points(self) -> u32 {
        match self {
            Kind::Balloon => 100,
            Kind::Zeppelin => 500,
        }
    }

    /// Half its length, width and height, m, an ellipsoid's. The balloon
    /// is of about 3000 m^3, as one for eight passengers. The zeppelin is
    /// as long and as thick as LZ 120 Bodensee, 120.8 m by 18.7 m
    /// (D. H. Robinson, "Giants in the Sky", 1973, appendix A).
    pub fn half(self) -> DVec3 {
        match self {
            Kind::Balloon => DVec3::new(8.5, 8.5, 10.0),
            Kind::Zeppelin => DVec3::new(60.4, 9.35, 9.35),
        }
    }

    /// The hits of a 20 mm explosive shell it takes (`Round::damage`). A
    /// real balloon stays up with a few holes in it: a game's numbers.
    fn strength(self) -> f64 {
        match self {
            Kind::Balloon => 6.0,
            Kind::Zeppelin => 70.0,
        }
    }

    /// How fast it goes down at last, m/s, and how soon it does, s.
    fn sinking(self) -> (f64, f64) {
        match self {
            Kind::Balloon => (24.0, 3.0),
            Kind::Zeppelin => (22.0, 7.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub kind: Kind,
    /// Its middle, ECEF, m, and its axes (forward, right, down) to ECEF.
    pub pos: DVec3,
    pub att: DQuat,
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

    /// The share of the way from `a` to `b` at which a point first
    /// touches it, if it does.
    pub fn crossed(&self, a: DVec3, b: DVec3) -> Option<f64> {
        let unit = |p: DVec3| self.att.conjugate() * (p - self.pos) / self.kind.half();
        let (a, d) = (unit(a), unit(b) - unit(a));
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
}

/// A round in flight.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub pos: DVec3,
    pub vel: DVec3,
    /// Steps since it was fired.
    pub age: u32,
    pub tracer: bool,
    /// Which of the aircraft's armaments fired it.
    #[serde(default)]
    pub armament: usize,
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
    Down { points: u32 },
    Cleared { bonus: u32 },
    Lost,
}

/// Something that happened, for the callouts and the sound.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub what: Happened,
    pub time: f64,
    pub pos: DVec3,
}

/// How a round ended.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Over {
    Cleared { time: f64, bonus: u32 },
    /// The aircraft crashed.
    Lost { time: f64 },
}

/// A round of Air Combat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Combat {
    pub place: [u32; 3],
    /// Steps since the start.
    pub steps: u64,
    pub targets: Vec<Target>,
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
    /// Rounds fired, and rounds that hit.
    pub fired: u32,
    pub hits: u32,
    /// When the last `RECENT` rounds left, the newest last.
    #[serde(default)]
    pub recent: Vec<f64>,
    /// The target the player has chosen, by its place in `targets`.
    pub chosen: Option<usize>,
    pub over: Option<Over>,
    /// The aircraft flew into a target.
    pub struck: bool,
}

impl Combat {
    pub fn time(&self) -> f64 {
        self.steps as f64 * DT
    }

    pub fn left(&self) -> usize {
        self.targets.iter().filter(|t| t.up()).count()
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
    vec![Gun::default(); ac.guns().map_or(0, |g| g.muzzles.len())]
}

/// A round about to start at a place.
pub fn begin(ac: &Aircraft, earth: &Earth, place: &Place) -> Combat {
    let targets: Vec<Target> = field::targets(earth, place).into_iter().map(|(kind, pos, att)| Target { kind, pos, att, damage: 0.0, down: None, gone: false }).collect();
    Combat {
        place: field::seed(place),
        steps: 0,
        chosen: (!targets.is_empty()).then_some(0),
        targets,
        guns: armed(ac),
        armament: ac.description.fitted,
        shots: Vec::new(),
        puffs: Vec::new(),
        events: Vec::new(),
        score: 0,
        fired: 0,
        hits: 0,
        recent: Vec::new(),
        over: None,
        struck: false,
    }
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
    let c = (0..steps).fold(c, |c, i| {
        let at = |i: usize| i as f64 / steps as f64;
        one(c, ac, earth, flown, trigger, (at(i), at(i + 1)))
    });
    let now = c.time();
    let mut recent = c.recent;
    recent.sort_by(f64::total_cmp);
    recent.drain(..recent.len().saturating_sub(RECENT));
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
    Combat { puffs, events, chosen, recent, ..c }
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

/// The air's velocity over the earth at a place, ECEF.
pub fn wind(earth: &Earth, pos: DVec3) -> DVec3 {
    if earth.weather.wind == DVec3::ZERO { DVec3::ZERO } else { geodesy::local(pos).frame * earth.weather.wind }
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

/// What a shot is.
fn fired<'a>(ac: &'a Aircraft, shot: &Shot) -> Option<&'a Round> {
    Some(&ac.description.armaments.get(shot.armament)?.guns.as_ref()?.round)
}

fn one(mut c: Combat, ac: &Aircraft, earth: &Earth, flown: Flown, trigger: bool, share: (f64, f64)) -> Combat {
    let (before, after) = (flown.before, flown.after);
    let pose = |t: f64| (before.pos.lerp(after.pos, t), before.att.slerp(after.att, t));
    let now = c.time();
    let then = now + DT;
    let (pos, att) = pose(share.1);
    let wind = wind(earth, pos);
    let mean = |p: DVec3| {
        let g = geodesy::from_ecef(p);
        (g, earth.altitude(g.lat, g.lon, g.height))
    };

    // The rounds in flight, each along the line it covers in this step.
    let rounds = std::mem::take(&mut c.shots);
    for shot in rounds {
        let Some(round) = fired(ac, &shot) else { continue };
        let (g, altitude) = mean(shot.pos);
        let air = earth.weather.air(altitude);
        let (to, vel) = round.fly(shot.pos, shot.vel, &air, wind, DT);
        let struck = c.targets.iter().enumerate().filter(|(_, t)| t.up()).filter_map(|(i, t)| Some((i, t.crossed(shot.pos, to)?))).min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, at)) = struck {
            c = hit(c, i, shot.pos.lerp(to, at), round.damage, then, wind);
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

    // The guns: each shot from where its muzzle is at its own instant.
    // They begin almost together, and then each keeps its own time.
    let held = trigger && !after.crashed && !matches!(c.over, Some(Over::Lost { .. }));
    for (i, guns) in ac.guns().into_iter().flat_map(|g| (0..g.muzzles.len()).map(move |i| (i, g))) {
        let gun = c.guns[i];
        let begins = now + guns.delay * random(GUN_RATE, c.place, i, gun.shots, 3);
        let ready = if gun.held { gun.next.max(now) } else { gun.next.max(begins) };
        c.guns[i] = Gun { next: if held { ready } else { gun.next }, held, ..gun };
        if !held || ready >= then {
            continue;
        }
        let (pos, att) = pose(share.0 + (share.1 - share.0) * (ready - now) / DT);
        let bore = guns.bore(i);
        let (right, up) = normal(GUN_DISPERSION, c.place, i, gun.shots);
        let way = (bore + DVec3::new(0.0, right, up) * guns.dispersion).normalize();
        let muzzle = guns.muzzles[i];
        let own = after.vel + att * after.omega.cross(muzzle);
        let from = pos + att * muzzle;
        let vel = own + att * way * guns.round.muzzle_velocity;
        let (_, altitude) = mean(from);
        let (to, vel) = guns.round.fly(from, vel, &earth.weather.air(altitude), wind, then - ready);
        c.shots.push(Shot { pos: to, vel, age: 0, tracer: gun.shots % guns.tracer == i as u32 % guns.tracer, armament: c.armament.unwrap_or(0) });
        c.guns[i] = Gun { next: ready + interval(guns, c.place, i, gun.shots), last: ready, shots: gun.shots + 1, held };
        c.fired += 1;
        c.recent.push(ready);
    }

    // The targets that go down.
    let mut puffs = std::mem::take(&mut c.puffs);
    c.targets = c.targets.into_iter().enumerate().map(|(i, t)| falls(t, i, earth, then, c.steps, wind, &mut puffs)).collect();
    c.puffs = puffs;

    // The aircraft against them, by the points of its hull.
    let lost = matches!(c.over, Some(Over::Lost { .. }));
    if !lost && !after.crashed {
        let (from, turned) = pose(share.0);
        let solid = |t: &&Target| t.up() || (t.kind == Kind::Zeppelin && !t.gone);
        let into = c.targets.iter().filter(solid).any(|t| ac.hull.points.iter().any(|&p| t.crossed(from + turned * p, pos + att * p).is_some()));
        c.struck |= into;
    }
    if !lost && (c.struck || after.crashed) {
        let time = if let Some(Over::Cleared { time, .. }) = c.over { time } else { then };
        // A sky already cleared stays cleared.
        if c.over.is_none() {
            c.over = Some(Over::Lost { time });
            c.events.push(Event { what: Happened::Lost, time: then, pos });
            c.puffs.extend(blast(pos, wind, then, 9.0, 5));
        }
    }
    c.steps += 1;
    c
}

/// A round hits a target.
fn hit(mut c: Combat, i: usize, at: DVec3, damage: f64, now: f64, wind: DVec3) -> Combat {
    let t = c.targets[i];
    let total = t.damage + damage / t.kind.strength();
    c.hits += 1;
    c.puffs.push(Puff { what: Smoke::Hit, pos: at, vel: DVec3::ZERO, born: now, size: 2.6 });
    c.targets[i].damage = total.min(1.0);
    if total < 1.0 - 1e-9 {
        c.events.push(Event { what: Happened::Hit, time: now, pos: at });
        return c;
    }
    c.targets[i].down = Some(now);
    c.score += t.kind.points();
    c.events.push(Event { what: Happened::Down { points: t.kind.points() }, time: now, pos: t.pos });
    match t.kind {
        Kind::Balloon => c.puffs.extend(blast(t.pos, wind, now, 7.0, 3)),
        // Along its hull.
        Kind::Zeppelin => (-2..=2).for_each(|n| c.puffs.extend(blast(t.pos + t.att * DVec3::new(20.0 * f64::from(n), 0.0, 0.0), wind, now, 16.0, 3))),
    }
    if c.over.is_none() && c.left() == 0 {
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
fn falls(t: Target, n: usize, earth: &Earth, now: f64, step: u64, wind: DVec3, puffs: &mut Vec<Puff>) -> Target {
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
        Kind::Zeppelin => t.att * DQuat::from_rotation_y(-0.33 * FRAC_PI_2 * DT / soon * (-since / soon).exp()),
    };
    // The fire along it, and the smoke over it.
    let along = |k: u64, of: u64| t.kind.half().x * 0.8 * (2.0 * ((k * 7) % of) as f64 / of as f64 - 1.0);
    let every = |steps: u64| (step + n as u64 * 5) % steps == 0;
    let turn = step / 5;
    let (fire, smoke) = match t.kind {
        Kind::Balloon => (every(20) && since < 6.0, every(30)),
        Kind::Zeppelin => (every(16), every(50)),
    };
    let size = if t.kind == Kind::Balloon { 3.5 } else { 12.0 };
    if fire {
        let at = pos + att * DVec3::new(along(turn, 11), 0.0, -0.5 * t.kind.half().z);
        puffs.push(Puff { what: Smoke::Fire, pos: at, vel: wind + up * 5.0, born: now, size });
    }
    if smoke {
        let at = pos + att * DVec3::new(along(turn, 5), 0.0, -t.kind.half().z);
        puffs.push(Puff { what: Smoke::Smoke, pos: at, vel: wind + up * 6.0, born: now, size: size * 1.4 });
    }
    let g = geodesy::from_ecef(pos);
    let landed = step % 25 == 0 && g.height - 0.5 * t.kind.half().z < (earth.ground)(g.lat, g.lon);
    if landed {
        puffs.extend(blast(pos, wind, now, 1.6 * size, 5));
    }
    Target { pos, att, gone: landed, ..t }
}
