//! What is heard of a round of Air Combat: the simulation's shots through
//! `combat::heard` and the synthesiser, in the page's frames and the audio
//! thread's blocks.

use combat::{Combat, Flown, Listener};
use glam::DVec3;
use sim::geodesy::Geodetic;
use sim::{Aircraft, DT, Earth, State};
use sound::{Synth, Voices, Volume};

const RATE: f64 = 48_000.0;
const MACHINE_GUNS: usize = 0;
const CANNON: usize = 1;

fn text() -> String {
    let path = "assets/aircraft/f4u/flight.json";
    std::fs::read_to_string(path).expect(path)
}

fn corsair(armament: usize) -> Aircraft {
    Aircraft::from_json(&text()).expect("the flight model").armed(Some(armament))
}

/// Who listens, and where the aircraft is.
#[derive(Clone, Copy)]
struct Scene {
    /// From the aircraft, body axes, m; riding with it or standing.
    ear: DVec3,
    rides: bool,
    height: f64,
    speed: f64,
    /// The trigger is held from 0.3 s for so long, s.
    held: f64,
    seconds: f64,
}

struct Heard {
    /// Pa.
    pa: Vec<f32>,
    /// When each round left, s.
    shots: Vec<f64>,
}

/// Flies straight, a frame lasting each of `frames` steps in turn, and
/// renders the sound in blocks of 128 samples, as the page does.
fn listen(ac: &Aircraft, scene: Scene, frames: &[usize]) -> Heard {
    let earth = &Earth::SMOOTH;
    let mut s = State::at(Geodetic::from_degrees(37.0, -122.0, scene.height), 0.0, scene.speed);
    let still = s.pos + s.att * scene.ear;
    let place = combat::field::Place { lat: 0.65, lon: -2.1, heading: 0.0 };
    let mut c = Combat { targets: Vec::new(), enemies: Vec::new(), chosen: None, ..combat::begin(ac, earth, &place) };
    let mut synth = Synth::new(RATE);
    let (mut pa, mut shots, mut due) = (Vec::new(), Vec::<f64>::new(), 0.0);
    for steps in frames.iter().cycle() {
        if c.time() >= scene.seconds {
            break;
        }
        let next = State { pos: s.pos + s.vel * (*steps as f64 * DT), ..s };
        let held = (0.3..0.3 + scene.held).contains(&c.time());
        c = combat::tick(c, ac, earth, Flown { before: &s, after: &next }, held, *steps);
        s = next;
        let last = shots.last().copied().unwrap_or(-1.0);
        shots.extend(c.recent.iter().filter(|&&t| t > last));
        let who = if scene.rides { (s.pos + s.att * scene.ear, s.vel) } else { (still, DVec3::ZERO) };
        let blasts = combat::heard(&c, ac, earth, &s, &Listener { at: who.0, moves: who.1, speed_of_sound: 340.0 });
        due += *steps as f64 * DT * RATE;
        while (pa.len() as f64) < due {
            let mut block = [0.0f32; 128];
            synth.render(&Voices { blasts, ..Voices::default() }, &mut block);
            pa.extend_from_slice(&block);
        }
    }
    Heard { pa, shots }
}

