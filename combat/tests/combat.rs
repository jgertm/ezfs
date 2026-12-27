//! The guns' ballistics against published data, and rounds of Air Combat
//! played by a script: no terrain, no aircraft model's dynamics. The
//! aircraft is put where the script says, frame by frame.

use combat::field::Place;
use combat::round::{Flown, bonus};
use combat::{Combat, Kind, Over, sight};
use glam::{DMat3, DQuat, DVec3};
use sim::geodesy::{self, Geodetic};
use sim::{Aircraft, DT, Earth, State};

const FEET: f64 = 0.3048;

/// The Corsair with one of its armaments: `MACHINE_GUNS` or `CANNON`.
fn corsair(armament: usize) -> Aircraft {
    let path = "assets/aircraft/f4u/flight.json";
    Aircraft::from_json(&std::fs::read_to_string(path).expect(path)).expect("the flight model").armed(Some(armament))
}

const MACHINE_GUNS: usize = 0;
const CANNON: usize = 1;

fn place() -> Place {
    Place { lat: 37.461_f64.to_radians(), lon: -122.115_f64.to_radians(), heading: 5.4 }
}

/// K_D of the 20 mm shot T9E4, as BRLH 20-1-95 p. 5 writes it, times the
/// form factor of the shell M97 (BRLH 20-1-97, par. 8a), as C_D.
fn published(mach: f64) -> f64 {
    let x = 0.0005 * 1120.27 * mach - 0.555;
    let x2 = x * x;
    let theta = x / (0.04013 + 10.0 * x2 / (1.0 + 1000.0 * x2 + 360.0 * x2 * x2).sqrt()) - 100.0 * x2 / (10.0 + 882.0 * x2);
    0.905 * (0.1564 + 0.0670 * theta.sin()) * 8.0 / std::f64::consts::PI
}

#[test]
fn the_shells_drag_is_the_published_one() {
    let ac = corsair(CANNON);
    let round = &ac.guns().expect("guns").round;
    for i in 70..=280 {
        let mach = i as f64 / 100.0;
        let (ours, theirs) = (round.drag_coefficient(mach), published(mach));
        assert!((ours / theirs - 1.0).abs() < 0.02, "Mach {mach}: {ours} for {theirs}");
    }
    // Measured on the shell itself, K_D 0.155 at 2800 ft/s (par. 7).
    let measured = 0.155 * 8.0 / std::f64::consts::PI;
    let ours = round.drag_coefficient(2800.0 / 1120.27);
    assert!((ours / measured - 1.0).abs() < 0.02, "{ours} for {measured}");
}

/// TM 9-1901, "Artillery Ammunition", 29 June 1944, p. 43: about 1.66 s
/// over 1000 yards from a gun at rest, at 2800 ft/s. The drag measured
/// later (BRLH 20-1-97, 1950) gives 11% to 13% less, and is what is
/// flown. The drop is then what gravity gives in that time, less a
/// little for the drag on the fall.
#[test]
fn a_shell_flies_a_thousand_yards_in_about_the_published_time() {
    let ac = corsair(CANNON);
    let round = &ac.guns().unwrap().round;
    let from = geodesy::to_ecef(Geodetic::from_degrees(37.0, -122.0, 0.0));
    let axes = geodesy::local(from).frame;
    let air = Earth::SMOOTH.weather.air(0.0);
    let (mut pos, mut vel, mut time) = (from, axes * DVec3::new(2800.0 * FEET, 0.0, 0.0), 0.0);
    while (axes.conjugate() * (pos - from)).x < 3000.0 * FEET {
        (pos, vel) = round.fly(pos, vel, &air, DVec3::ZERO, DT);
        time += DT;
    }
    println!("1000 yards: {time:.3} s, {:.0} ft/s left, {:.2} m down", vel.length() / FEET, (axes.conjugate() * (pos - from)).z);
    assert!((1.66 * 0.85..1.66).contains(&time), "{time} s");
    let drop = (axes.conjugate() * (pos - from)).z;
    let vacuum = 0.5 * 9.8 * time * time;
    assert!((0.7 * vacuum..vacuum).contains(&drop), "{drop} m of {vacuum}");
}

