//! The enemies of Air Combat, flown by their pilots in the full flight
//! model, over ground made up for the test. No enemy flies into the
//! ground at high airports among mountains, one that is chased turns
//! away, one shot down falls to the ground, and a round repeats to the
//! bit.

use combat::enemy::{self, Mind, Order, Player, Role};
use combat::field::Place;
use combat::{Combat, Flown, Kind};
use glam::DVec3;
use sim::geodesy::{self, Geodetic};
use sim::{Aircraft, DT, Earth, State};

mod common;
use common::{FRAME, aircraft, behind, mountains, pointed};

/// One that follows the ground at 150 m, round and round the field.
fn low(place: &Place, earth: &Earth, time: f64) -> State {
    let at = |time: f64| {
        let turn = time * 120.0 / 2500.0;
        let middle = geodesy::local(geodesy::to_ecef(Geodetic { lat: place.lat, lon: place.lon, height: 0.0 }));
        let g = middle.offset(DVec3::new(2500.0 * turn.cos(), 2500.0 * turn.sin(), 0.0));
        geodesy::to_ecef(Geodetic { height: (earth.ground)(g.lat, g.lon) + 150.0, ..g })
    };
    pointed(at(time), at(time + 0.1), 120.0)
}

/// Half a minute of a player who flies low, then one of a player on the
/// tail of the first enemy, then of the second, and low again.
fn player(c: &Combat, place: &Place, earth: &Earth) -> State {
    match (c.time() / 30.0) as usize {
        n @ 1..=2 => behind(&c.enemies[n - 1], 500.0),
        _ => low(place, earth, c.time()),
    }
}

fn play(ac: &Aircraft, earth: &Earth, place: &Place, seconds: f64, each: &mut dyn FnMut(&Combat, &State)) -> Combat {
    let mut c = combat::begin(ac, earth, place);
    let mut s = player(&c, place, earth);
    for _ in 0..(seconds / DT) as usize / FRAME {
        let next = player(&c, place, earth);
        // It is elsewhere at once: not flown there through an enemy.
        s = if s.pos.distance(next.pos) > 100.0 { next } else { s };
        c = combat::tick(c, ac, earth, Flown { before: &s, after: &next }, false, FRAME);
        s = next;
        each(&c, &s);
    }
    c
}

/// Airports high among mountains: Innsbruck, Queenstown, Lhasa, La Paz,
/// Telluride and Lukla, by their places and about their heights, m, and
/// the height of the mountains round them.
const PLACES: [(f64, f64, f64, f64); 6] = [(47.26, 11.34, 580.0, 1800.0), (-45.02, 168.74, 360.0, 1700.0), (29.30, 90.91, 3570.0, 1500.0), (-16.51, -68.19, 4060.0, 1200.0), (37.95, -107.91, 2770.0, 1500.0), (27.69, 86.73, 2850.0, 2500.0)];