/// The times of the blasts' fronts: a jump of more than `jump` Pa over two
/// samples, none within a millisecond of the last.
fn fronts(pa: &[f32], jump: f32) -> Vec<f64> {
    let mut at: Vec<f64> = Vec::new();
    for (i, w) in pa.windows(3).enumerate() {
        let t = i as f64 / RATE;
        if w[2] - w[0] > jump && at.last().is_none_or(|l| t - l > 1e-3) {
            at.push(t);
        }
    }
    at
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn span(h: &Heard, from: f64, to: f64) -> &[f32] {
    &h.pa[(from * RATE) as usize..(to * RATE) as usize]
}

const BESIDE: Scene = Scene { ear: DVec3::new(-3.0, 6.0, 0.0), rides: false, height: 2000.0, speed: 0.0, held: 1.0, seconds: 2.0 };

/// Every round is heard at its own time, however uneven the page's frames
/// are; and the same frames give the same samples.
#[test]
fn each_shot_is_heard_at_its_own_time() {
    for armament in [MACHINE_GUNS, CANNON] {
        let ac = corsair(armament);
        for frames in [&[4, 4, 4, 4, 4, 5][..], &[8, 9][..], &[4, 9, 3, 6, 12, 4][..]] {
            let h = listen(&ac, BESIDE, frames);
            let fronts = fronts(&h.pa, 48.0);
            // All are late by the sound's way and by what the clock is held
            // back: the delay that most of them share, within 2 ms.
            let sharing = |late: f64| h.shots.iter().filter(|t| fronts.iter().any(|f| (f - *t - late).abs() < 2e-3)).count();
            let (near, usual) = (0..240).map(|i| 0.25e-3 * f64::from(i)).map(|late| (sharing(late), late)).max_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1))).unwrap();
            println!("armament {armament}, frames {frames:?}: {} shots, {} fronts, {near} in time, {:.1} ms late", h.shots.len(), fronts.len(), usual * 1e3);
            assert!(h.shots.len() > 35 && near as f64 > 0.85 * h.shots.len() as f64, "{near} of {}", h.shots.len());
            assert!(fronts.len() as f64 > 0.75 * h.shots.len() as f64 && fronts.len() <= h.shots.len() + 2, "{} fronts of {}", fronts.len(), h.shots.len());
            assert!((0.02..0.06).contains(&usual), "{usual} s late");
        }
        assert_eq!(listen(&ac, BESIDE, &[4, 5]).pa, listen(&ac, BESIDE, &[4, 5]).pa);
    }
}

/// Six hundred metres ahead the rounds' cracks come first, and the guns'
/// report after them by the difference of the ways, with what the land
/// scatters of the cracks between them; behind there is no crack.
#[test]
fn a_target_hears_the_crack_and_then_the_report() {
    let ac = corsair(MACHINE_GUNS);
    let ahead = Scene { ear: DVec3::new(600.0, 12.0, 48.5), height: 50.0, held: 0.05, seconds: 3.0, ..BESIDE };
    let h = listen(&ac, ahead, &[4, 4, 5]);
    // 600 m in about 0.86 s at the round's speed, and in 1.76 s at the sound's.
    let first = h.pa.iter().position(|p| p.abs() > 0.5).expect("a crack") as f64 / RATE - h.shots[0];
    assert!((0.8..1.0).contains(&first), "the first is heard after {first} s");
    let (crack, between, report) = (rms(span(&h, 1.1, 1.3)), rms(span(&h, 1.6, 2.0)), rms(span(&h, 2.05, 2.3)));
    println!("crack {crack:.2} Pa, between {between:.4} Pa, report {report:.2} Pa");
    assert!(crack > 4.0 * between && report > 1.5 * between && between > 0.002 * crack, "{crack} {between} {report}");
    let behind = listen(&ac, Scene { ear: DVec3::new(-600.0, 12.0, 48.5), ..ahead }, &[4, 4, 5]);
    assert!(rms(span(&behind, 0.3, 2.0)) < 1e-3 && rms(span(&behind, 2.05, 2.3)) > 0.05);
}

/// A burst rolls on after its last shot, from 300 m to 3 km, and the longer
/// the farther; and no two of its cracks are as loud.
#[test]
fn a_far_burst_rolls_on() {
    for armament in [MACHINE_GUNS, CANNON] {
        let ac = corsair(armament);
        let falls = [300.0, 1000.0, 3000.0].map(|far| {
            let end = 0.3 + 1.0 + far / 340.0 + 0.05;
            let h = listen(&ac, Scene { ear: DVec3::new(0.0, far, 48.5), height: 50.0, held: 1.0, seconds: end + 2.6, ..BESIDE }, &[4, 4, 5]);
            let db = |from: f64, to: f64| 20.0 * (rms(span(&h, end + from, end + to)) / rms(span(&h, end - 0.8, end - 0.1))).log10();
            [db(0.15, 0.3), db(0.8, 1.2), db(1.8, 2.4)]
        });
        println!("armament {armament}: {falls:.1?} dB after the last shot");
        for [soon, second, later] in falls {
            assert!((-28.0..-6.0).contains(&soon) && second < soon && later < second, "{falls:?}");
        }
        // The recordings of an A-10 fall by 13 to 27 dB in a second.
        assert!(falls.iter().all(|f| (-36.0..-12.0).contains(&f[1])), "{falls:?}");
        assert!(falls[0][1] - falls[0][0] < falls[2][1] - falls[2][0], "{falls:?}");
    }
    let h = listen(&corsair(MACHINE_GUNS), Scene { ear: DVec3::new(600.0, 15.0, 48.5), height: 50.0, held: 0.6, seconds: 2.0, ..BESIDE }, &[4, 4, 5]);
    let cracks: Vec<f64> = span(&h, 1.3, 1.7).chunks(480).map(|c| c.iter().fold(0.0f64, |a, p| a.max(f64::from(p.abs())))).collect();
    let (most, least) = cracks.iter().fold((0.0f64, f64::MAX), |(a, b), p| (a.max(*p), b.min(*p)));
    println!("the cracks' peaks in 10 ms: {least:.1} to {most:.1} Pa");
    assert!(most > 2.0 * least && least > 0.0);
}