/// An aircraft at `pos`, its nose at `to`, at `speed`.
fn pointed(pos: DVec3, to: DVec3, speed: f64) -> State {
    let ahead = (to - pos).normalize();
    let right = ahead.cross(pos.normalize()).normalize();
    let att = DQuat::from_mat3(&DMat3::from_cols(ahead, right, ahead.cross(right)));
    let level = State::at(geodesy::from_ecef(pos), 0.0, speed);
    State { pos, att, vel: ahead * speed, ..level }
}

/// Points the nose so that the sight is on `target`.
fn aimed(ac: &Aircraft, earth: &Earth, pos: DVec3, target: DVec3, speed: f64) -> State {
    let guns = ac.guns().unwrap();
    (0..4).fold(pointed(pos, target, speed), |state, _| {
        let off = target - sight::aim(guns, earth, &state, pos.distance(target)).at;
        pointed(pos, pos + state.att * DVec3::X * pos.distance(target) + off, speed)
    })
}

/// The sight led by a target's way: with it on a target that crosses and
/// turns, the round meets the target.
#[test]
fn the_sight_leads_a_target_that_moves() {
    let (ac, earth) = (corsair(MACHINE_GUNS), Earth::SMOOTH);
    let guns = ac.guns().unwrap();
    let pos = geodesy::to_ecef(Geodetic::from_degrees(37.0, -122.0, 1000.0));
    let axes = geodesy::local(pos).frame;
    for (far, vel, acc) in [(300.0, [10.0, 130.0, 0.0], [0.0; 3]), (600.0, [0.0, -120.0, 20.0], [30.0, 0.0, -10.0])] {
        let (vel, acc) = (axes * DVec3::from_array(vel), axes * DVec3::from_array(acc));
        let prey = pos + axes * DVec3::X * far;
        let after = |t: f64| prey + vel * t + acc * (0.5 * t * t);
        let s = (0..6).fold(pointed(pos, prey, 120.0), |s, _| {
            let off = prey - sight::lead(guns, &earth, &s, after).at;
            pointed(pos, pos + s.att * DVec3::X * far + off, 120.0)
        });
        // One round from the middle of the guns.
        let muzzle = guns.muzzles.iter().sum::<DVec3>() / guns.muzzles.len() as f64;
        let bore = (0..guns.muzzles.len()).map(|i| guns.bore(i)).sum::<DVec3>().normalize();
        let air = earth.weather.air(1000.0);
        let (mut at, mut speed) = (s.pos + s.att * muzzle, s.vel + s.att * bore * guns.round.muzzle_velocity);
        let mut least = f64::INFINITY;
        for i in 1..5000 {
            (at, speed) = guns.round.fly(at, speed, &air, DVec3::ZERO, 0.0005);
            least = least.min(at.distance(after(f64::from(i) * 0.0005)));
        }
        println!("{far} m: {least:.2} m off, led by {:.0} mrad", 1e3 * (s.att * DVec3::X).angle_between(prey - pos));
        assert!(least < 1.0, "{least} m off at {far} m");
    }
}

const FRAME: usize = 4;

fn fly(c: Combat, ac: &Aircraft, earth: &Earth, from: &State, to: &State, trigger: bool) -> Combat {
    combat::tick(c, ac, earth, Flown { before: from, after: to }, trigger, FRAME)
}

fn on(s: &State) -> State {
    State { pos: s.pos + s.vel * (FRAME as f64 * DT), ..*s }
}

/// The round's floating targets alone: the aircraft here goes where the
/// script puts it. `tests/enemies.rs` has the enemies.
fn begin(ac: &Aircraft, earth: &Earth) -> Combat {
    let mut c = combat::begin(ac, earth, &place());
    c.targets.retain(|t| t.kind != Kind::Enemy);
    // And no waves of them.
    Combat { enemies: Vec::new(), gates: Vec::new(), ..c }
}