#[test]
fn no_enemy_flies_into_the_ground() {
    let fleet = [aircraft("f4u"), aircraft("t38a"), aircraft("bf109")];
    let rounds: Vec<(usize, usize, f64)> = (0..3).flat_map(|a| (0..PLACES.len()).flat_map(move |p| [0.4, 2.5, 4.6].map(|heading| (a, p, heading)))).collect();
    let ended = laps::parallel::map_singly(&rounds, |_, &(a, p, heading)| {
        let (lat, lon, base, relief) = PLACES[p];
        let ground = mountains(base, relief);
        let earth = Earth { ground: &ground, loads_break: true, ..Earth::SMOOTH };
        let place = Place { lat: lat.to_radians(), lon: lon.to_radians(), heading };
        let (mut least, mut most, mut stalled, mut minds) = (f64::MAX, 0.0f64, 0, [0usize; 3]);
        let mut trail = [Vec::new(), Vec::new()];
        let (mut crashed, mut bent, mut rammed) = (0, 0, None);
        let c = play(&fleet[a], &earth, &place, 120.0, &mut |c, _| {
            // The player here flies through whatever is in its way: what it
            // rams falls, and did not fly into the ground.
            if c.struck {
                rammed.get_or_insert(c.time());
                return;
            }
            crashed = c.enemies.iter().filter(|e| e.state.crashed).count();
            bent = c.enemies.iter().filter(|e| !e.state.damage.is_whole()).count();
            for e in c.enemies.iter().filter(|e| !e.state.crashed) {
                let t = sim::telemetry(&fleet[a], &earth, &e.state);
                least = least.min(t.height);
                most = most.max(e.state.load_factor);
                stalled += usize::from(t.stalled);
                minds[e.mind as usize] += 1;
                if c.steps % 125 < 4 {
                    trail[usize::from(e.target != c.enemies[0].target)].push(format!("{:.1} s, enemy {}: {:?}, {:.0} m up, {:.0} m/s, climbs {:.0}, bank {:.0}, {:.1} g, attached {:.2}, stick {:.2} {:.2} {:.2}, turns {:.2}, slip {:.2}, order {:.2?}", c.time(), e.target, e.mind, t.height, t.tas, t.vertical_speed, t.roll.to_degrees(), e.state.load_factor, t.attached, e.controls.pitch, e.controls.roll, e.controls.yaw, e.state.omega, t.beta, e.order));
                }
            }
        });
        println!("{} at {lat} {lon}, {heading}: least height {least:.0} m, most {most:.1} g, stalled {stalled} of {} frames, minds {minds:?}, {crashed} crashed, {bent} bent, rammed {rammed:?}", fleet[a].name, c.steps as usize / FRAME);
        for (trail, _) in trail.iter().zip(&c.enemies).filter(|(_, e)| e.state.crashed) {
            trail.iter().rev().take(30).rev().for_each(|t| println!("    {t}"));
        }
        (crashed + bent, least, rammed.is_some())
    });
    assert!(ended.iter().filter(|e| e.2).count() <= 3, "{ended:?}");
    assert!(ended.iter().all(|&(lost, least, _)| lost == 0 && least > 25.0), "{ended:?}");
}

/// A player settles 500 m behind an enemy, its guns on it: within five
/// seconds the enemy has turned hard, and goes on doing so.
#[test]
fn a_chased_enemy_evades() {
    let (ac, earth) = (aircraft("f4u"), Earth { loads_break: true, ..Earth::SMOOTH });
    let place = Place { lat: 0.65, lon: -2.13, heading: 1.0 };
    let mut c = combat::begin(&ac, &earth, &place);
    c.enemies[0].skill = 0.6;
    let up = c.enemies[0].state.pos * 1.002;
    let away = pointed(up, up + c.enemies[0].state.vel, 100.0);
    let fly = |c: Combat, s: &State| combat::tick(c, &ac, &earth, Flown { before: s, after: s }, false, FRAME);
    for _ in 0..120 {
        c = fly(c, &away);
    }
    assert_eq!(c.enemies[0].mind, Mind::Patrol);
    let from = c.enemies[0].state.vel.normalize();
    // Straight on from where it was: the tail it must shake off.
    let mut chaser = behind(&c.enemies[0], 500.0);
    let (mut most, mut evades, mut turned) = (0.0f64, 0, 0.0f64);
    for _ in 0..300 {
        c = fly(c, &chaser);
        let at = c.enemies[0].state.pos;
        chaser = pointed(chaser.pos + chaser.vel * (FRAME as f64 * DT), at, chaser.vel.length());
        most = most.max(c.enemies[0].state.load_factor);
        evades += usize::from(c.enemies[0].mind == Mind::Evade);
        turned = turned.max(from.angle_between(c.enemies[0].state.vel).to_degrees());
    }
    println!("evades for {evades} of 300 frames, {most:.1} g, turned {turned:.0} degrees");
    assert!(evades > 220 && most > 3.5 && turned > 40.0);
}

