//! Flights of the R22 from the lift-off to a landing without power, by a
//! pilot who sees the attitude and the speed (`flightlab::hover`).

use flightlab::hover::{Lift, Pilot, Wish, turns};
use sim::steady::{Hold, steady};
use sim::{Aircraft, Controls, Earth, Geodetic, Part, State, Telemetry};

const KNOT: f64 = 0.514444;

/// The height of the centre of gravity of an R22 that stands, m.
const STANDS: f64 = 1.2;

fn r22() -> Aircraft {
    flightlab::load("assets/aircraft/r22/flight.json")
}

const EARTH: Earth = Earth { loads_break: true, ..Earth::SMOOTH };

/// Steady at a height, m, and a speed, m/s: level, or climbing at that rate.
fn start(ac: &Aircraft, height: f64, speed: f64, climb: f64) -> (State, Controls) {
    let site = Geodetic { height, ..flightlab::site() };
    steady(ac, &Earth::SMOOTH, &State::at(site, 0.0, 0.0), &Controls::default(), [speed, 0.0], Hold::Climb(climb)).unwrap()
}

/// Flies on for a time, s, with what the pilot does at a time; and prints it.
fn flown(ac: &Aircraft, earth: &Earth, s: State, seconds: f64, mut pilot: impl FnMut(f64, &State, &Telemetry) -> Controls) -> State {
    let (t0, mut next) = (s.time, 0.0);
    flightlab::fly(ac, earth, s, seconds, 1, |s, t| {
        let now = s.time - t0;
        let c = pilot(now, s, t);
        if now >= next {
            next += seconds / 20.0;
            println!(
                "  {now:5.1} s: {:6.1} m, {:5.1} m/s, climb {:6.2}, pitch {:5.1} roll {:6.1} heading {:5.1}, rotor {:5.1} %, collective {:.2} cyclic {:5.2} {:5.2} pedals {:5.2}, {:4.2} g",
                t.height, t.ground_speed, t.vertical_speed, t.pitch.to_degrees(), t.roll.to_degrees(), t.heading.to_degrees(), percent(ac, s), c.throttle, c.pitch, c.roll, c.yaw, s.load_factor
            );
        }
        c
    })
    .0
}

/// The rotor's speed, % of 510 RPM.
fn percent(ac: &Aircraft, s: &State) -> f64 {
    104.0 * turns(ac, s)
}

fn seen(ac: &Aircraft, s: &State) -> Telemetry {
    sim::telemetry(ac, &EARTH, s)
}

#[test]
fn it_flies_a_circuit_from_lift_off_to_touchdown() {
    let ac = r22();
    let s = State::parked(&ac, &EARTH, flightlab::site().lat, flightlab::site().lon, 0.0);
    let trim = &ac.takeoff_trim;
    let mut p = Pilot::new(&Controls { pitch: trim.pitch, roll: trim.roll.unwrap(), yaw: trim.yaw.unwrap(), throttle: 0.3, ..Controls::held() }, &seen(&ac, &s));
    let mut fly = |s: State, seconds: f64, wish: &dyn Fn(f64, &Telemetry) -> Wish| flown(&ac, &EARTH, s, seconds, |now, s, t| p.fly(&wish(now, t), s, t));
    let hold = |height: f64, t: &Telemetry, most: f64| Lift::Climb((0.6 * (height + STANDS - t.height)).clamp(-most, most));
    println!("lift-off to a hover at 2 m");
    let s = fly(s, 15.0, &|_, t| Wish { speed: [0.0; 2], heading: 0.0, lift: hold(2.0, t, 0.6) });
    let t = seen(&ac, &s);
    assert!((t.height - STANDS - 2.0).abs() < 0.3 && t.ground_speed < 0.5, "{} m, {} m/s", t.height, t.ground_speed);
    println!("a turn on the spot");
    let s = fly(s, 25.0, &|now, t| Wish { speed: [0.0; 2], heading: (now * 0.35).min(std::f64::consts::TAU), lift: hold(2.0, t, 0.6) });
    let t = seen(&ac, &s);
    assert!(t.heading.cos() > 0.99 && t.ground_speed < 0.7 && (t.height - STANDS - 2.0).abs() < 0.5, "{} rad, {} m/s, {} m", t.heading, t.ground_speed, t.height);
    println!("away and up to 60 kt");
    let s = fly(s, 45.0, &|now, t| Wish { speed: [(1.2 * now).min(60.0 * KNOT), 0.0], heading: 0.0, lift: hold(100.0, t, 4.0) });
    let t = seen(&ac, &s);
    assert!((t.ground_speed - 60.0 * KNOT).abs() < 1.5 && (t.height - 101.2).abs() < 4.0, "{} m/s, {} m", t.ground_speed, t.height);
    println!("a quick stop");
    let s = fly(s, 25.0, &|now, t| Wish { speed: [(60.0 * KNOT - 2.0 * now).max(0.0), 0.0], heading: 0.0, lift: hold(100.0, t, 2.0) });
    let t = seen(&ac, &s);
    assert!(t.ground_speed < 1.5 && (t.height - 101.2).abs() < 8.0, "{} m/s, {} m", t.ground_speed, t.height);
    println!("down");
    let s = fly(s, 75.0, &|_, t| Wish { speed: [0.0; 2], heading: 0.0, lift: Lift::Climb(-(0.25 * (t.height - STANDS)).clamp(0.3, 1.5)) });
    let t = seen(&ac, &s);
    assert!(t.height < STANDS + 0.1 && !s.crashed && s.damage.is_whole(), "{} m", t.height);
    assert!((percent(&ac, &s) - 104.0).abs() < 1.5, "{}", percent(&ac, &s));
}