/// Flies at a target from 800 m with the trigger held until it is down
/// or 250 m away.
fn attack(mut c: Combat, ac: &Aircraft, earth: &Earth, i: usize) -> Combat {
    let t = c.targets[i];
    let up = t.pos.normalize();
    let side = up.any_orthonormal_vector();
    let mut s = aimed(ac, earth, t.pos + side * 800.0, t.pos, 130.0);
    while c.targets[i].up() && s.pos.distance(t.pos) > 250.0 {
        let next = on(&s);
        c = fly(c, ac, earth, &s, &next, true);
        s = aimed(ac, earth, next.pos, t.pos, 130.0);
    }
    c
}

#[test]
fn a_field_has_eight_balloons_and_two_zeppelins_clear_of_the_ground() {
    let ac = corsair(CANNON);
    let hill = |lat: f64, _: f64| if lat > place().lat { 1500.0 } else { 20.0 };
    let earth = Earth { ground: &hill, ..Earth::SMOOTH };
    let c = begin(&ac, &earth);
    let count = |kind| c.targets.iter().filter(|t| t.kind == kind).count();
    assert_eq!((count(Kind::Balloon), count(Kind::Zeppelin)), (8, 2));
    for t in &c.targets {
        let g = geodesy::from_ecef(t.pos);
        let above = g.height - hill(g.lat, g.lon);
        assert!(above > 350.0, "{above} m above the ground");
        let apart = c.targets.iter().filter(|o| o.pos != t.pos).map(|o| o.pos.distance(t.pos)).fold(f64::INFINITY, f64::min);
        assert!(apart > 300.0, "{apart} m apart");
    }
    // The first ahead of the start, at its height, in the way it goes.
    let start = combat::field::start(&ac, &earth, &place());
    let s = State::at(start.at, start.heading, start.speed);
    let first = s.att.conjugate() * (c.targets[0].pos - s.pos);
    assert!(first.x > 1500.0 && first.y.abs() < 200.0, "{first}");
    assert!((90.0..160.0).contains(&start.speed), "{} m/s", start.speed);
    // The same again at the same place, and not at another.
    assert_eq!(c, begin(&ac, &earth));
    let other = Place { heading: 2.3, ..place() };
    assert_ne!(c.targets[5].pos, combat::begin(&ac, &earth, &other).targets[5].pos);
}

#[test]
fn a_burst_on_target_brings_it_down_and_scores() {
    let (ac, earth) = (corsair(MACHINE_GUNS), Earth::SMOOTH);
    let c = attack(begin(&ac, &earth), &ac, &earth, 0);
    assert!(!c.targets[0].up() && c.score == 100, "{} points, damage {}", c.score, c.targets[0].damage);
    println!("a balloon in {:.2} s, {} fired, {} hit", c.time(), c.fired, c.hits);
    assert!(c.time() < 3.0);
    let c = attack(c, &ac, &earth, 2);
    println!("a zeppelin by {:.2} s, {} fired, {} hit", c.time(), c.fired, c.hits);
    // The second soon after the first counts twice.
    assert_eq!((c.score, c.left(), c.over), (100 + 2 * 500, 8, None));
    // The next target is one that is up.
    assert!(c.targets[c.chosen.unwrap()].up());
    // Shot down, it goes down: some seconds later it is far lower.
    let was = c.targets[0].pos.length();
    let s = pointed(place_high(), place_high() + DVec3::X, 100.0);
    let c = (0..600).fold(c, |c, _| fly(c, &ac, &earth, &s, &s, false));
    assert!(c.targets[0].pos.length() < was - 100.0 && c.shots.is_empty());
}

fn place_high() -> DVec3 {
    geodesy::to_ecef(Geodetic { lat: place().lat, lon: place().lon, height: 9000.0 })
}

#[test]
fn a_burst_past_the_target_scores_nothing() {
    let (ac, earth) = (corsair(MACHINE_GUNS), Earth::SMOOTH);
    let c = begin(&ac, &earth);
    let t = c.targets[0].pos;
    let up = t.normalize();
    let from = t + up.any_orthonormal_vector() * 800.0;
    // Over it by 40 m.
    let s = aimed(&ac, &earth, from, t + up * 40.0, 130.0);
    let c = (0..180).fold(c, |c, _| fly(c, &ac, &earth, &s, &s, true));
    assert!(c.fired > 100, "{} fired", c.fired);
    assert_eq!((c.score, c.hits, c.left()), (0, 0, 10));
}