/// An enemy 500 m behind a player: who flies on is lost, but some seconds
/// after the first hit, and who breaks away at that mostly is not.
#[test]
fn who_breaks_away_lives() {
    let ac = aircraft("f4u");
    let games: Vec<_> = (0..12).flat_map(|n| [(n, false), (n, true)]).collect();
    let ended = laps::parallel::map_singly(&games, |_, &(n, breaks)| {
        let earth = Earth { loads_break: true, ..Earth::SMOOTH };
        let place = Place { lat: 0.65 + 0.001 * f64::from(n), lon: -2.13, heading: 0.5 * f64::from(n) };
        let mut c = combat::begin(&ac, &earth, &place);
        let start = combat::field::start(&ac, &earth, &place);
        let mut player = enemy::start(&ac, 0, start.at, start.heading, start.speed, c.enemies[0].post, 1.0);
        // The one enemy of this round.
        let other = c.enemies[1].target;
        (c.targets[other].down, c.targets[other].gone) = (Some(0.0), true);
        let tail = geodesy::from_ecef(player.state.pos - player.state.vel.normalize() * 500.0);
        c.enemies[0] = enemy::start(&ac, c.enemies[0].target, tail, start.heading, start.speed, c.enemies[0].post, 0.6);
        c.enemies[0].mind = Mind::Attack;
        let straight = Role::Told { order: Order { way: player.state.vel.normalize(), pull: 2.0, speed: start.speed }, fires: false };
        let (mut first, mut worst) = (None, 0.0f64);
        while c.time() < 60.0 && c.over.is_none() {
            let before = player.state;
            let foe = c.targets[c.enemies[0].target];
            let warned = breaks && first.is_some_and(|t| c.time() - t > 0.5);
            player.role = if warned { Role::Fight } else { straight };
            (player.threatened, player.since) = if warned { (Some(c.time()), Some(c.time() - 10.0)) } else { (None, None) };
            for i in 0..FRAME as u64 {
                let sees = Player { pos: foe.pos, vel: foe.vel, acc: foe.acc, att: foe.att, flies: true, game: false, hunted: false, utc: None, air: None, light: combat::look::Light::default() };
                player = player.advance(&ac, &earth, &sees, &[], c.place, c.steps + i);
            }
            let hurt = c.hurt;
            c = combat::tick(c, &ac, &earth, Flown { before: &before, after: &player.state }, false, FRAME);
            (c, player.state) = combat::suffered(c, &ac, &player.state);
            first = first.or((c.taken > 0).then(|| c.time()));
            worst = worst.max(c.hurt - hurt);
        }
        let lasts = c.time() - first.unwrap_or(c.time());
        println!("place {n}, breaks {breaks}: {:?}, hurt {:.2}, {} hits in {lasts:.1} s, at most {worst:.2} at once", c.over, c.hurt, c.taken);
        (breaks, c.hurt >= 1.0, lasts)
    });
    let shot = |breaks: bool| ended.iter().filter(|e| e.0 == breaks && e.1).count();
    println!("shot down: {} of 12 who fly on, {} of 12 who break", shot(false), shot(true));
    assert!(ended.iter().all(|e| !e.1 || e.2 > 3.0));
    assert!(shot(false) >= 10 && shot(true) <= 6);
}

