//! What is heard of a round: each of the guns' shots by the ways it
//! comes to the listener (`sound::gunfire`), the rounds that burst where
//! they hit, and the targets that explode.

use glam::DVec3;
use sim::armament::Guns;
use sim::{Aircraft, Earth, State, geodesy};
use sound::blasts::{Blast, Blasts, HITS, Hits};
use sound::gunfire;

use crate::{Combat, Happened, Kind, Over};

/// How loud an explosion is at 1 m, Pa, and how long, s (`sound::Blast`):
/// for the ear, as the guns are.
const BURNS: (f64, f64) = (40_000.0, 0.03);
const POPS: (f64, f64) = (12_000.0, 0.012);

/// The recoil over the round's own momentum: the gas leaves with the rest.
/// Estimated.
const RECOIL: f64 = 1.5;

/// Who hears it: where, ECEF, how fast that moves over the earth, and the
/// speed of sound there.
#[derive(Clone, Copy, Debug)]
pub struct Listener {
    pub at: DVec3,
    pub moves: DVec3,
    pub speed_of_sound: f64,
}

/// A gun as it sounds, in air of a density, kg/m^3.
pub fn gun(guns: &Guns, density: f64, speed_of_sound: f64) -> gunfire::Gun {
    let round = &guns.round;
    let area = std::f64::consts::PI * round.calibre * round.calibre / 4.0;
    let drag = 0.5 * density * area * round.drag_coefficient(round.muzzle_velocity / speed_of_sound);
    gunfire::Gun {
        calibre: round.calibre,
        energy: guns.energy(),
        speed: round.muzzle_velocity,
        slows: round.mass / drag.max(1e-9),
        impulse: RECOIL * round.mass * round.muzzle_velocity,
        every: 2.0 / (guns.rate[0] + guns.rate[1]),
    }
}

/// What `who` hears of the round, the aircraft in `state`.
pub fn heard(c: &Combat, ac: &Aircraft, earth: &Earth, state: &State, who: &Listener) -> Blasts {
    let Some(guns) = ac.guns() else { return Blasts::default() };
    let speed_of_sound = who.speed_of_sound.max(1.0);
    let moves = who.moves.to_array();
    let place = |p: DVec3| {
        let g = geodesy::from_ecef(p);
        (g.height - (earth.ground)(g.lat, g.lon), earth.altitude(g.lat, g.lon, g.height))
    };
    let muzzle = state.pos + state.att * (guns.muzzles.iter().sum::<DVec3>() / guns.muzzles.len() as f64);
    let ((above, altitude), (ear, _)) = (place(muzzle), place(who.at));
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

    // The rounds that hit, the last first, each heard from where it did.
    let struck = c.events.iter().rev().filter(|e| matches!(e.what, Happened::Hit | Happened::Down { .. }));
    let struck: Vec<_> = struck.take(HITS).map(|e| (e.time, gunfire::hit(guns.round.burst, (who.at - e.pos).to_array(), moves, speed_of_sound))).collect();
    let hit = |i: usize| struck.get(i).copied().unwrap_or_default();

    let down = c.targets.iter().filter_map(|t| t.down.map(|time| (time, t.pos, if t.kind == Kind::Balloon { POPS } else { BURNS })));
    let lost = match c.over {
        Some(Over::Lost { time }) => Some((time, state.pos, BURNS)),
        _ => None,
    };
    let come = |&(time, pos, _): &(f64, DVec3, _)| c.time() >= time + pos.distance(who.at) / speed_of_sound;
    let bursts: Vec<_> = down.chain(lost).filter(come).collect();
    let last = bursts.iter().max_by(|a, b| a.0.total_cmp(&b.0));
    Blasts {
        guns: gunfire::guns(&gun, &place, c.time(), c.fired, &c.recent),
        hits: Hits {
            count: f64::from(c.hits),
            heard: std::array::from_fn(|i| hit(i).0 + hit(i).1.delay),
            peaks: std::array::from_fn(|i| hit(i).1.peak),
            time: hit(0).1.time,
            corner: hit(0).1.corner,
        },
        bursts: bursts.len() as f64,
        burst: last.map_or(Blast::default(), |&(_, pos, (peak, time))| Blast::at(peak, time, pos.distance(who.at))),
    }
}