/// TM 9-227 gives the 20 mm gun 600 to 700 rounds a minute, and the Navy's
/// "Aircrewman's Gunnery Manual" of 1944 the 0.50-inch 750 to 850. Each
/// gun is within it, at a rate of its own; they begin together and drift
/// in and out of step; and the same place gives the same burst again.
#[test]
fn each_gun_fires_at_a_rate_of_its_own() {
    let earth = Earth::SMOOTH;
    for (armament, guns, rate) in [(MACHINE_GUNS, 6, 750.0..850.0), (CANNON, 4, 600.0..700.0)] {
        let ac = corsair(armament);
        let s = pointed(place_high(), place_high() + DVec3::X, 100.0);
        // Ten seconds, and when each gun fired.
        let burst = || {
            let mut times = vec![Vec::new(); guns];
            let mut c = begin(&ac, &earth);
            for _ in 0..2500 {
                c = combat::tick(c, &ac, &earth, Flown { before: &s, after: &s }, true, 1);
                for (gun, times) in c.guns.iter().zip(&mut times) {
                    if gun.shots as usize > times.len() {
                        times.push(gun.last);
                    }
                }
            }
            times
        };
        let times = burst();
        assert_eq!(times, burst());
        let mean = |t: &Vec<f64>| 60.0 * (t.len() - 1) as f64 / (t[t.len() - 1] - t[0]);
        let rates: Vec<f64> = times.iter().map(mean).collect();
        println!("{}: {rates:.0?} rounds a minute", ac.description.armaments[armament].name);
        assert!(rates.iter().all(|r| (rate.start * 0.99..rate.end * 1.01).contains(r)), "{rates:?}");
        let across = |n: usize| {
            let at: Vec<f64> = times.iter().map(|t| t[n]).collect();
            at.iter().fold(f64::MIN, |a, b| a.max(*b)) - at.iter().fold(f64::MAX, |a, b| a.min(*b))
        };
        assert!(across(0) < 0.04 && across(60) > 0.08, "{} s apart at first, {} s later", across(0), across(60));
        let steps: Vec<f64> = times[0].windows(2).map(|w| w[1] - w[0]).collect();
        assert!(steps.windows(2).any(|w| (w[0] - w[1]).abs() > 0.001), "a gun as even as a clock");
    }
}

/// Tapped, a gun fires no faster than held.
#[test]
fn a_tapped_trigger_does_not_quicken_a_gun() {
    let (ac, earth) = (corsair(MACHINE_GUNS), Earth::SMOOTH);
    let s = pointed(place_high(), place_high() + DVec3::X, 100.0);
    let fired = |tapped: bool| (0..600).fold(begin(&ac, &earth), |c, i| fly(c, &ac, &earth, &s, &s, !tapped || i % 2 == 0)).fired;
    assert!(fired(true) <= fired(false), "{} tapped, {} held", fired(true), fired(false));
}