/// A player comes at an enemy head on, holds its nose on it, and does not
/// turn off: the enemy does, in time, whatever its skill and its aircraft.
#[test]
fn an_enemy_turns_off_before_it_is_rammed() {
    let fleet = [aircraft("f4u"), aircraft("t38a"), aircraft("bf109")];
    let games: Vec<_> = (0..3).flat_map(|a| [0.0, 0.3, 0.6, 1.0].into_iter().flat_map(move |skill| (0..8).map(move |n| (a, skill, n)))).collect();
    let ended = laps::parallel::map_singly(&games, |_, &(a, skill, n)| {
        let (ac, earth) = (&fleet[a], Earth { loads_break: true, ..Earth::SMOOTH });
        let place = Place { lat: 0.65 + 0.001 * f64::from(n), lon: -2.13, heading: 0.8 * f64::from(n) };
        let mut c = combat::begin(ac, &earth, &place);
        let start = combat::field::start(ac, &earth, &place);
        let speed = start.speed;
        c.enemies.truncate(1);
        c.enemies[0] = enemy::start(ac, c.enemies[0].target, start.at, start.heading, speed, c.enemies[0].post, skill);
        c.enemies[0].mind = Mind::Attack;
        let own = c.enemies[0].target;
        c.targets.iter_mut().enumerate().filter(|(i, _)| *i != own).for_each(|(_, t)| (t.down, t.gone) = (Some(0.0), true));
        let foe = c.enemies[0].state;
        (c.targets[own].pos, c.targets[own].vel, c.targets[own].att) = (foe.pos, foe.vel, foe.att);
        // From ahead, and up to 200 m to one side.
        let side = foe.att * DVec3::Y * (f64::from(n) - 3.5) * 57.0;
        let from = foe.pos + foe.vel.normalize() * 1500.0 + side;
        let mut s = pointed(from, foe.pos, speed);
        let mut nearest = f64::INFINITY;
        while c.time() < 12.0 && c.over.is_none() {
            let foe = c.enemies[0].state;
            let to = foe.pos - s.pos;
            nearest = nearest.min(to.length());
            // Its nose goes to the enemy by no more than 3 g.
            let ahead = s.vel.normalize();
            let turn = ahead.angle_between(to).min(3.0 * 9.81 / speed * FRAME as f64 * DT);
            let on = if to.dot(ahead) > 0.0 { glam::DQuat::from_axis_angle(ahead.cross(to).normalize_or(DVec3::Z), turn) * ahead } else { ahead };
            let pos = s.pos + on * speed * (FRAME as f64 * DT);
            let next = pointed(pos, pos + on, speed);
            c = combat::tick(c, ac, &earth, Flown { before: &s, after: &next }, false, FRAME);
            s = next;
        }
        println!("{}, skill {skill}, {n}: {nearest:.0} m, rammed {}", ac.name, c.struck && c.hurt < 1.0);
        (c.struck && c.hurt < 1.0, nearest)
    });
    let rammed = ended.iter().filter(|e| e.0).count();
    println!("rammed: {rammed} of {}", ended.len());
    assert!(rammed == 0 && ended.iter().all(|e| e.1 > 20.0));
}