/// A landing without power, as the FAA's Helicopter Flying Handbook has it:
/// down at 60 kt with the collective low, a flare that trades the speed for
/// the sink, level near the ground, and the collective for what is left.
struct Down<'a> {
    ac: &'a Aircraft,
    pilot: Pilot,
    /// The collective of the flight before, and how long it stays there, s.
    from: f64,
    late: f64,
    stage: u8,
    /// The attitude that the pilot is going through, rad.
    aim: f64,
}

impl Down<'_> {
    fn new<'a>(ac: &'a Aircraft, (s, c): &(State, Controls), late: f64) -> Down<'a> {
        let t = sim::telemetry(ac, &Earth::SMOOTH, s);
        Down { ac, pilot: Pilot::new(c, &t), from: c.throttle, late, stage: 0, aim: t.pitch }
    }

    fn fly(&mut self, now: f64, s: &State, t: &sim::Telemetry) -> Controls {
        let p = &mut self.pilot;
        let height = t.height - STANDS;
        let turn = -t.heading.sin();
        if self.stage == 0 && height < 17.0 {
            (self.stage, self.aim) = (1, t.pitch);
        }
        if self.stage == 1 && (t.ground_speed < 7.0 || height < 1.5) {
            self.stage = 2;
        }
        // The collective keeps the rotor within its limits.
        let low = (0.02 + 2.0 * (turns(self.ac, s) - 1.0)).clamp(0.0, 0.2);
        let c = match self.stage {
            0 => {
                let lift = if now < self.late { self.from } else { low };
                p.fly(&Wish { speed: [60.0 * KNOT, 0.0], heading: 0.0, lift: Lift::Collective(lift) }, s, t)
            }
            stage => {
                // The sink goes with the height, the flare with the sink.
                let sink = if stage == 1 { -(0.5 * (height - 1.0)).clamp(0.5, 9.0) } else { -(0.6 * height).clamp(0.3, 2.0) };
                let error = sink - t.vertical_speed;
                let (lean, lift) = if stage == 1 { ((0.17 + 0.05 * error).clamp(0.05, 0.3), low) } else { (0.05, (0.35 + 0.3 * error).clamp(0.0, 1.0)) };
                self.aim += (lean - self.aim).clamp(-0.3 * sim::DT, 0.2 * sim::DT);
                // Down, it slides to rest with the collective lowered.
                p.collective(if height < 0.05 { 0.0 } else { lift });
                p.attitude(self.aim, 0.0, turn, s, t)
            }
        };
        Controls { cutoff: true, ..c }
    }
}

#[test]
fn it_lands_without_power() {
    let ac = r22();
    for (kt, late) in [(60.0, 0.5), (60.0, 2.0), (85.0, 0.5), (85.0, 2.0)] {
        println!("the engine stops at {kt} kt, the collective goes down {late} s after");
        let begin = start(&ac, 200.0, kt * KNOT, 0.0);
        let mut d = Down::new(&ac, &begin, late);
        let (mut least, mut most, mut touch) = (200.0f64, 0.0f64, None);
        let end = flown(&ac, &EARTH, begin.0, 60.0, |now, s, t| {
            if touch.is_none() {
                (least, most) = (least.min(percent(&ac, s)), most.max(percent(&ac, s)));
                touch = (t.height < STANDS + 0.02).then_some((t.vertical_speed, t.ground_speed, t.pitch.to_degrees()));
            }
            d.fly(now, s, t)
        });
        println!("rotor {least:.0} to {most:.0} %, touches at {touch:.1?} m/s, m/s, degrees");
        assert!(!end.crashed && end.damage.worn.iter().all(|w| *w < 0.05) && touch.is_some_and(|(sink, ..)| sink > -3.0), "{touch:?} {:?}", end.damage);
        // poh:2-2: 90 to 110 % without power, once it glides.
        assert!(least > 74.0 && most < 116.0, "{least} {most}");
    }
}

