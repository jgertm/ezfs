//! The waves of enemies in Air Combat: each comes once the one before is
//! down, and a good player gets some way through them.

use combat::enemy::{Mind, Seen};
use combat::field::{Place, WAVES};
use combat::{Combat, Flown};
use sim::{Aircraft, DT, Earth, State};

mod common;
use common::{FRAME, aircraft, behind, mountains};

/// With all enemies of a wave down the next one comes, from far off, more
/// of them and better, the aircraft heals; the round is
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
        assert!(c.mended);
        // All that is broken begins to heal, and the tanks are full.
        let broken = sim::damage::Damage { worn: [0.5; sim::damage::PARTS], fire: [1.0; sim::damage::PARTS] };
        let mut ready;
        (c, ready) = combat::suffered(c, &ac, &State { damage: broken, used: [50.0; sim::fuel::MAX_TANKS], ..s });
        assert!(ready.used == s.used && !ready.damage.is_whole());
        while !ready.damage.is_whole() || c.hurt > 0.0 {
            c = still(c);
            (c, ready) = combat::suffered(c, &ac, &ready);
            assert!(!c.mended && c.time() - since < 30.0, "{:?}", ready.damage);
        }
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

/// A pilot in the player's place, of the enemies' own kind: how good it is,
/// how old, s, what its sight says of the target is, and whom it breaks
/// away from.
#[derive(Clone, Copy)]
struct Hand {
    skill: f64,
    late: f64,
    breaks: Breaks,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Breaks {
    /// From nobody: it stays after one until that is down, and never looks
    /// behind.
    Never,
    /// From the nearest, which it is after, once that aims at it.
    Target,
    /// As the first, but from whoever shoots at it from behind: it turns on
    /// that one.
    Warned,
}

/// How long a player takes to break after the first shots, s, and for how
/// long it then keeps to the one that shot.
const REACTS: f64 = 0.5;
const KEEPS_TO: f64 = 8.0;

/// How a round went: when each enemy went down, how long none was within
/// `REACH` of the pilot, and how long they fired, s; and the round.
struct Went {
    downs: Vec<f64>,
    alone: f64,
    shot_at: f64,
    round: Combat,
}

/// How near an enemy is for the pilot to have something to do, m.
const REACH: f64 = 2500.0;

/// A round of a pilot at one enemy after the other. It fires by the sight
/// whenever that is on the enemy, and not in bursts as they do.
fn duels(ac: &Aircraft, heading: f64, hand: Hand, seconds: f64) -> Went {
    round(ac, Place { lat: 0.65, lon: -2.13, heading }, hand, seconds)
}

/// As `duels`, at any place. A field is told from others by its heading to
/// 10 degrees only (`field::seed`), and by its position.
fn round(ac: &Aircraft, place: Place, hand: Hand, seconds: f64) -> Went {
    let earth = Earth { loads_break: true, ..Earth::SMOOTH };
    let mut c = combat::begin(ac, &earth, &place);
    let start = combat::field::start(ac, &earth, &place);
    let mut pilot = combat::enemy::start(ac, 0, start.at, start.heading, start.speed, c.enemies[0].post, hand.skill);
    let (mut downs, mut alone, mut shot_at) = (Vec::new(), 0.0, 0.0);
    let mut seen: Vec<combat::Target> = Vec::new();
    // Whom it is after; and who shot at it from behind, and when.
    let mut after: Option<usize> = None;
    let mut warned: Option<(usize, f64)> = None;
    while c.time() < seconds && c.over.is_none() {
        let before = pilot.state;
        let far = |t: &combat::Target| t.pos.distance(before.pos);
        let up = |c: &Combat| c.enemies.iter().filter(|e| c.targets[e.target].up()).count();
        let near = c.enemies.iter().filter(|e| c.targets[e.target].up()).min_by(|a, b| far(&c.targets[a.target]).total_cmp(&far(&c.targets[b.target]))).map(|e| (e.target, c.targets[e.target]));
        warned = warned.filter(|&(i, since)| c.targets[i].up() && c.time() - since < KEEPS_TO);
        if hand.breaks == Breaks::Warned && warned.is_none() {
            warned = c.enemies.iter().find(|e| e.fires && c.targets[e.target].up() && (e.state.pos - before.pos).dot(before.vel) < 0.0).map(|e| (e.target, c.time()));
        }
        let breaks = warned.filter(|w| c.time() - w.1 >= REACTS).map(|w| (w.0, c.targets[w.0]));
        after = after.filter(|&i| hand.breaks != Breaks::Target && c.targets[i].up()).or(near.map(|n| n.0));
        let near = breaks.or(after.map(|i| (i, c.targets[i])));
        alone += if near.is_none_or(|(_, t)| far(&t) > REACH) { FRAME as f64 * DT } else { 0.0 };
        for i in 0..FRAME as u64 {
            // Between the waves, straight on.
            let t = near.map_or(combat::Target { pos: before.pos + before.vel * 60.0, vel: before.vel, ..c.targets[0] }, |(_, t)| t);
            let prey = combat::enemy::Player { pos: t.pos + t.vel * (i as f64 * DT), vel: t.vel, acc: t.acc, att: t.att, flies: true, game: near.is_some(), hunted: false, utc: None, air: None, light: combat::look::Light::default() };
            // Clear of all but the one it is after, as an enemy keeps.
            let others = c.targets.iter().filter(|o| !o.gone && o.pos != t.pos && far(o) < 2000.0);
            let hazards: Vec<_> = if pilot.thinks(c.steps + i) { others.map(|o| combat::enemy::Hazard { pos: o.pos, vel: o.vel, radius: o.kind.half(ac).max_element() + 25.0, look: 5.0 }).collect() } else { Vec::new() };
            // The radar and the markers always tell a player where they are.
            if near.is_some() && pilot.mind == Mind::Patrol {
                pilot.mind = Mind::Attack;
            }
            pilot.saw = near.map(|_| Seen { time: c.time(), pos: prey.pos, vel: prey.vel });
            // A player does not tire, and aims as it does.
            (pilot.tired, pilot.settled) = (0.0, 0.0);
            match hand.breaks {
                Breaks::Never => (pilot.threatened, pilot.since) = (None, None),
                Breaks::Warned if breaks.is_some() => (pilot.threatened, pilot.since) = (Some(c.time()), Some(c.time() - 10.0)),
                _ => {}
            }
            pilot = pilot.advance(ac, &earth, &prey, &hazards, c.place, c.steps + i);
        }
        let from = pilot.state.pos;
        // The sight leads by how the target flew `late` s ago.
        let back = (hand.late / (FRAME as f64 * DT)) as usize;
        seen = if near.is_some_and(|(_, t)| seen.last().is_none_or(|s| s.pos.distance(t.pos) > 100.0)) { Vec::new() } else { seen };
        seen.extend(near.map(|(_, t)| t));
        let fires = near.filter(|(_, t)| far(t) < 800.0).is_some_and(|(_, t)| {
            let was = seen[seen.len().saturating_sub(back + 1)];
            let sight = combat::sight::lead(ac.guns().unwrap(), &earth, &pilot.state, |time| t.pos + was.vel * time + was.acc * (0.5 * time * time)).at;
            (sight - from).angle_between(t.pos - from) < 5.0 / far(&t) + 0.003
        });
        let were = up(&c);
        c = combat::tick(c, ac, &earth, Flown { before: &before, after: &pilot.state }, fires, FRAME);
        shot_at += c.enemies.iter().filter(|e| e.fires && c.targets[e.target].up()).count() as f64 * FRAME as f64 * DT;
        (c, pilot.state) = combat::suffered(c, ac, &pilot.state);
        downs.extend((up(&c) < were).then(|| c.time()));
        // The balloons are not what this is about.
        if c.wave + 1 == c.waves() && up(&c) == 0 {
            break;
        }
    }
    println!("{}, skill {}, {:.1} s late, place {:.3} heading {:.1}: down at {downs:.0?}, wave {}, {:?} at {:.0} s, hurt {:.2}, {} fired, {} hit, {} taken, enemies fire {shot_at:.1} s, alone {alone:.0} s", ac.name, hand.skill, hand.late, place.lat, place.heading, c.wave + 1, c.over, c.time(), c.hurt, c.fired, c.hits, c.taken);
    Went { downs, alone, shot_at, round: c }
}

/// The balance of the game, as a table of pilots, for who changes its
/// numbers: `--test_arg=--ignored --test_arg=--nocapture`. It takes five
/// minutes, or with `--runs_per_test=10` one, a pilot in each run.
/// The `n`th of many places, no two with the same field.
fn place(n: u32) -> Place {
    Place { lat: 0.65 + 0.001 * f64::from(n), lon: -2.13, heading: (2.4 * f64::from(n)).rem_euclid(std::f64::consts::TAU) }
}

/// How often a good pilot is shot down in ten minutes, one who never looks
/// behind and one who breaks away once shot at, as a table in the same
/// way, for `--test_arg=danger`: 160 rounds of each in two minutes.
#[test]
#[ignore]
fn danger() {
    let ac = aircraft("f4u");
    let games: Vec<_> = (0..160).flat_map(|n| [(n, Breaks::Never), (n, Breaks::Warned)]).collect();
    let run = std::env::var("TEST_RUN_NUMBER").ok().and_then(|run| run.parse::<u32>().ok());
    let games: Vec<_> = games.into_iter().filter(|(n, _)| run.is_none_or(|run| n % 10 + 1 == run)).collect();
    let ended = laps::parallel::map_singly(&games, |_, &(n, breaks)| round(&ac, place(n), Hand { skill: 1.0, late: 0.5, breaks }, 600.0));
    for ((n, breaks), w) in games.iter().zip(ended) {
        println!("DANGER {breaks:?} {} {} {:.0} {} {} {:.1} {} {n}", u8::from(matches!(w.round.over, Some(combat::Over::Lost { .. }))), u8::from(w.round.hurt >= 1.0), w.round.time(), w.downs.len(), w.round.taken, w.shot_at, w.round.wave + 1);
    }
}

#[test]
#[ignore]
fn measured() {
    let fleet = [aircraft("f4u"), aircraft("t38a")];
    let hands = [Hand { skill: 0.3, late: 0.5, breaks: Breaks::Target }, Hand { skill: 0.6, late: 0.5, breaks: Breaks::Target }, Hand { skill: 0.6, late: 0.0, breaks: Breaks::Target }, Hand { skill: 1.0, late: 0.5, breaks: Breaks::Target }, Hand { skill: 1.0, late: 0.0, breaks: Breaks::Target }];
    let games: Vec<_> = (0..2).flat_map(|a| hands.into_iter().flat_map(move |hand| (0..12).map(move |n| (a, 0.2 + 0.52 * f64::from(n), hand)))).collect();
    let run = std::env::var("TEST_RUN_NUMBER").ok();
    let games: Vec<_> = games.chunks(12).enumerate().filter(|(n, _)| run.as_ref().is_none_or(|run| run.parse() == Ok(n + 1))).flat_map(|(_, games)| games.to_vec()).collect();
    let ended = laps::parallel::map_singly(&games, |_, &(a, heading, hand)| duels(&fleet[a], heading, hand, 600.0));
    for (games, went) in games.chunks(12).zip(ended.chunks(12)) {
        let (a, _, hand) = games[0];
        let sum = |f: &dyn Fn(&Went) -> f64| went.iter().map(f).sum::<f64>();
        let time = sum(&|w| w.round.time());
        let mut lives: Vec<f64> = went.iter().map(|w| w.round.time()).collect();
        lives.sort_by(f64::total_cmp);
        println!(
            "TABLE {} skill {} late {}: a kill each {:.0} s, first kill {:.0} s, lost {} of 12 ({} shot down), median round {:.0} s, alone {:.0} %, longest without a kill {:.0} s, waves {:.1}, taken {:.0}/min, enemies fire {:.1} s/min",
            fleet[a].name, hand.skill, hand.late, time / sum(&|w| w.downs.len() as f64).max(1.0), sum(&|w| w.downs.first().copied().unwrap_or(600.0)) / 12.0,
            went.iter().filter(|w| matches!(w.round.over, Some(combat::Over::Lost { .. }))).count(), went.iter().filter(|w| w.round.hurt >= 1.0).count(),
            lives[6], 100.0 * sum(&|w| w.alone) / time, sum(&|w| w.downs.iter().copied().chain([w.round.time()]).scan(0.0, |last, d| Some(d - std::mem::replace(last, d))).fold(0.0, f64::max)) / 12.0, sum(&|w| w.round.wave as f64 + 1.0) / 12.0, 60.0 * sum(&|w| f64::from(w.round.taken)) / time, 60.0 * sum(&|w| w.shot_at) / time
        );
    }
}

/// A good pilot gets some way through the waves of Corsairs, and not
/// always to the end. The enemies shoot at who fights them, not only at
/// who flies straight.
#[test]
fn waves_stretch_a_good_player() {
    let ac = aircraft("f4u");
    let headings: Vec<f64> = (0..6).map(|n| 0.5 + f64::from(n)).collect();
    let ended = laps::parallel::map_singly(&headings, |_, &heading| duels(&ac, heading, Hand { skill: 1.0, late: 0.0, breaks: Breaks::Target }, 540.0));
    let won = |least: usize| ended.iter().filter(|w| w.round.wave >= least).count();
    let shot_at = ended.iter().filter(|w| w.shot_at > 0.0).count();
    println!("{} won a wave, {} two, {} four; {shot_at} of 6 shot at", won(1), won(2), won(4));
    let cleared = ended.iter().filter(|w| w.round.wave + 1 == w.round.waves() && w.round.enemies.iter().all(|e| !w.round.targets[e.target].up())).count();
    assert!(won(1) >= 5 && won(2) >= 3 && cleared < 6 && shot_at == 6);
}

/// In the Talon each enemy takes a minute or two. `//combat:talons_test`
/// runs this one.
#[test]
fn talons_take_a_minute_or_two() {
    let ac = aircraft("t38a");
    let games: Vec<_> = [1.0, 0.6].into_iter().flat_map(|skill| (0..12).map(move |n| (0.2 + 0.52 * f64::from(n), skill))).collect();
    let ended = laps::parallel::map_singly(&games, |_, &(heading, skill)| duels(&ac, heading, Hand { skill, late: 0.0, breaks: Breaks::Target }, 400.0));
    let each = |games: &[Went]| games.iter().map(|w| w.round.time()).sum::<f64>() / games.iter().map(|w| w.downs.len() as f64).sum::<f64>();
    let (good, fair) = (each(&ended[..12]), each(&ended[12..]));
    let shot_at = ended.iter().filter(|w| w.shot_at > 0.0).count();
    println!("An enemy each {good:.0} s, and {fair:.0} s for a fair pilot; {shot_at} of 24 shot at");
    assert!(good < 150.0 && fair < 200.0 && shot_at >= 12);
}

/// Two who circle after each other do not do so for ever: the enemy tires.
/// In the first round a good pilot meets one that circles with it after a
/// minute, and without the tiring gets three.
#[test]
fn nobody_circles_for_ever() {
    let ac = aircraft("f4u");
    let ended = laps::parallel::map_singly(&[0.72, 5.92], |_, &heading| duels(&ac, heading, Hand { skill: 1.0, late: 0.0, breaks: Breaks::Target }, 300.0));
    assert!(ended.iter().all(|w| w.downs.len() >= 4), "{:?}", ended.iter().map(|w| &w.downs).collect::<Vec<_>>());
}