/// The table of drop and time of flight of the 0.50-inch armour-piercing
/// incendiary M8 in AAF Manual 200-1, "Gun Harmonization" (Ballistic
/// Research Laboratories, 1 December 1944): from an aircraft at sea level
/// at four true airspeeds, mph; ranges in feet from the aircraft, s.
#[test]
fn a_bullet_flies_as_the_ballistic_table_says() {
    let ac = corsair(MACHINE_GUNS);
    let round = &ac.guns().unwrap().round;
    let table = [
        (0.0, [0.07, 0.14, 0.22, 0.30, 0.38, 0.46, 0.55, 0.64, 0.73, 0.83, 0.93, 1.03, 1.14, 1.25, 1.37]),
        (150.0, [0.07, 0.13, 0.20, 0.27, 0.35, 0.43, 0.51, 0.59, 0.67, 0.76, 0.85, 0.95, 1.05, 1.15, 1.25]),
        (300.0, [0.06, 0.12, 0.19, 0.26, 0.33, 0.40, 0.47, 0.55, 0.63, 0.71, 0.79, 0.88, 0.97, 1.06, 1.16]),
        (450.0, [0.06, 0.12, 0.18, 0.24, 0.30, 0.37, 0.44, 0.51, 0.58, 0.66, 0.74, 0.82, 0.90, 0.99, 1.08]),
    ];
    let from = geodesy::to_ecef(Geodetic::from_degrees(37.0, -122.0, 0.0));
    let axes = geodesy::local(from).frame;
    // The table's air: the Ordnance standard, 0.07513 lb/ft^3 and 1120 ft/s.
    let air = sim::atmosphere::Air { density: 1.2034, speed_of_sound: 341.4, ..Earth::SMOOTH.weather.air(0.0) };
    let mut worst: f64 = 0.0;
    for (mph, times) in table {
        let muzzle = round.muzzle_velocity + mph * 0.44704;
        let (mut pos, mut vel, mut time) = (from, axes * DVec3::new(muzzle, 0.0, 0.0), 0.0);
        for (i, expected) in times.into_iter().enumerate() {
            let range = 200.0 * (i + 1) as f64 * FEET;
            let along = |pos: DVec3| (axes.conjugate() * (pos - from)).x;
            while along(pos) < range {
                (pos, vel) = round.fly(pos, vel, &air, DVec3::ZERO, DT);
                time += DT;
            }
            let time = time - (along(pos) - range) / vel.length();
            worst = worst.max((time - expected).abs());
        }
        // The drop at rest over 3000 ft: 304 inches.
        if mph == 0.0 {
            let drop = (axes.conjugate() * (pos - from)).z / 0.0254;
            assert!((drop / 304.0 - 1.0).abs() < 0.05, "{drop} inches");
        }
    }
    println!("the times of flight are within {:.0} ms", 1e3 * worst);
    assert!(worst < 0.01, "{worst} s");
}

/// The Talon's pod: one gun at the 4000 rounds a minute of FM 1-40, whose
/// bullets take the times of firing table FT 7.62-A-2 (U.S. Army, 1962,
/// p. 16) for ball M80 from the machine gun M60, m and s.
#[test]
fn the_talons_pod_fires_as_the_army_says() {
    let path = "assets/aircraft/t38a/flight.json";
    let bare = Aircraft::from_json(&std::fs::read_to_string(path).expect(path)).expect("the flight model");
    let at = bare.description.armaments.iter().position(|a| a.guns.is_some()).expect("a gun");
    let (clean, ac) = (bare.armed(Some(0)), bare.armed(Some(at)));
    assert!(clean.guns().is_none() && (clean.mass - bare.mass).abs() < 1e-9);
    assert!((ac.mass - bare.mass - 320.0 * 0.45359237).abs() < 0.01);
    let guns = ac.guns().unwrap();
    let earth = Earth::SMOOTH;
    let s = pointed(place_high(), place_high() + DVec3::X, 200.0);
    let c = (0..600).fold(begin(&ac, &earth), |c, _| fly(c, &ac, &earth, &s, &s, true));
    let rate = 60.0 * f64::from(c.fired) / c.time();
    assert!((3850.0..4100.0).contains(&rate), "{rate} rounds a minute");

    let from = geodesy::to_ecef(Geodetic::from_degrees(37.0, -122.0, 0.0));
    let axes = geodesy::local(from).frame;
    let air = earth.weather.air(0.0);
    let (mut pos, mut vel, mut time) = (from, axes * DVec3::new(839.7, 0.0, 0.0), 0.0);
    let along = |pos: DVec3| (axes.conjugate() * (pos - from)).x;
    let errors = [(100.0, 0.12), (300.0, 0.41), (500.0, 0.77), (800.0, 1.52), (1000.0, 2.16), (1500.0, 4.09), (2000.0, 6.52)].map(|(range, expected)| {
        while along(pos) < range {
            (pos, vel) = guns.round.fly(pos, vel, &air, DVec3::ZERO, DT);
            time += DT;
        }
        let time = time - (along(pos) - range) / vel.length();
        println!("{range} m: {time:.2} s, the table {expected:.2} s");
        time / expected - 1.0
    });
    println!("{rate:.0} rounds a minute");
    // To the range of use, and to twice that.
    assert!(errors[..5].iter().all(|e| e.abs() < 0.05) && errors.iter().all(|e| e.abs() < 0.08), "{errors:.3?}");
}

