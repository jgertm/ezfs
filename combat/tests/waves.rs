//! The waves of enemies in Air Combat: each comes once the one before is
//! down, and a good player gets some way through them.

use combat::enemy::{Mind, Seen};
use combat::field::{Place, WAVES};
use combat::{Combat, Flown};
use sim::{Aircraft, DT, Earth, State};

mod common;
use common::{FRAME, aircraft, behind, mountains};

/// With all enemies of a wave down the next one comes, from far off, more
/// of them and better, and the aircraft is whole again; the round is
/// cleared with the last.
#[test]
fn wave_follows_wave() {
    let ac = aircraft("f4u");
    let ground = mountains(2770.0, 1500.0);
    let earth = Earth { ground: &ground, loads_break: true, ..Earth::SMOOTH };
    let place = Place { lat: 37.95f64.to_radians(), lon: -107.91f64.to_radians(), heading: 1.0 };
    let mut c = combat::begin(&ac, &earth, &place);
    let start = combat::field::start(&ac, &earth, &place);
    let s = State::at(start.at, start.heading, start.speed);
    let still = |c: Combat| combat::tick(c, &ac, &earth, Flown { before: &s, after: &s }, false, FRAME);
    let mut first = 0;
    for (n, wave) in WAVES.iter().enumerate() {
        let come: Vec<_> = c.enemies.iter().filter(|e| c.targets[e.target].up()).copied().collect();
        println!("wave {}: skills {:.2?}, {:.0?} m off", n + 1, come.iter().map(|e| e.skill).collect::<Vec<_>>(), come.iter().map(|e| e.state.pos.distance(s.pos)).collect::<Vec<_>>());
        assert_eq!((c.wave, come.len()), (n, wave.enemies));
        assert!(come.iter().all(|e| (wave.skill[0]..=wave.skill[1]).contains(&e.skill) && (n == 0 || e.state.pos.distance(s.pos) > 4500.0)));
        assert!(come.iter().all(|e| sim::telemetry(&ac, &earth, &e.state).height > 400.0));
        assert!(c.over.is_none());
        let up: Vec<usize> = (first..c.targets.len()).filter(|&i| c.targets[i].up()).collect();
        first = c.targets.len();
        if n + 1 == WAVES.len() {
            break;
        }
        up.iter().for_each(|&i| c.targets[i].down = Some(c.time()));
        c.hurt = 0.7;
        let since = c.time();
        while c.wave == n {
            c = still(c);
            assert!(c.time() - since < 10.0 && c.over.is_none());
        }
        assert!(c.mended && c.hurt == 0.0);
        let worn = State { damage: sim::damage::Damage { fire: [1.0; sim::damage::PARTS], ..s.damage }, used: [50.0; sim::fuel::MAX_TANKS], ..s };
        let ready = combat::suffered(&c, &ac, &worn);
        assert!(ready.damage.is_whole() && ready.used == s.used, "whole, and with full tanks");
        c = still(c);
        assert!(!c.mended);
    }
    // The last one, by the guns.
    let last = c.enemies.last().unwrap().target;
    (0..last).for_each(|i| c.targets[i].down = Some(c.time()));
    let mut s = behind(c.enemies.last().unwrap(), 250.0);
    while c.over.is_none() {
        let next = behind(c.enemies.last().unwrap(), 250.0);
        c = combat::tick(c, &ac, &earth, Flown { before: &s, after: &next }, true, FRAME);
        s = next;
        assert!(c.time() < 90.0);
    }
    assert!(matches!(c.over, Some(combat::Over::Cleared { .. })), "{:?}", c.over);
}

