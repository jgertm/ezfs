//! The pilot's eyes under load (`session::eyes`), held to the published
//! figures, and flown: what a hard turn, a push, a gust and a landing do to
//! the sight, through the page's own frame step.

use geodesy::gravity::{ROTATION, normal_gravity};
use session::eyes::{Eyes, Sight, load};
use session::flight::{self, Flight};
use session::pilot::{World, frame};
use sim::atmosphere::{G0, Turbulence, Weather};
use sim::{Aircraft, DT, Earth};

const FLEET: [&str; 10] = ["f4u", "t38a", "pc21", "c172sp", "pa28", "sr22", "b738", "crj7", "r22", "bf109"];

fn aircraft(id: &str) -> Aircraft {
    let path = format!("assets/aircraft/{id}/flight.json");
    Aircraft::from_json(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

fn site() -> session::airport::Site {
    session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap().site("31").unwrap()
}

/// From 1 g to `g` at `onset` g a second, and then `held` seconds there: the
/// time from the start until `done`, s.
fn centrifuge(help: f64, g: f64, onset: f64, held: f64, done: impl Fn(&Sight) -> bool) -> Option<f64> {
    let over = (g - 1.0).abs() / onset + held;
    let mut eyes = Eyes::default();
    (0..(over / DT) as usize).find_map(|n| {
        let time = n as f64 * DT;
        eyes = eyes.after(1.0 + (g - 1.0).signum() * (onset * time).min((g - 1.0).abs()), help, DT);
        done(&eyes.sight()).then_some(time)
    })
}

fn dims(s: &Sight) -> bool {
    s.grey > 0.25
}

fn blacks_out(s: &Sight) -> bool {
    s.dark > 0.95
}

/// The least load that does it, g, held for 15 s, as a centrifuge finds it.
fn threshold(help: f64, onset: f64, done: fn(&Sight) -> bool) -> f64 {
    (20..120).map(|n| f64::from(n) / 10.0).find(|&g| centrifuge(help, g, onset, 15.0, done).is_some()).unwrap()
}

#[test]
fn a_relaxed_pilot_is_that_of_the_centrifuges() {
    // FAA AC 91-61, table 1: 1000 people, about 1 g a second.
    let (dim, black) = (threshold(0.0, 1.0, dims), threshold(0.0, 1.0, blacks_out));
    // DOT/FAA/AM-23/6, table I: gripping, 5.6 g gradual. The
    // load that a slow rise comes to when it is black.
    let slow = 1.0 + 0.1 * centrifuge(0.0, 12.0, 0.1, 0.0, blacks_out).unwrap();
    println!("dims at {dim:.1} g (AC 91-61: 4.1), black at {black:.1} g (4.7); at 0.1 g/s black at {slow:.1} g (AM-23/6: 5.6)");
    assert!((dim - 4.1).abs() <= 0.2 && (black - 4.7).abs() <= 0.2, "{dim} {black}");
    assert!((slow - 5.6).abs() <= 0.2, "{slow}");
    // The sight goes before consciousness does: at 7 g and more in 9.65 s on
    // average, and never sooner than 5 s (Whinnery and Forster, "The +Gz-induced
    // loss of consciousness curve", Extreme Physiology & Medicine 2:19, 2013).
    for (g, onset) in [(7.0, 1.0), (7.0, 4.0), (9.0, 1.0), (9.0, 6.0)] {
        let time = centrifuge(0.0, g, onset, 15.0, blacks_out).unwrap();
        println!("{g} g at {onset} g/s: black after {time:.1} s");
        assert!((4.5..9.65).contains(&time), "{g} g at {onset} g/s: {time}");
    }
}

/// When a held load dims, narrows and blacks out the view of each pilot.
#[test]
fn each_pilot_bears_what_their_file_says() {
    for id in FLEET {
        let help = aircraft(id).description.pilot.bears;
        let time = |g: f64, done: fn(&Sight) -> bool| centrifuge(help, g, 3.0, 30.0, done).map_or("-".into(), |t| format!("{t:.1}"));
        let row: Vec<String> = [4.0, 5.0, 6.0, 7.0, 8.0].iter().map(|&g| format!("{g} g: {} {} {}", time(g, dims), time(g, |s| s.tunnel > 0.5), time(g, blacks_out))).collect();
        println!("{id} +{help}: dims, tunnel, black after s: {}", row.join("; "));
        // The reflex has more time on the way to a greater load.
        let more = threshold(help, 1.0, blacks_out) - 4.7 - help;
        assert!((-0.1..0.6).contains(&more), "{id}: {more}");
    }
    // The Corsair's normal hard turn costs some colour, and no more.
    let f4u = aircraft("f4u").description.pilot.bears;
    let most = |g: f64| {
        let (mut eyes, mut most) = (Eyes::default(), [0.0f64; 2]);
        for n in 0..(30.0 / DT) as usize {
            eyes = eyes.after((1.0 + 3.0 * n as f64 * DT).min(g), f4u, DT);
            most = [most[0].max(eyes.sight().grey), most[1].max(eyes.sight().tunnel)];
        }
        most
    };
    let [[grey, _], [greyer, narrow]] = [4.5, 5.0].map(most);
    println!("f4u at most: 4.5 g {grey:.2} grey; 5 g {greyer:.2} grey, {narrow:.2} narrow");
    assert!(grey < 0.1 && (0.2..0.8).contains(&greyer) && narrow < 0.1);
}

#[test]
fn a_short_peak_does_nothing_and_the_sight_comes_back() {
    let peak = (0..(1.5 / DT) as usize).fold(Eyes::default(), |e, _| e.after(9.0, 0.0, DT));
    assert!(peak.sight().grey < 0.01 && peak.sight().tunnel == 0.0, "{:?}", peak.sight());
    let mut eyes = (0..(10.0 / DT) as usize).fold(Eyes::default(), |e, _| e.after(8.0, 0.0, DT));
    assert_eq!(eyes.sight(), Sight { grey: 1.0, tunnel: 1.0, dark: 1.0, red: 0.0 });
    let mut last = eyes.sight();
    let clear = (0..).find(|_| {
        eyes = eyes.after(1.0, 0.0, DT);
        let now = eyes.sight();
        assert!(now.dark <= last.dark && now.tunnel <= last.tunnel && now.grey <= last.grey);
        last = now;
        now.is_clear()
    });
    let clear = clear.unwrap() as f64 * DT;
    println!("clear {clear:.1} s after the release");
    assert!((1.0..5.0).contains(&clear));
}

/// AC 91-61, paragraph 7c: reddening from -2 to -3 g, and -5 g for 5 s is the
/// most that people bear.
#[test]
fn a_push_reddens() {
    let red = |g: f64| centrifuge(0.0, g, 3.0, 30.0, |s| s.red > 0.5);
    println!("red after s: -2 g {:?}, -2.5 g {:?}, -3 g {:?}, -5 g {:?}", red(-2.0), red(-2.5), red(-3.0), red(-5.0));
    assert!(red(-1.0).is_none() && red(-2.0).is_none());
    assert!(red(-3.0).unwrap() < 7.0 && red(-5.0).unwrap() < 5.0);
}

/// The load at the eye is what the eye's own motion says: its velocity from
/// step to step, less gravity.
#[test]
fn the_load_is_that_of_the_pilots_seat() {
    let (ac, site) = (aircraft("t38a"), site());
    let earth = Earth::SMOOTH;
    let mut f = Flight::in_air(&ac, &earth, &site);
    f.state.vel *= 1.6;
    let mut worst = 0.0f64;
    let mut apart = 0.0f64;
    for n in 0..500 {
        let c = sim::Controls { pitch: if n < 60 { 0.0 } else { 0.9 * (n as f64 * DT * 6.0).sin() }, roll: 0.4, ..f.controls };
        let next = sim::step(&ac, &earth, &f.state, &c, DT);
        let r = ac.description.pilot.eye - ac.cg;
        let moves = |s: &sim::State| s.vel + s.att * s.omega.cross(r);
        let a = (moves(&next) - moves(&f.state)) / DT;
        let felt = f.state.att.conjugate() * (a - normal_gravity(f.state.pos) + 2.0 * ROTATION.cross(f.state.vel));
        worst = worst.max((load(&ac, &next) + felt.z / G0).abs());
        apart = apart.max((load(&ac, &next) - next.load_factor).abs());
        f.state = next;
    }
    println!("within {worst:.3} g of the eye's motion; the seat is up to {apart:.2} g from the centre of gravity");
    assert!(worst < 0.05 && apart > 0.1, "{worst} {apart}");
}

/// A held pull and then a push, by the keys, at a rate of frames.
fn pulled(ac: &Aircraft, rate: f64) -> Vec<(f64, Sight)> {
    let (earth, site) = (Earth::SMOOTH, site());
    let mut f = Flight::in_air(ac, &earth, &site);
    f.state.vel *= 2.6;
    f.controls.throttle = 1.0;
    f.controls.gear = 1.0;
    f.state.gear = 1.0;
    (0..(10.0 * rate) as usize)
        .map(|n| {
            let time = n as f64 / rate;
            let held = if time < 1.0 { None } else if time < 6.0 { Some("KeyS") } else { Some("KeyW") };
            let keys: input::Keys = held.into_iter().map(str::to_string).collect();
            f = flight::tick(ac, &earth, &f, &input::Inputs::new(&keys, &Default::default()), 1.0 / rate);
            (f.state.load_factor, f.eyes.sight())
        })
        .collect()
}

#[test]
fn a_held_pull_is_the_same_at_each_frame_rate() {
    let ac = aircraft("t38a");
    let flown = [30.0, 60.0, 144.0].map(|rate| (rate, pulled(&ac, rate)));
    let most = |of: fn(&Sight) -> f64, s: &[(f64, Sight)]| s.iter().map(|(_, s)| of(s)).fold(0.0, f64::max);
    for (rate, s) in &flown {
        println!("{rate} Hz: most {:.1} g, grey {:.2}, tunnel {:.2}, dark {:.2}", s.iter().map(|x| x.0).fold(0.0, f64::max), most(|s| s.grey, s), most(|s| s.tunnel, s), most(|s| s.dark, s));
        assert!(most(|s| s.grey, s) > 0.3);
    }
    for tenth in 0..99 {
        let [a, b, c] = [0, 1, 2].map(|i| flown[i].1[(f64::from(tenth) / 10.0 * flown[i].0) as usize].1);
        for (p, q) in [(a, b), (b, c)] {
            assert!((p.grey - q.grey).abs() < 0.1 && (p.tunnel - q.tunnel).abs() < 0.1 && (p.dark - q.dark).abs() < 0.1, "at {tenth} tenths: {p:?} {q:?}");
        }
    }
}

/// Severe turbulence, and a hard touchdown, leave the picture as it is.
#[test]
fn a_gust_and_a_touchdown_do_not_show() {
    let site = site();
    laps::parallel::map_singly(&FLEET, |_, id| {
        let ac = aircraft(id);
        let weather = Weather { wind: Weather::wind_from(1.0, 15.0), turbulence: Turbulence::Severe, ..Weather::STANDARD };
        let earth = Earth { weather, utc: Some(1_776_718_800.0), ..Earth::SMOOTH };
        let world = World { aircraft: &ac, earth: &earth, site: &site };
        let (mut f, mut most) = (Flight::in_air(&ac, &earth, &site), 0.0f64);
        f = flight::apply(&ac, &earth, &site, &f, input::Command::ToggleAutopilot);
        for _ in 0..60 * 60 {
            f = frame(&world, &f, &input::Keys::new());
            most = most.max((f.state.load_factor - 1.0).abs());
            assert!(f.eyes.sight().is_clear(), "{id}: {:?} at {:.1} s", f.eyes.sight(), f.state.time);
        }
        // From 1 m up, sinking at 3 m/s: the limit of 14 CFR 23.473 and 25.473.
        let mut f = Flight::on_runway(&ac, &Earth::SMOOTH, &site);
        let up = f.state.pos.normalize();
        let ahead = f.state.att * glam::DVec3::X;
        f.state.pos += up;
        f.state.vel = ahead * flight::approach_speed(&ac) - up * 3.0;
        let world = World { earth: &Earth::SMOOTH, ..world };
        let mut hit = 0.0f64;
        for _ in 0..180 {
            f = frame(&world, &f, &input::Keys::new());
            hit = hit.max(f.state.load_factor);
            assert!(f.eyes.sight().is_clear(), "{id} lands: {:?}", f.eyes.sight());
        }
        println!("{id}: up to {most:.1} g off in severe turbulence, {hit:.1} g at touchdown");
    });
}