/// Two kinds of guns on one trigger, those of the Bf 109: each kind at its own rate and speed, and heard
/// by itself.
#[test]
fn two_kinds_of_guns_fire_together() {
    let earth = Earth::SMOOTH;
    let path = "assets/aircraft/bf109/flight.json";
    let ac = Aircraft::from_json(&std::fs::read_to_string(path).expect(path)).expect("the flight model").armed(Some(0));
    // The cannon are out in the wings, the machine guns over the engine, all ahead of the pilot.
    let places: Vec<_> = ac.batteries().map(|g| (g.muzzles.clone(), g.sight)).collect();
    assert!(places.iter().flat_map(|(muzzles, sight)| muzzles.iter().map(move |m| m.x - sight.x)).all(|ahead| ahead > 1.0), "{places:?}");
    assert!(places[0].0.iter().all(|m| m.y.abs() > 2.0) && places[1].0.iter().all(|m| m.y.abs() < 0.3), "{places:?}");
    let s = pointed(place_high(), place_high() + DVec3::X, 100.0);
    let c = (0..300).fold(begin(&ac, &earth), |c, _| fly(c, &ac, &earth, &s, &s, true));
    let seconds = c.time();
    let rates: Vec<f64> = ac.batteries().map(|g| g.muzzles.len() as f64 * 0.5 * (g.rate[0] + g.rate[1])).collect();
    let (all, second) = (f64::from(c.fired) / seconds, f64::from(c.second[0].fired) / seconds);
    println!("{seconds} s: {all:.1} rounds a second, {second:.1} of the second kind, for {rates:?}");
    assert_eq!((c.guns.len(), rates.len()), (4, 2));
    assert!((second / rates[1] - 1.0).abs() < 0.1 && ((all - second) / rates[0] - 1.0).abs() < 0.1);
    assert!([0, 1].iter().all(|k| c.shots.iter().any(|shot| shot.battery == *k)));
    let heard = combat::heard(&c, &ac, &earth, &s, &combat::Listener { at: s.pos, moves: s.vel, speed_of_sound: 340.0 });
    assert_eq!((heard.guns.fired + heard.second.fired, heard.second.fired), (f64::from(c.fired), f64::from(c.second[0].fired)));
    assert!(heard.second.ways[0].peak > 0.0 && heard.second.ways[0].peak < heard.guns.ways[0].peak);
}

/// The armament is changed with rounds in the air: they fly on as what
/// they are, the round of combat goes on, and the new guns fire.
#[test]
fn another_armament_in_a_round_goes_on_with_it() {
    let earth = Earth::SMOOTH;
    let (guns, cannon) = (corsair(MACHINE_GUNS), corsair(CANNON));
    let s = pointed(place_high(), place_high() + DVec3::X, 100.0);
    let burst = |c: Combat, ac: &Aircraft, trigger| (0..30).fold(c, |c, _| fly(c, ac, &earth, &s, &s, trigger));
    let before = burst(attack(begin(&guns, &earth), &guns, &earth, 0), &guns, true);
    let kept = burst(before.clone(), &guns, false);
    let after = burst(before.clone(), &cannon, false);
    assert_eq!((after.score, after.left(), after.fired, after.guns.len()), (100, 9, before.fired, 4));
    assert!(!kept.shots.is_empty() && kept.shots == after.shots);
    let after = burst(after, &cannon, true);
    assert!(after.fired > before.fired && after.shots.iter().any(|s| s.armament == CANNON) && after.shots.iter().any(|s| s.armament == MACHINE_GUNS));
}