/// The collective held where it was: the blades stall, and lowering it then
/// brings nothing back (ntsb; FAA Helicopter Flying Handbook, chapter 11).
#[test]
fn a_rotor_left_too_slow_stalls_for_good() {
    let ac = r22();
    let (s, c) = start(&ac, 400.0, 53.0 * KNOT, 5.0);
    let mut p = Pilot::new(&c, &seen(&ac, &s));
    let mut fly = |s, seconds, at: f64| flown(&ac, &EARTH, s, seconds, |_, s, t| Controls { cutoff: true, ..p.fly(&Wish { speed: [53.0 * KNOT, 0.0], heading: 0.0, lift: Lift::Collective(at) }, s, t) });
    let s = fly(s, 6.0, c.throttle);
    assert!(percent(&ac, &s) < 60.0, "{}", percent(&ac, &s));
    let s = fly(s, 8.0, 0.0);
    assert!(percent(&ac, &s) < 60.0, "{}", percent(&ac, &s));
}

#[test]
fn a_steep_descent_on_power_falls_into_its_own_wake() {
    let ac = r22();
    let (s, c) = start(&ac, 900.0, 0.0, 0.0);
    let mut p = Pilot::new(&c, &seen(&ac, &s));
    let mut fly = |s, seconds, speed: f64, more: f64| {
        flown(&ac, &EARTH, s, seconds, |_, s, t| p.fly(&Wish { speed: [speed, 0.0], heading: 0.0, lift: Lift::Collective(c.throttle + more) }, s, t))
    };
    println!("the collective a little down");
    let s = fly(s, 25.0, 0.0, -0.06);
    let sinks = seen(&ac, &s).vertical_speed;
    assert!(sinks < -7.0, "{sinks}");
    println!("up again, past where it hovered");
    let up = fly(s, 6.0, 0.0, 0.08);
    let still = seen(&ac, &up).vertical_speed;
    assert!(still < -5.0, "{still}");
    println!("forward out of it");
    let out = fly(s, 14.0, 25.0, 0.0);
    let after = seen(&ac, &out).vertical_speed;
    assert!(after > -2.0, "{after}");
}

/// A push to low g rolls it to the right, for the tail rotor still pushes; a
/// pilot who holds left cyclic against that breaks the mast, and one who loads
/// the rotor as soon as it feels light does not (ntsb).
#[test]
fn a_push_over_and_left_cyclic_break_the_mast() {
    let ac = r22();
    let (s, c) = start(&ac, 600.0, 45.0, 0.0);
    let fly = |loads: bool| {
        let (mut least, mut rolled) = (1.0f64, 0.0f64);
        let end = flown(&ac, &EARTH, s, 5.0, |now, s, t| {
            least = least.min(s.load_factor);
            rolled = rolled.max(if now < 2.0 { t.roll } else { 0.0 });
            let push = if now < 0.6 { 0.5 } else if now < if loads { 1.4 } else { 9.0 } { -0.5 } else { 0.5 - 0.6 * s.omega.y };
            let side = if now < 1.8 { c.roll } else if !loads { -1.0 } else if now < 2.6 { c.roll } else { c.roll - 0.5 * t.roll - 0.3 * s.omega.x };
            Controls { pitch: (c.pitch + push).clamp(-1.0, 1.0), roll: side.clamp(-1.0, 1.0), ..c }
        });
        (end.damage.gone(Part::MainRotor), least, rolled.to_degrees())
    };
    let (broke, least, _) = fly(false);
    assert!(broke && least < 0.3, "{broke} {least}");
    let (broke, ..) = fly(true);
    assert!(!broke);
}

/// 14 CFR 27.143(c) as certified: control of the heading in a wind of 17 kt
/// from any side, at sea level and the greatest weight.
#[test]
fn the_pedals_hold_it_in_a_wind_of_17_knots() {
    let ac = r22();
    let mut held = [0.0f64; 2];
    for from in (0..360).step_by(30) {
        let angle = f64::from(from).to_radians();
        let speed = [17.0 * KNOT * angle.cos(), 17.0 * KNOT * angle.sin()];
        let site = Geodetic { height: 100.0, ..flightlab::site() };
        // Moving through still air is the wind from that side.
        let (_, c) = steady(&ac, &Earth::SMOOTH, &State::at(site, 0.0, 0.0), &Controls::default(), speed, Hold::Climb(0.0)).unwrap_or_else(|| panic!("no flight from {from}"));
        println!("from {from:3}: pedals {:5.2}, cyclic {:5.2} {:5.2}, collective {:.2}", c.yaw, c.pitch, c.roll, c.throttle);
        held = [held[0].min(c.yaw), held[1].max(c.yaw)];
        assert!(c.yaw.abs() < 0.9 && c.pitch.abs() < 0.9 && c.roll.abs() < 0.9);
    }
    // The wind matters: the tail rotor works harder with it from one side.
    assert!(held[1] - held[0] > 0.2, "{held:?}");
}