/// Sixty metres over the ground a burst comes back from it, quieter, and
/// then it is still.
#[test]
fn a_burst_ends_with_its_echo() {
    let scene = Scene { ear: DVec3::new(-11.0, 0.0, -3.5), rides: true, height: 150.0, speed: 120.0, held: 0.3, seconds: 4.0 };
    let h = listen(&corsair(CANNON), scene, &[4, 4, 4, 5]);
    let (burst, echo, still) = (rms(span(&h, 0.35, 0.65)), rms(span(&h, 1.3, 1.8)), rms(span(&h, 3.5, 3.9)));
    println!("burst {burst:.2} Pa, echo {echo:.3} Pa, still {still:.5} Pa");
    assert!(echo < 0.3 * burst && echo > 0.005 * burst && still < 0.05 * echo, "{burst} {echo} {still}");
}

/// In the cockpit and from the chase camera the guns stand over the engine,
/// the engine is heard under them, and the output is not driven far into its
/// limit. What a second of it costs is printed.
#[test]
fn the_guns_and_the_engine() {
    let text = text();
    let table = session::sound::table(&text).unwrap().unwrap();
    for armament in [MACHINE_GUNS, CANNON] {
        let ac = corsair(armament);
        let voice = session::sound::aircraft(&ac, &table);
        let earth = &Earth::SMOOTH;
        let spinning = flightlab::trim::trim(&ac, earth, &flightlab::trim::Problem::at_throttle(600.0, 140.0, 1.0)).state;
        let place = combat::field::Place { lat: 0.65, lon: -2.1, heading: 0.0 };
        for (inside, ear) in [(true, DVec3::new(-1.0, 0.0, -0.9)), (false, DVec3::new(-20.0, 0.0, -6.0))] {
            let play = |trigger: bool| {
                let mut c = Combat { targets: Vec::new(), enemies: Vec::new(), chosen: None, ..combat::begin(&ac, earth, &place) };
                let mut synth = Synth::new(RATE);
                let mut volume = Volume::new(RATE);
                let (mut pa, mut out) = (Vec::new(), Vec::new());
                let mut s = spinning;
                let mut spent = 0.0;
                for _ in 0..90 {
                    let next = State { pos: s.pos + s.vel * (4.0 * DT), ..s };
                    c = combat::tick(c, &ac, earth, Flown { before: &s, after: &next }, trigger, 4);
                    s = next;
                    let at = s.pos + s.att * ear;
                    let inputs = session::sound::inputs(&ac, earth, &s, at, inside);
                    let blasts = combat::heard(&c, &ac, earth, &s, &Listener { at, moves: s.vel, speed_of_sound: inputs.speed_of_sound });
                    let voices = sound::mixed(&voice, &sound::Inputs { blasts, ..inputs });
                    let mut block = [0.0f32; 768];
                    let began = std::time::Instant::now();
                    synth.render(&voices, &mut block);
                    spent += began.elapsed().as_secs_f64();
                    pa.extend_from_slice(&block);
                    volume.apply(&mut block, table.gains()[usize::from(inside)]);
                    out.extend_from_slice(&block);
                }
                let half = pa.len() / 2;
                (rms(&pa[half..]), out[half..].to_vec(), spent / 1.44)
            };
            let ((engine, _, quiet), (both, out, busy)) = (play(false), play(true));
            let limited = out.iter().filter(|v| v.abs() > 0.7).count() as f64 / out.len() as f64;
            let over = 20.0 * (both / engine).log10();
            println!("armament {armament}, inside {inside}: engine {engine:.1} Pa, with the guns {both:.1} Pa ({over:.1} dB), {:.1} % limited; {:.1} ms a second, {:.1} with the guns", 100.0 * limited, quiet * 1e3, busy * 1e3);
            assert!((3.0..12.0).contains(&over), "the guns are {over} dB over the engine");
            assert!(limited < 0.05, "{limited} of the samples are limited");
        }
    }
}