/// Navy data sheet of 1 August 1945: 14,370 lb as a fighter against
/// 13,106 lb with the armament removed, and 12,470 lb for the F4U-1C
/// against 12,175 lb. Without its armament again, it is as it was.
#[test]
fn the_armaments_weigh_what_the_navy_says() {
    let path = "assets/aircraft/f4u/flight.json";
    let bare = Aircraft::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
    let pounds = |ac: &Aircraft| ac.mass / 0.45359237;
    let (guns, cannon) = (bare.armed(Some(MACHINE_GUNS)), bare.armed(Some(CANNON)));
    assert!((pounds(&guns) - pounds(&bare) - 1264.0).abs() < 2.0 && (pounds(&cannon) - pounds(&guns) - 295.0).abs() < 2.0);
    // Mass in the wings: more to roll, and hardly more to pitch.
    assert!(guns.inertia.x_axis.x > bare.inertia.x_axis.x + 5000.0 && guns.inertia.y_axis.y < bare.inertia.y_axis.y * 1.03);
    let again = guns.armed(Some(CANNON)).armed(None);
    assert!((again.mass - bare.mass).abs() < 1e-6 && again.cg.length() < 1e-9 && again.inertia.abs_diff_eq(bare.inertia, 1e-4));
    // The loading's own reference gives back the armed aircraft, and less
    // fuel is that much less.
    let reference = sim::loading::loads(&guns.description.loading.as_ref().unwrap().reference);
    assert!((guns.load(&reference).unwrap().mass - guns.mass).abs() < 1e-6);
    let light = guns.load(&sim::loading::loads(&[91.0, 100.0])).unwrap();
    assert!((guns.mass - light.mass - 520.0).abs() < 1e-6);
}

/// A round goes 3.3 m in a step and a balloon is 17 m thick: here a thin
/// one, that no step ends in, is hit all the same.
#[test]
fn a_round_does_not_jump_over_a_target() {
    let ac = corsair(CANNON);
    let t = combat::Target { kind: Kind::Balloon, pos: DVec3::ZERO, att: DQuat::IDENTITY, vel: DVec3::ZERO, acc: DVec3::ZERO, damage: 0.0, down: None, gone: false };
    let at = t.crossed(&ac, DVec3::new(-100.0, 0.0, 0.0), DVec3::new(100.0, 0.0, 0.0)).expect("crossed");
    assert!((at - (100.0 - 8.5) / 200.0).abs() < 1e-12);
    assert_eq!(t.crossed(&ac, DVec3::new(-100.0, 9.0, 0.0), DVec3::new(100.0, 9.0, 0.0)), None);
    assert_eq!(t.crossed(&ac, DVec3::new(-100.0, 0.0, 0.0), DVec3::new(-50.0, 0.0, 0.0)), None);
}

#[test]
fn clearing_the_sky_ends_the_round_with_a_bonus_for_time() {
    let (ac, earth) = (corsair(MACHINE_GUNS), Earth::SMOOTH);
    let c = (0..10).fold(begin(&ac, &earth), |c, i| attack(c, &ac, &earth, i));
    let Some(Over::Cleared { time, bonus: won }) = c.over else { panic!("{} left, over: {:?}", c.left(), c.over) };
    // 1800 points, and more for a quick series.
    assert!(c.score > 1800 && c.score <= 5 * 1800 && c.series == 10);
    assert_eq!((c.total(), won), (c.score + won, bonus(time)));
    assert!(won > 0);
    // Faster is more, and slow is nothing.
    assert!(bonus(60.0) > bonus(120.0) && bonus(1200.0) == 0 && bonus(2000.0) == 0);
    // A crash after it takes nothing away.
    let s = State { crashed: true, ..pointed(place_high(), place_high() + DVec3::X, 100.0) };
    assert_eq!(fly(c.clone(), &ac, &earth, &s, &s, true).over, c.over);
}

#[test]
fn flying_into_a_target_ends_the_round_without_a_bonus() {
    let (ac, earth) = (corsair(MACHINE_GUNS), Earth::SMOOTH);
    let mut c = attack(begin(&ac, &earth), &ac, &earth, 0);
    let t = c.targets[1].pos;
    let mut s = pointed(t + t.normalize().any_orthonormal_vector() * 200.0, t, 130.0);
    for _ in 0..200 {
        let next = on(&s);
        c = fly(c, &ac, &earth, &s, &next, false);
        s = next;
    }
    assert!(c.struck && matches!(c.over, Some(Over::Lost { .. })), "{:?}", c.over);
    assert_eq!(c.total(), 100);
    // The guns are silent after it.
    let fired = c.fired;
    assert_eq!(fly(c, &ac, &earth, &s, &s, true).fired, fired);
}