/// A player flies on straight and level by an enemy for five minutes: a
/// good one shoots it down, a beginner hits it now and then and
/// seldom shoots it down, and in peace it is not shot at.
#[test]
fn who_flies_straight_is_shot_down() {
    let fleet = [(aircraft("f4u"), 110.0), (aircraft("t38a"), 200.0), (aircraft("bf109"), 110.0)];
    let games: Vec<(f64, f64, bool)> = [1.0, 2.0, 3.0, 4.0].into_iter().flat_map(|heading| [(heading, 0.0, false), (heading, 0.6, false)]).chain([(1.0, 1.0, true)]).collect();
    let games: Vec<_> = games.iter().flat_map(|&g| [(0, g), (1, g), (2, g)]).collect();
    let ended = laps::parallel::map_singly(&games, |_, &(a, (heading, skill, peace))| {
        let (ac, speed) = (&fleet[a].0, fleet[a].1);
        let earth = Earth { loads_break: true, ..Earth::SMOOTH };
        let place = Place { lat: 0.65, lon: -2.13, heading };
        let mut c = Combat { peace, ..combat::begin(ac, &earth, &place) };
        c.enemies.iter_mut().for_each(|e| e.skill = skill);
        let start = combat::field::start(ac, &earth, &place);
        let mut s = State::at(start.at, start.heading, speed).airborne(ac, &sim::Controls::default());
        while c.time() < 300.0 && combat::fights(ac, &s) && !s.crashed {
            // Straight on over the round earth.
            let on = geodesy::from_ecef(s.pos + s.vel * (FRAME as f64 * DT));
            let pos = geodesy::to_ecef(Geodetic { height: start.at.height, ..on });
            let next = State { damage: s.damage, ..pointed(pos, pos + (pos - s.pos), speed) };
            c = combat::tick(c, ac, &earth, Flown { before: &s, after: &next }, false, FRAME);
            (c, s) = combat::suffered(c, ac, &next);
        }
        println!("{}, skill {skill}: {} hits by {:.0} s, fights {}", ac.name, c.taken, c.time(), !s.crashed);
        (peace, skill, c.taken, combat::fights(ac, &s) && !s.crashed)
    });
    assert!(ended.iter().all(|&(peace, _, taken, _)| !peace || taken == 0), "{ended:?}");
    // The one gun of a Talon can take longer.
    let good = ended.iter().filter(|e| e.1 == 0.6 && e.3).count();
    assert!(good <= 1, "{good} of 12 good ones do not shoot it down: {ended:?}");
    let lost = ended.iter().filter(|e| !e.0 && e.1 == 0.0 && !e.3).count();
    assert!(lost <= 2, "beginners shoot down {lost} of 12");
    let beginners: u32 = ended.iter().filter(|e| !e.0 && e.1 == 0.0).map(|e| e.2).sum();
    assert!(beginners > 40, "{beginners} hits by beginners");
}

/// Shot down, it falls by the same flight model until it is in the
/// ground, and is worth its points once.
#[test]
fn an_enemy_shot_down_falls_to_the_ground() {
    let (ac, earth) = (aircraft("f4u"), Earth { loads_break: true, ..Earth::SMOOTH });
    let place = Place { lat: 0.65, lon: -2.13, heading: 1.0 };
    let mut c = combat::begin(&ac, &earth, &place);
    let i = c.enemies[0].target;
    assert_eq!(c.targets[i].kind, Kind::Enemy);
    // From straight behind, at the range the guns meet at.
    let mut s = behind(&c.enemies[0], 250.0);
    let mut held = 0;
    while c.targets[i].up() {
        let next = behind(&c.enemies[0], 250.0);
        c = combat::tick(c, &ac, &earth, Flown { before: &s, after: &next }, true, FRAME);
        s = next;
        held += 1;
        assert!(held < 60 * 20, "{} hits, damage {}", c.hits, c.targets[i].damage);
    }
    let shot = c.time();
    println!("down after {shot:.1} s, {} fired, {} hit", c.fired, c.hits);
    assert_eq!(c.score, 1000);
    let up = c.targets[i].pos * 1.002;
    let far = pointed(up, up + c.targets[i].vel, 100.0);
    while !c.targets[i].gone && c.time() < shot + 90.0 {
        c = combat::tick(c, &ac, &earth, Flown { before: &far, after: &far }, false, FRAME);
    }
    println!("on the ground {:.1} s later", c.time() - shot);
    assert!(c.targets[i].gone && c.enemies[0].state.crashed && c.score == 1000);
    // The wreck slides on, and lies still.
    let at = c.enemies[0].state.pos;
    while c.enemies[0].state.vel != DVec3::ZERO && c.time() < shot + 150.0 {
        c = combat::tick(c, &ac, &earth, Flown { before: &far, after: &far }, false, FRAME);
    }
    let wreck = c.enemies[0].state;
    println!("still after {:.0} m, {:.1} s after it was shot down", wreck.pos.distance(at), c.time() - shot);
    assert!(wreck.vel == DVec3::ZERO && wreck.pos.distance(at) < 1000.0);
}