/// An enemy's guns are heard from where it is, the player's silent: the
/// blast, and the crack of rounds that pass.
#[test]
fn an_enemys_guns_are_heard() {
    let ac = corsair(MACHINE_GUNS);
    let earth = &Earth::SMOOTH;
    let place = combat::field::Place { lat: 0.65, lon: -2.1, heading: 0.0 };
    let begun = combat::begin(&ac, earth, &place);
    let enemy = begun.enemies[0].state;
    // 300 m ahead of it, 10 m aside, as fast.
    let s = State { pos: enemy.pos + enemy.att * DVec3::new(300.0, 10.0, 0.0), ..enemy };
    let level = |shots: u32| {
        let mut synth = Synth::new(RATE);
        let mut pa = Vec::new();
        for frame in 0..60u32 {
            let steps = u64::from(frame) * 4;
            let now = steps as f64 * DT;
            let fired = if now > 0.1 { shots } else { 0 };
            let c = Combat { steps, fired_at: fired, recent_at: (0..fired).map(|i| 0.1 + 0.01 * f64::from(i)).filter(|t| *t < now).collect(), ..begun.clone() };
            let c = Combat { fired_at: c.recent_at.len() as u32, ..c };
            let blasts = combat::heard(&c, &ac, earth, &s, &Listener { at: s.pos, moves: s.vel, speed_of_sound: 340.0 });
            assert_eq!(blasts.guns.fired, 0.0);
            for _ in 0..(4.0 * DT * RATE / 128.0).ceil() as usize {
                let mut block = [0.0f32; 128];
                synth.render(&Voices { blasts, ..Voices::default() }, &mut block);
                pa.extend_from_slice(&block);
            }
        }
        rms(&pa)
    };
    assert_eq!(level(0), 0.0);
    let heard = level(12);
    println!("{heard:.2} Pa rms");
    assert!(heard > 0.3, "{heard}");
}

/// A synthesiser that begins some seconds after an explosion, as after a
/// reload, does not sound it; one that was there does.
#[test]
fn an_explosion_long_past_is_not_heard() {
    let ac = corsair(MACHINE_GUNS);
    let earth = &Earth::SMOOTH;
    let mut begun = combat::begin(&ac, earth, &combat::field::Place { lat: 0.65, lon: -2.1, heading: 0.0 });
    let s = State::at(sim::geodesy::from_ecef(begun.targets[0].pos + begun.targets[0].pos.normalize() * 100.0), 0.0, 100.0);
    (begun.targets[0].down, begun.enemies) = (Some(1.0), Vec::new());
    let from = |first: u64| {
        let mut synth = Synth::new(RATE);
        let mut pa = Vec::new();
        for steps in (first..first + 500).step_by(4) {
            let c = Combat { steps, ..begun.clone() };
            let blasts = combat::heard(&c, &ac, earth, &s, &Listener { at: s.pos, moves: DVec3::ZERO, speed_of_sound: 340.0 });
            for _ in 0..6 {
                let mut block = [0.0f32; 128];
                synth.render(&Voices { blasts, ..Voices::default() }, &mut block);
                pa.extend_from_slice(&block);
            }
        }
        rms(&pa)
    };
    assert_eq!(from(1000), 0.0);
    assert!(from(200) > 1.0);
}