/// The same round at 60 and at 20 frames a second: the same shots, from
/// the same places, and the same again from a copy taken on the way.
#[test]
fn a_round_does_not_depend_on_the_frames() {
    let (ac, earth) = (corsair(MACHINE_GUNS), Earth::SMOOTH);
    let t = begin(&ac, &earth).targets[0].pos;
    let s = aimed(&ac, &earth, t + t.normalize().any_orthonormal_vector() * 800.0, t, 130.0);
    let at = |steps: usize| State { pos: s.pos + s.vel * (steps as f64 * DT), ..s };
    let play = |frame: usize| (0..480 / frame).fold(begin(&ac, &earth), |c, i| combat::tick(c, &ac, &earth, Flown { before: &at(i * frame), after: &at((i + 1) * frame) }, true, frame));
    let (a, b) = (play(4), play(12));
    assert_eq!((a.fired, a.hits, a.score, a.left()), (b.fired, b.hits, b.score, b.left()));
    assert!(a.shots.iter().zip(&b.shots).all(|(a, b)| a.pos.distance(b.pos) < 1e-3));
    let json = serde_json::to_string(&a).unwrap();
    assert_eq!(serde_json::from_str::<Combat>(&json).unwrap(), a);
    // One saved before the enemies went by the light.
    let mut old: serde_json::Value = serde_json::from_str(&json).unwrap();
    old.as_object_mut().unwrap().remove("light").unwrap();
    assert_eq!(serde_json::from_value::<Combat>(old).unwrap(), a);
}

/// In a sky already cleared, the aircraft flown into a zeppelin that still
/// falls is seen to be wrecked, once.
#[test]
fn a_wreck_after_the_sky_is_clear_explodes_once() {
    let (ac, earth) = (corsair(MACHINE_GUNS), Earth::SMOOTH);
    let mut c = begin(&ac, &earth);
    c.targets.retain(|t| t.kind == Kind::Zeppelin);
    c.targets.truncate(1);
    c.targets[0].down = Some(0.0);
    (c.over, c.chosen) = (Some(Over::Cleared { time: 1.0, bonus: 5 }), None);
    let t = c.targets[0].pos;
    let mut s = pointed(t + t.normalize().any_orthonormal_vector() * 100.0, t, 130.0);
    let mut blasts = 0;
    for _ in 0..120 {
        let next = if c.struck { State { crashed: true, ..s } } else { on(&s) };
        c = fly(c, &ac, &earth, &s, &next, false);
        blasts = blasts.max(c.puffs.iter().filter(|p| p.what == combat::Smoke::Blast).count());
        s = next;
    }
    assert!(c.struck && matches!(c.over, Some(Over::Cleared { .. })), "{:?}", c.over);
    assert_eq!(blasts, 1);
}

/// Flown east over Palo Alto at 1000 m: an enemy 2 km to the north and
/// 700 m higher that goes south is to the left and comes across.
#[test]
fn the_radar_turns_with_the_nose_and_tells_heights() {
    use combat::radar::{blip, chevrons};
    let at = |lat: f64, height: f64| geodesy::to_ecef(Geodetic { lat: lat.to_radians(), lon: (-122.1f64).to_radians(), height });
    let own = at(37.45, 1000.0);
    let north = geodesy::local(own).frame;
    let east = north * glam::DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2);
    let b = blip(own, east, at(37.468, 1700.0), north * DVec3::new(-120.0, 0.0, 0.0));
    assert!(b.at[0].abs() < 20.0 && (b.at[1] + 1998.0).abs() < 10.0, "{b:?}");
    assert!(b.way[0].abs() < 1e-6 && (b.way[1] - 1.0).abs() < 1e-6, "{b:?}");
    assert!((b.above - 700.0).abs() < 1e-3, "{b:?}");
    assert_eq!([700.0, 200.0, 50.0, -50.0, -200.0, -700.0].map(chevrons), [2, 1, 0, 0, -1, -2]);
}