/// A pilot of the enemies' own kind in the player's place, at one enemy
/// after the other. It fires by the sight whenever that is on the enemy,
/// and not in bursts as they do. When each enemy went down, and the round.
fn duels(ac: &Aircraft, heading: f64, skill: f64, seconds: f64) -> (Vec<f64>, Combat, f64) {
    let earth = Earth { loads_break: true, ..Earth::SMOOTH };
    let place = Place { lat: 0.65, lon: -2.13, heading };
    let mut c = combat::begin(ac, &earth, &place);
    let start = combat::field::start(ac, &earth, &place);
    let mut pilot = combat::enemy::start(ac, 0, start.at, start.heading, start.speed, c.enemies[0].post, skill);
    let mut downs = Vec::new();
    let mut shot_at = 0.0;
    while c.time() < seconds && c.over.is_none() {
        let before = pilot.state;
        let far = |t: &combat::Target| t.pos.distance(before.pos);
        let up = |c: &Combat| c.enemies.iter().filter(|e| c.targets[e.target].up()).count();
        let near = c.enemies.iter().map(|e| c.targets[e.target]).filter(|t| t.up()).min_by(|a, b| far(a).total_cmp(&far(b)));
        for i in 0..FRAME as u64 {
            // Between the waves, straight on.
            let t = near.unwrap_or(combat::Target { pos: before.pos + before.vel * 60.0, vel: before.vel, ..c.targets[0] });
            let prey = combat::enemy::Player { pos: t.pos + t.vel * (i as f64 * DT), vel: t.vel, acc: t.acc, att: t.att, flies: true, game: near.is_some(), hunted: false, utc: None, air: None, light: combat::look::Light::default() };
            // Clear of all but the one it is after, as an enemy keeps.
            let others = c.targets.iter().filter(|o| !o.gone && o.pos != t.pos && far(o) < 2000.0);
            let hazards: Vec<_> = if pilot.thinks(c.steps + i) { others.map(|o| combat::enemy::Hazard { pos: o.pos, vel: o.vel, radius: o.kind.half(ac).max_element() + 25.0, look: 5.0 }).collect() } else { Vec::new() };
            // The radar and the markers always tell a player where they are.
            if near.is_some() && pilot.mind == Mind::Patrol {
                pilot.mind = Mind::Attack;
            }
            pilot.saw = near.map(|_| Seen { time: c.time(), pos: prey.pos, vel: prey.vel });
            pilot = pilot.advance(ac, &earth, &prey, &hazards, c.place, c.steps + i);
        }
        let from = pilot.state.pos;
        let fires = near.filter(|t| far(t) < 800.0).is_some_and(|t| {
            let sight = combat::sight::lead(ac.guns().unwrap(), &earth, &pilot.state, |time| t.after(time)).at;
            (sight - from).angle_between(t.pos - from) < 5.0 / far(&t) + 0.003
        });
        let were = up(&c);
        c = combat::tick(c, ac, &earth, Flown { before: &before, after: &pilot.state }, fires, FRAME);
        shot_at += c.enemies.iter().filter(|e| e.fires && c.targets[e.target].up()).count() as f64 * FRAME as f64 * DT;
        pilot.state = combat::suffered(&c, ac, &pilot.state);
        downs.extend((up(&c) < were).then(|| c.time()));
        // The balloons are not what this is about.
        if c.wave + 1 == c.waves() && up(&c) == 0 {
            break;
        }
    }
    println!("{}, skill {skill}, heading {heading:.1}: down at {downs:.0?}, wave {}, {:?} at {:.0} s, {} fired, {} hit, {} taken, enemies fire {shot_at:.1} s", ac.name, c.wave + 1, c.over, c.time(), c.fired, c.hits, c.taken);
    (downs, c, shot_at)
}

/// A good pilot gets some way through the waves, and the later ones
/// stretch it. A duel is not a long one, and not in the Talon either, which
/// turns wide and has one gun; nor for a pilot who is not that good.
#[test]
fn waves_stretch_a_good_player() {
    let fleet = [aircraft("f4u"), aircraft("t38a")];
    let corsairs = (0..6).map(|n| (0, 0.5 + f64::from(n), 1.0, 720.0));
    let talons = [1.0, 0.6].into_iter().flat_map(|skill| (0..12).map(move |n| (1, 0.2 + 0.52 * f64::from(n), skill, 400.0)));
    let games: Vec<_> = corsairs.chain(talons).collect();
    let ended = laps::parallel::map_singly(&games, |_, &(a, heading, skill, seconds)| duels(&fleet[a], heading, skill, seconds));
    let (corsairs, talons) = ended.split_at(6);
    let won = |least: usize| corsairs.iter().filter(|(_, c, _)| c.wave >= least).count();
    println!("Corsairs: {} won a wave, {} two, {} four", won(1), won(2), won(4));
    let each = |games: &[(Vec<f64>, Combat, f64)]| {
        let (time, downs) = games.iter().fold((0.0, 0), |(time, n), (downs, c, _)| (time + c.time(), n + downs.len()));
        time / f64::from(downs as u32)
    };
    let (good, fair) = (each(&talons[..12]), each(&talons[12..]));
    println!("Talons: an enemy each {good:.0} s, and {fair:.0} s for a fair pilot");
    let cleared = corsairs.iter().filter(|(_, c, _)| c.wave + 1 == c.waves() && c.enemies.iter().all(|e| !c.targets[e.target].up())).count();
    assert!(won(1) >= 5 && won(2) >= 3 && cleared < 6);
    assert!(good < 150.0 && fair < 200.0);
    // The enemies shoot at who fights them, not only at who flies straight.
    let under_fire = |games: &[(Vec<f64>, Combat, f64)]| games.iter().filter(|(.., shot_at)| *shot_at > 0.0).count();
    println!("Shot at: {} of 6 Corsairs, {} of 24 Talons", under_fire(corsairs), under_fire(talons));
    assert!(under_fire(corsairs) == 6 && under_fire(talons) >= 12);
}