/// An enemy that comes the other way 40 m to the right, both at 110 m/s:
/// nothing at 1200 m, louder than all else as it passes, and its note
/// falls by the Doppler shift of both. In the cockpit it is quieter than
/// outside.
#[test]
fn an_enemy_that_passes_is_heard() {
    let ac = corsair(MACHINE_GUNS);
    let earth = &Earth::SMOOTH;
    let sounds = session::sound::aircraft(&ac, &session::sound::table(&text()).unwrap().unwrap());
    let place = combat::field::Place { lat: 0.65, lon: -2.1, heading: 0.0 };
    let begun = combat::begin(&ac, earth, &place);
    let post = begun.enemies[0].post;
    let start = |north: f64, east: f64, heading: f64| {
        let at = Geodetic { lat: 0.65 + north / 6.37e6, lon: -2.1 + east / 6.37e6 / 0.65f64.cos(), height: 2000.0 };
        let mut e = combat::enemy::start(&ac, 0, at, heading, 110.0, post, 0.0);
        // Its engine at work.
        let runs = (0..1000).fold(e.state, |s, _| sim::step(&ac, earth, &s, &e.controls, DT));
        e.state = State { pos: e.state.pos, vel: e.state.vel, att: e.state.att, omega: DVec3::ZERO, ..runs };
        e
    };
    let (mut own, mut other) = (start(0.0, 0.0, 0.0).state, start(1500.0, 40.0, std::f64::consts::PI));
    let mut ears = [false, true].map(|inside| (inside, sound::Ears::new(RATE), Vec::new()));
    let steps = 4;
    let (mut pitches, mut first) = (Vec::new(), f64::NAN);
    for frame in 0..(14.0 / (4.0 * DT)) as usize {
        for s in [&mut own, &mut other.state] {
            s.pos += s.vel * (steps as f64 * DT);
        }
        let c = Combat { enemies: vec![other], ..begun.clone() };
        let near = combat::passing(&c, own.pos).map(|(s, level)| {
            let velocity = (s.att.conjugate() * (own.vel - s.vel)).to_array();
            let voices = sound::mixed(&sounds, &sound::Inputs { listener_velocity: velocity, ..session::sound::inputs(&ac, earth, s, own.pos, false) });
            pitches.push(voices.blade_passing);
            if first.is_nan() {
                first = other.state.pos.distance(own.pos);
            }
            sound::Other { voices, level }
        });
        for (inside, ears, out) in &mut ears {
            // The player's own engine does not sound: only the canopy's.
            let silent = sound::Inputs { inside: *inside, density: 1.0, speed_of_sound: 333.0, viscosity: 1.7e-5, ..Default::default() };
            let mut block = [0.0f32; 768];
            ears.render(&sound::voices(&sounds, &silent), &near.unwrap_or_default(), 1.0, &mut block);
            assert!(near.is_some() || frame > 100 || block.iter().all(|x| *x == 0.0));
            out.extend_from_slice(&block);
        }
    }
    let second = |x: &[f32], n: usize| rms(&x[n * 48_000..(n + 1) * 48_000]);
    let levels: Vec<Vec<f64>> = ears.iter().map(|(_, _, out)| (0..14).map(|n| 20.0 * (second(out, n) * sound::synth::FULL_SCALE).max(1e-9).log10()).collect()).collect();
    // Both ways along the line between them; the air is still.
    let (c, v) = (speed_of_sound(earth, own.pos), 110.0);
    let falls = pitches.first().unwrap() / pitches.last().unwrap();
    let want = ((c + v) / (c - v)).powi(2);
    let chase = own.pos + own.att * DVec3::new(-12.0, 0.0, -3.0);
    let mut alone = vec![0.0f32; 48_000];
    Synth::new(RATE).render(&sound::mixed(&sounds, &session::sound::inputs(&ac, earth, &own, chase, false)), &mut alone);
    let own_level = 20.0 * rms(&alone[24_000..]).log10();
    println!("heard from {first:.0} m; the player's own {own_level:.0} dB from behind it; outside {:.0?} dB, inside {:.0?} dB; the note falls {falls:.2} times, {want:.2} by Doppler", levels[0], levels[1]);
    assert!((1150.0..1200.0).contains(&first));
    assert!((falls / want - 1.0).abs() < 0.03);
    let loudest = |x: &[f64]| (0..14).max_by(|&a, &b| x[a].total_cmp(&x[b])).unwrap();
    assert!((6..=7).contains(&loudest(&levels[0])));
    assert!(levels[0][6] > levels[0][3] + 12.0 && levels[1][6] < levels[0][6] - 3.0);
    // Heard over the player's own, not over all.
    assert!((3.0..15.0).contains(&(own_level - levels[0][6])));
    // It is gone at the end, to the last sample.
    assert!(ears.iter().all(|(_, _, out)| out[out.len() - 4800..].iter().all(|x| x.abs() < 1e-5)));
}

fn speed_of_sound(earth: &Earth, at: DVec3) -> f64 {
    earth.weather.air(sim::geodesy::from_ecef(at).height).speed_of_sound
}
