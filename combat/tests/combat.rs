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

fn corsair() -> Aircraft {
    let path = "assets/aircraft/f4u/flight.json";
    Aircraft::from_json(&std::fs::read_to_string(path).expect(path)).expect("the flight model")
}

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
    let ac = corsair();
    let round = &ac.description.armament.as_ref().expect("guns").round;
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
    let ac = corsair();
    let round = &ac.description.armament.as_ref().unwrap().round;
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
    let guns = ac.description.armament.as_ref().unwrap();
    (0..4).fold(pointed(pos, target, speed), |state, _| {
        let off = target - sight::aim(guns, earth, &state, pos.distance(target)).at;
        pointed(pos, pos + state.att * DVec3::X * pos.distance(target) + off, speed)
    })
}

const FRAME: usize = 4;

fn fly(c: Combat, ac: &Aircraft, earth: &Earth, from: &State, to: &State, trigger: bool) -> Combat {
    combat::tick(c, ac, ac.description.armament.as_ref().unwrap(), earth, Flown { before: from, after: to }, trigger, FRAME)
}

fn on(s: &State) -> State {
    State { pos: s.pos + s.vel * (FRAME as f64 * DT), ..*s }
}

fn begin(ac: &Aircraft, earth: &Earth) -> Combat {
    combat::begin(earth, &place(), ac.description.armament.as_ref().unwrap())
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
    let ac = corsair();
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
    assert_ne!(c.targets[5].pos, combat::begin(&earth, &other, ac.description.armament.as_ref().unwrap()).targets[5].pos);
}

#[test]
fn a_burst_on_target_brings_it_down_and_scores() {
    let (ac, earth) = (corsair(), Earth::SMOOTH);
    let c = attack(begin(&ac, &earth), &ac, &earth, 0);
    assert!(!c.targets[0].up() && c.score == 100, "{} points, damage {}", c.score, c.targets[0].damage);
    println!("a balloon in {:.2} s, {} fired, {} hit", c.time(), c.fired, c.hits);
    assert!(c.time() < 3.0);
    let c = attack(c, &ac, &earth, 2);
    println!("a zeppelin by {:.2} s, {} fired, {} hit", c.time(), c.fired, c.hits);
    assert_eq!((c.score, c.left(), c.over), (600, 8, None));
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
    let (ac, earth) = (corsair(), Earth::SMOOTH);
    let c = begin(&ac, &earth);
    let t = c.targets[0].pos;
    let up = t.normalize();
    let from = t + up.any_orthonormal_vector() * 800.0;
    // Over it by 40 m.
    let s = aimed(&ac, &earth, from, t + up * 40.0, 130.0);
    let c = (0..180).fold(c, |c, _| fly(c, &ac, &earth, &s, &s, true));
    assert!(c.fired > 100, "{} fired", c.fired);
    assert_eq!((c.score, c.hits, c.left()), (0, 0, 10));
    // The rate is the guns': four of 650 a minute.
    let rate = c.fired as f64 / c.time();
    assert!((rate / (4.0 * 650.0 / 60.0) - 1.0).abs() < 0.03, "{rate} a second");
}

/// A round goes 3.3 m in a step and a balloon is 17 m thick: here a thin
/// one, that no step ends in, is hit all the same.
#[test]
fn a_round_does_not_jump_over_a_target() {
    let t = combat::Target { kind: Kind::Balloon, pos: DVec3::ZERO, att: DQuat::IDENTITY, damage: 0.0, down: None, gone: false };
    let at = t.crossed(DVec3::new(-100.0, 0.0, 0.0), DVec3::new(100.0, 0.0, 0.0)).expect("crossed");
    assert!((at - (100.0 - 8.5) / 200.0).abs() < 1e-12);
    assert_eq!(t.crossed(DVec3::new(-100.0, 9.0, 0.0), DVec3::new(100.0, 9.0, 0.0)), None);
    assert_eq!(t.crossed(DVec3::new(-100.0, 0.0, 0.0), DVec3::new(-50.0, 0.0, 0.0)), None);
}

#[test]
fn clearing_the_sky_ends_the_round_with_a_bonus_for_time() {
    let (ac, earth) = (corsair(), Earth::SMOOTH);
    let c = (0..10).fold(begin(&ac, &earth), |c, i| attack(c, &ac, &earth, i));
    let Some(Over::Cleared { time, bonus: won }) = c.over else { panic!("{} left, over: {:?}", c.left(), c.over) };
    assert_eq!((c.score, won), (1800, bonus(time)));
    assert_eq!(c.total(), 1800 + won);
    assert!(won > 0);
    // Faster is more, and slow is nothing.
    assert!(bonus(60.0) > bonus(120.0) && bonus(360.0) == 0 && bonus(1000.0) == 0);
    // A crash after it takes nothing away.
    let s = State { crashed: true, ..pointed(place_high(), place_high() + DVec3::X, 100.0) };
    assert_eq!(fly(c.clone(), &ac, &earth, &s, &s, true).over, c.over);
}

#[test]
fn flying_into_a_target_ends_the_round_without_a_bonus() {
    let (ac, earth) = (corsair(), Earth::SMOOTH);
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
    let (ac, earth) = (corsair(), Earth::SMOOTH);
    let guns = ac.description.armament.as_ref().unwrap();
    let t = begin(&ac, &earth).targets[0].pos;
    let s = aimed(&ac, &earth, t + t.normalize().any_orthonormal_vector() * 800.0, t, 130.0);
    let at = |steps: usize| State { pos: s.pos + s.vel * (steps as f64 * DT), ..s };
    let play = |frame: usize| (0..480 / frame).fold(begin(&ac, &earth), |c, i| combat::tick(c, &ac, guns, &earth, Flown { before: &at(i * frame), after: &at((i + 1) * frame) }, true, frame));
    let (a, b) = (play(4), play(12));
    assert_eq!((a.fired, a.hits, a.score, a.left()), (b.fired, b.hits, b.score, b.left()));
    assert!(a.shots.iter().zip(&b.shots).all(|(a, b)| a.pos.distance(b.pos) < 1e-3));
    let json = serde_json::to_string(&a).unwrap();
    assert_eq!(serde_json::from_str::<Combat>(&json).unwrap(), a);
}