/// Sideways into a skid that catches: past a small angle the lift turns it
/// over, whatever the cyclic does (FAA Helicopter Flying Handbook, chapter 11).
#[test]
fn it_rolls_over_a_skid_that_catches() {
    let ac = r22();
    let trim = &ac.takeoff_trim;
    let fly = |down_at: f64| {
        let s = State::parked(&ac, &EARTH, flightlab::site().lat, flightlab::site().lon, 0.0);
        let mut tipped = None;
        let mut most = 0.0f64;
        let end = flown(&ac, &EARTH, s, 8.0, |now, _, t| {
            most = most.max(t.roll.to_degrees());
            if t.roll.to_degrees() > down_at { tipped = tipped.or(Some(now)); }
            let lift = if tipped.is_some() { 0.0 } else { (0.12 * now).min(0.36) };
            Controls { pitch: trim.pitch, roll: if tipped.is_some() { -0.5 } else { 0.9 }, yaw: trim.yaw.unwrap(), throttle: lift, ..Controls::held() }
        });
        (end, most)
    };
    println!("the collective lowered at 3 degrees");
    let (end, most) = fly(3.0);
    assert!(!end.crashed && most > 3.0, "{most}");
    println!("not lowered until 40");
    let (end, most) = fly(40.0);
    assert!(end.crashed, "{most}");
}

/// The rotor, its freewheel and its governor through a pull of the collective
/// and an engine that stops, with the simulation's step beside one half as
/// long, and with one two and a half times as long, which still settles.
#[test]
fn the_rotors_speed_does_not_hang_on_the_step() {
    let ac = r22();
    let (s, c) = start(&ac, 300.0, 25.0, 0.0);
    let run = |dt: f64| -> Vec<f64> {
        let mut s = s;
        let mut seen = Vec::new();
        for i in 0..(9.0 / dt).round() as usize {
            let now = i as f64 * dt;
            let throttle = if now > 1.0 && now < 4.0 { c.throttle + 0.08 } else { c.throttle };
            let stopped = now > 6.0;
            s = sim::step(&ac, &Earth::SMOOTH, &s, &Controls { throttle: if stopped { 0.0 } else { throttle }, cutoff: stopped, ..c }, dt);
            if (i + 1) % (1.0 / dt).round() as usize == 0 {
                seen.push(percent(&ac, &s));
            }
        }
        seen
    };
    let exact = run(0.5 * sim::DT);
    println!("{exact:5.1?}");
    assert!(exact[..6].iter().all(|p| (p - 104.0).abs() < 2.0));
    for (times, apart) in [(1.0, 0.1), (2.5, 2.0)] {
        let now = run(times * sim::DT);
        let worst = now.iter().zip(&exact).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        println!("{times} steps in one: {worst:.2} % apart");
        assert!(now.len() == exact.len() && worst < apart, "{times}: {now:5.1?}");
    }
}

/// What the engine burns leaves the tanks, and the loss of any part leaves a
/// flight that ends on the ground and not in numbers without an end.
#[test]
fn it_burns_its_fuel_and_flies_without_any_part() {
    let ac = r22();
    let (s, c) = start(&ac, 300.0, 70.0 * KNOT, 0.0);
    let (_, burnt) = (0..(20.0 / sim::DT) as usize).fold((s, 0.0), |(s, burnt), _| {
        let flow = sim::powerplant(&ac, &EARTH, &s, &c).fuel_flow;
        let next = sim::step(&ac, &EARTH, &s, &c, sim::DT);
        let used: f64 = next.used.iter().sum();
        let burnt = burnt + flow * sim::DT;
        assert!((used - burnt).abs() < 1e-3 * burnt.max(0.01), "{used} kg of {burnt}");
        (next, burnt)
    });
    assert!(burnt > 0.05, "{burnt} kg");
    laps::parallel::map(&Part::ALL, |_, &part| {
        let broken = State { damage: s.damage.struck(&ac, part, 1.0), ..s };
        let end = (0..(60.0 / sim::DT) as usize).fold(broken, |s, _| {
            let next = sim::step(&ac, &EARTH, &s, &c, sim::DT);
            assert!(next.vel.length() < 200.0 && next.omega.length() < 60.0, "{part:?}: {next:?}");
            next
        });
        assert!(part != Part::MainRotor || end.crashed, "it stays up without its rotor");
    });
}