/// The same round again to the bit, and from a copy taken on the way.
#[test]
fn a_round_with_enemies_repeats() {
    let ac = aircraft("f4u");
    let ground = mountains(300.0, 900.0);
    let earth = Earth { ground: &ground, loads_break: true, ..Earth::SMOOTH };
    let place = Place { lat: 0.65, lon: -2.13, heading: 1.0 };
    let one = play(&ac, &earth, &place, 45.0, &mut |_, _| {});
    let mut kept = None;
    let two = play(&ac, &earth, &place, 45.0, &mut |c, s| {
        if c.time() >= 20.0 && kept.is_none() {
            kept = Some((serde_json::to_string(c).unwrap(), *s));
        }
    });
    assert_eq!(one, two);
    let (json, mut s) = kept.unwrap();
    let mut c: Combat = serde_json::from_str(&json).unwrap();
    while c.steps < one.steps {
        let next = player(&c, &place, &earth);
        s = if s.pos.distance(next.pos) > 100.0 { next } else { s };
        c = combat::tick(c, &ac, &earth, Flown { before: &s, after: &next }, false, FRAME);
        s = next;
    }
    assert_eq!(c, one);
}

/// A ridge, a cloud, or hard rain between an enemy and the player: it is not
/// seen, nor gone after, nor shot at; without them it is.
#[test]
fn an_enemy_does_not_see_through_what_hides_the_player() {
    use clouds::{Clouds, Kind as Sort, Layer, Marine, marine::MarineMap};
    use combat::look::{self, Light};
    use sim::solid::{HARD, Shape, Solid};
    use std::sync::Arc;
    clouds::tables::install(&std::fs::read(std::env::var("CLOUD_NOISE").unwrap()).unwrap()).unwrap();
    let ac = aircraft("f4u");
    let place = Place { lat: 0.65, lon: -2.13, heading: 0.0 };
    // North of the player a wall from west to east, 1500 m high.
    let ridge = |lat: f64, _: f64| if (lat - 0.65) * 6.37e6 > 2700.0 && (lat - 0.65) * 6.37e6 < 3300.0 { 1500.0 } else { 0.0 };
    let deck = Layer { kind: Sort::Stratus, oktas: 8, base: 700.0, top: 1100.0 };
    let overcast = sim::atmosphere::Weather { clouds: Clouds { layers: [Some(deck), None, None, None], ..Clouds::CLEAR }, ..Earth::SMOOTH.weather };
    let at = |north: f64, height: f64| geodesy::to_ecef(Geodetic { lat: 0.65 + north / 6.37e6, lon: -2.13, height });
    let looks = |earth: &Earth, high: f64, light: Light, trigger: bool| {
        let mut c = combat::begin(&ac, earth, &place);
        (c.utc, c.light) = (Some(1.7e9), light);
        // It comes at the player from 4 km off, and the player at it.
        let (from, to) = (at(4000.0, high), at(0.0, 400.0));
        c.enemies.truncate(1);
        c.enemies[0].state = State { ..pointed(from, to, 120.0) };
        let s = pointed(to, from, 100.0);
        let sees = |c: &Combat, from, to| look::sees(earth, c.utc, &c.light, from, &look::Sought { pos: to, area: 0.5 * ac.wing_area, lit: c.light.lit });
        let seen = sees(&c, from, to);
        for _ in 0..30 {
            c = combat::tick(c, &ac, earth, Flown { before: &s, after: &s }, trigger, FRAME);
        }
        assert_eq!(seen, sees(&c, to, from));
        (seen, c.enemies[0].mind == Mind::Attack)
    };
    let day = Light::default();
    let looks_by_day = |earth: &Earth, high: f64| looks(earth, high, day, false);
    let hills = Earth { ground: &ridge, ..Earth::SMOOTH };
    let cloudy = Earth { weather: overcast, ..Earth::SMOOTH };
    assert_eq!(looks_by_day(&Earth::SMOOTH, 1300.0), (true, true));
    assert_eq!(looks_by_day(&hills, 1300.0), (false, false));
    assert_eq!(looks_by_day(&cloudy, 1300.0), (false, false));
    // Under the deck, both; but not in the hard rain of a deep one.
    assert_eq!(looks_by_day(&cloudy, 600.0), (true, true));
    let deep = Layer { top: 9000.0, ..deck };
    let rainy = sim::atmosphere::Weather { clouds: Clouds { layers: [Some(deep), None, None, None], ..Clouds::CLEAR }, ..Earth::SMOOTH.weather };
    assert_eq!(looks_by_day(&Earth { weather: rainy, ..Earth::SMOOTH }, 600.0), (false, false));

    // The marine layer over the sea, from 200 m to 700 m, with the player in
    // it, and over a land that it does not reach.
    let sea = |spill: f32| {
        let frame = geodesy::ned_frame(0.65, -2.13);
        MarineMap { origin: at(0.0, 0.0), east: frame * DVec3::Y, north: frame * DVec3::X, size: 8, spacing: 4000.0, points: vec![[spill, 0.0, 0.0]; 64] }
    };
    let coast = sim::atmosphere::Weather { clouds: Clouds { marine: Some(Marine { inversion: 700.0, thickness: 500.0 }), ..Clouds::CLEAR }, ..Earth::SMOOTH.weather };
    let (over_sea, over_land) = (sea(0.0), sea(1e6));
    let marine = |map| Earth { weather: coast, marine: Some(map), ..Earth::SMOOTH };
    assert_eq!(looks_by_day(&marine(&over_sea), 1300.0), (false, false));
    assert_eq!(looks_by_day(&marine(&over_land), 1300.0), (true, true));

    // A tower before the player, and one beside the line. A mast hides nothing.
    let tower = |east: f64, half: f64| {
        let foot = geodesy::local(at(300.0, 0.0));
        let corner = |n: usize| (foot.frame * DVec3::new([-20.0, 20.0][n & 1], east + [-half, half][n >> 1 & 1], [0.0, -900.0][n >> 2])).as_vec3();
        let sides = [0, 1, 3, 0, 3, 2, 4, 7, 5, 4, 6, 7, 0, 5, 1, 0, 4, 5, 2, 3, 7, 2, 7, 6, 0, 2, 6, 0, 6, 4, 1, 7, 3, 1, 5, 7];
        vec![Arc::new(Solid::new(at(300.0, 0.0), Shape::new((0..8).map(corner).collect(), &sides), Vec::new(), HARD).unwrap())]
    };
    let (before, beside) = (tower(0.0, 30.0), tower(80.0, 30.0));
    let city = |stands| Earth { stands, ..Earth::SMOOTH };
    assert_eq!(looks_by_day(&city(&before), 1300.0), (false, false));
    assert_eq!(looks_by_day(&city(&beside), 1300.0), (true, true));

    // At night, but for a light or the guns.
    let night = Light { sky: 1.6e-4, sun: -0.7, lit: false };
    assert_eq!(looks(&Earth::SMOOTH, 1300.0, night, false), (false, false));
    assert_eq!(looks(&Earth::SMOOTH, 1300.0, Light { lit: true, ..night }, false), (true, true));
    assert_eq!(looks(&Earth::SMOOTH, 1300.0, night, true), (false, true));
}

/// A round saved before enemies tired and settled resumes.
#[test]
fn an_enemy_of_an_older_build_resumes() {
    let ac = aircraft("f4u");
    let c = combat::begin(&ac, &Earth::SMOOTH, &Place { lat: 0.65, lon: -2.13, heading: 1.0 });
    let mut saved = serde_json::to_value(&c).unwrap();
    for e in saved["enemies"].as_array_mut().unwrap() {
        ["tired", "rests", "settled"].iter().for_each(|field| assert!(e.as_object_mut().unwrap().remove(*field).is_some(), "{field}"));
    }
    assert_eq!(serde_json::from_value::<Combat>(saved).unwrap().enemies, c.enemies);
}
