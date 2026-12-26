//! What is heard of a round: each of the guns' shots by the ways it
//! comes to the listener (`sound::gunfire`), the rounds that burst where
//! they hit, and the targets that explode.

use glam::DVec3;
use sim::armament;
use sim::{Aircraft, Earth, State, geodesy};
use sound::blasts::{Blast, Blasts, Guns, HITS};
use sound::gunfire;

use crate::{Combat, Event, Happened, Kind};

/// How loud an explosion is at 1 m, Pa, and how long, s (`sound::Blast`):
/// for the ear, as the guns are.
pub const BURNS: (f64, f64) = (40_000.0, 0.03);
const POPS: (f64, f64) = (12_000.0, 0.012);

/// How long after it is due an explosion can begin, s: more than a frame's
/// 0.1 s.
const FRESH: f64 = 0.12;

/// The recoil over the round's own momentum: the gas leaves with the rest.
/// Estimated.
const RECOIL: f64 = 1.5;

/// The least that a round of the player's is heard to burst with on a
/// target, J, and from how far off at most, m: so that each hit is heard. A
/// game's numbers.
const STRIKES: f64 = 6000.0;
const NEAR: f64 = 90.0;

/// How far off an enemy's engine begins to be heard over the player's, and
/// from where on all of it is, m. Estimates.
const HEARD: f64 = 1200.0;
const WHOLE: f64 = 700.0;

/// Who hears it: where, ECEF, how fast that moves over the earth, and the
/// speed of sound there.
#[derive(Clone, Copy, Debug)]
pub struct Listener {
    pub at: DVec3,
    pub moves: DVec3,
    pub speed_of_sound: f64,
}

/// A gun as it sounds, in air of a density, kg/m^3.
pub fn gun(guns: &armament::Guns, density: f64, speed_of_sound: f64) -> gunfire::Gun {
    let round = &guns.round;
    let area = std::f64::consts::PI * round.calibre * round.calibre / 4.0;
    let drag = 0.5 * density * area * round.drag_coefficient(round.muzzle_velocity / speed_of_sound);
    let middle = guns.muzzles.iter().map(|m| m.y).sum::<f64>() / guns.muzzles.len() as f64;
    gunfire::Gun {
        calibre: round.calibre,
        energy: guns.energy(),
        speed: round.muzzle_velocity,
        slows: round.mass / drag.max(1e-9),
        impulse: RECOIL * round.mass * round.muzzle_velocity,
        every: 2.0 / (guns.rate[0] + guns.rate[1]),
        across: (guns.muzzles.iter().map(|m| (m.y - middle).powi(2)).sum::<f64>() / guns.muzzles.len() as f64).sqrt(),
        converge: guns.converge,
        strays: guns.dispersion,
    }
}

/// The nearest enemy to a place, if its engine is heard there, and how much
/// of it, 0 to 1.
pub fn passing(c: &Combat, at: DVec3) -> Option<(&State, f64)> {
    let far = |s: &State| s.pos.distance(at);
    let near = c.enemies.iter().map(|e| &e.state).filter(|s| !s.crashed).min_by(|a, b| far(a).total_cmp(&far(b)))?;
    let level = ((HEARD - far(near)) / (HEARD - WHOLE)).clamp(0.0, 1.0);
    (level > 0.0).then_some((near, level))
}

/// What `who` hears of the round, the aircraft in `state`.
pub fn heard(c: &Combat, ac: &Aircraft, earth: &Earth, state: &State, who: &Listener) -> Blasts {
    let Some(first) = ac.guns() else { return Blasts::default() };
    let second = ac.batteries().nth(1);
    let speed_of_sound = who.speed_of_sound.max(1.0);
    let moves = who.moves.to_array();
    let place = |p: DVec3| {
        let g = geodesy::from_ecef(p);
        (g.height - (earth.ground)(g.lat, g.lon), earth.altitude(g.lat, g.lon, g.height))
    };
    let (ear, _) = place(who.at);
    let firing = |guns: &armament::Guns, state: &State, fired: u32, recent: &[f64]| {
        let muzzle = state.pos + state.att * (guns.muzzles.iter().sum::<DVec3>() / guns.muzzles.len() as f64);
        let (above, altitude) = place(muzzle);
        let gun = gun(guns, earth.weather.air(altitude).density, speed_of_sound);
        let place = gunfire::Place {
            listener: (who.at - muzzle).to_array(),
            moves,
            velocity: state.vel.to_array(),
            bore: (state.att * DVec3::X).to_array(),
            up: who.at.normalize().to_array(),
            heights: [above, ear],
            speed_of_sound,
        };
        gunfire::guns(&gun, &place, c.time(), fired, recent)
    };

    // The rounds that hit, the last first, each heard from where it did.
    let struck = c.events.iter().rev().filter(|e| matches!(e.what, Happened::Hit | Happened::Struck | Happened::Down { .. }));
    let hit = |e: &Event| match e.what {
        Happened::Struck => (first.round.burst, who.at - e.pos),
        _ => (first.round.burst.max(STRIKES), (who.at - e.pos).clamp_length_max(NEAR)),
    };
    let struck: Vec<_> = struck.take(HITS).map(|e| (e.time, hit(e))).map(|(time, (burst, to))| (time, gunfire::hit(burst, to.to_array(), moves, speed_of_sound))).collect();

    let down = c.targets.iter().filter_map(|t| t.down.map(|time| (time, t.pos, if t.kind == Kind::Balloon { POPS } else { BURNS })));
    let lost = c.wrecked.map(|time| (time, state.pos, BURNS));
    let since = |&(time, pos, _): &(f64, DVec3, _)| c.time() - time - pos.distance(who.at) / speed_of_sound;
    let come = |burst: &_| since(burst) >= 0.0;
    let bursts: Vec<_> = down.chain(lost).filter(come).collect();
    let last = bursts.iter().max_by(|a, b| a.0.total_cmp(&b.0));
    let silent = Guns { now: c.time(), ..Guns::default() };
    Blasts {
        guns: firing(first, state, c.fired - c.second[0].fired, &c.recent),
        second: second.map_or(silent, |guns| firing(guns, state, c.second[0].fired, &c.second[0].recent)),
        // The enemies' are all heard from the one that fired last.
        theirs: c.enemies.get(c.shooter).filter(|_| c.fired_at > 0).map_or(silent, |e| firing(first, &e.state, c.fired_at - c.second[1].fired, &c.recent_at)),
        their_second: c.enemies.get(c.shooter).zip(second).filter(|_| c.fired_at > 0).map_or(silent, |(e, guns)| firing(guns, &e.state, c.second[1].fired, &c.second[1].recent)),
        hits: gunfire::hits(c.hits + c.taken, &struck),
        bursts: bursts.len() as f64,
        burst: last.map_or(Blast::default(), |burst| {
            // One long past makes no sound where the listening begins.
            let &(_, pos, (peak, time)) = burst;
            Blast::at(if since(burst) < FRESH { peak } else { 0.0 }, time, pos.distance(who.at))
        }),
        ..Blasts::default()
    }
}
