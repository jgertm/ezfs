//! Whether a person can hover a helicopter with a thumb or with keys: a
//! pilot who sees late and moves roughly, through the page's own input path.

use std::collections::VecDeque;

use glam::DVec2;
use input::{Inputs, Keys, Pad, Saved, Tracking};
use session::flight::{self, Flight};
use sim::damage::Part;
use sim::steady::{Hold, steady};
use sim::{Aircraft, Controls, Earth, Geodetic, State};

const FRAME: f64 = 1.0 / 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hands { Pad, Keys }

#[derive(Clone, Copy, Debug)]
struct Help {
    /// The cyclic and the pedals rest where the hover holds them.
    rest: bool,
    wind: f64,
    /// Frames until the pilot acts on what is seen.
    late: usize,
}

#[derive(Clone, Copy, Debug)]
struct Skill { p: f64, d: f64, v: f64 }

#[derive(Clone, Copy, Debug)]
struct Outcome { drift: f64, lost: Option<f64> }

fn hover(ac: &Aircraft, hands: Hands, help: Help, skill: Skill, seconds: f64) -> Outcome {
    let mut earth = Earth { loads_break: true, ..Earth::SMOOTH };
    earth.weather.wind = glam::DVec3::new(-help.wind, 0.0, 0.0);
    if help.wind > 0.0 { earth.utc = Some(1.75e9); }
    let site = Geodetic { height: 4.0, ..flightlab::site() };
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    let (state, c) = steady(ac, &Earth { utc: None, ..earth }, &State::at(site, 0.0, 0.0), &Controls::default(), [0.0; 2], Hold::Climb(0.0)).unwrap();
    let start = Flight { state, ..Flight::in_air(ac, &Earth::SMOOTH, &airport.site("31").unwrap()) };
    let mut f = session::rotorcraft::settled(start, Some((state, c)));
    if !help.rest {
        f.controls.trim = 0.0;
        f.controls.roll_trim = 0.0;
        f.controls.yaw_trim = 0.0;
    }
    let origin = sim::geodesy::local(state.pos);
    let mut tracking = Tracking::default();
    let mut seen: VecDeque<[f64; 10]> = VecDeque::new();
    let (mut sum_v, mut push) = (DVec2::ZERO, [0.0f64; 3]);
    let (mut drift, mut lost) = (0.0f64, None);
    let mut keys = Keys::new();
    let mut held = [0i32; 4];
    let mut next_key = 0;
    let n = (seconds / FRAME) as usize;
    for i in 0..n {
        let t = sim::telemetry(ac, &earth, &f.state);
        let off = origin.frame.conjugate() * (f.state.pos - state.pos);
        let v = origin.frame.conjugate() * f.state.vel;
        seen.push_back([off.x, off.y, v.x, v.y, t.pitch, t.roll, f.state.omega.y, f.state.omega.x, t.heading.sin(), f.state.omega.z]);
        if seen.len() > help.late { seen.pop_front(); }
        let s = seen[0];
        let height = t.height;
        let climb = t.vertical_speed;
        drift = drift.max(off.x.hypot(off.y));
        if f.state.crashed || t.pitch.abs() > 0.7 || t.roll.abs() > 0.7 || off.x.hypot(off.y) > 60.0 || f.state.damage.gone(Part::MainRotor) || height > 40.0 {
            lost = Some(i as f64 * FRAME);
            break;
        }
        // Where to go, then how to lean, then the hand.
        let want = DVec2::new((-0.25 * s[0]).clamp(-1.5, 1.5) - s[2], (-0.25 * s[1]).clamp(-1.5, 1.5) - s[3]);
        sum_v = (sum_v + want * FRAME).clamp(DVec2::splat(-8.0), DVec2::splat(8.0));
        let lean = (want * skill.v + sum_v * skill.v * 0.15).clamp(DVec2::splat(-0.2), DVec2::splat(0.2));
        let time = i as f64 * FRAME;
        let shake = |k: f64| 0.03 * ((time * 5.3 + k).sin() + (time * 8.1 + 2.0 * k).sin() + (time * 2.9 + 3.0 * k).sin()) / 1.2;
        let ask = [
            skill.p * (-lean.x - s[4]) - skill.d * s[6],
            skill.p * (lean.y - s[5]) - skill.d * s[7],
            1.2 * -s[8] - 0.6 * s[9],
        ];
        for k in 0..3 { push[k] += (ask[k] - push[k]) * (FRAME / 0.1); }
        let mut lift = 0;
        if i % 18 < 5 {
            let wish = (0.4 * (4.0 - height)).clamp(-0.6, 0.6) - climb;
            lift = if wish > 0.25 { 1 } else if wish < -0.25 { -1 } else { 0 };
        }
        let bias = if help.rest { [0.0; 3] } else { [c.pitch, c.roll, c.yaw] };
        let say = [push[0] + bias[0], push[1] + bias[1], push[2] + bias[2]];
        let pad = match hands {
            Hands::Pad => {
                let tr = say[2] + shake(4.0) * 0.3;
                let mut buttons = vec![0.0; 17];
                buttons[6] = (-tr).clamp(0.0, 1.0);
                buttons[7] = tr.clamp(0.0, 1.0);
                if lift != 0 { buttons[if lift > 0 { 5 } else { 4 }] = 1.0; }
                Some(Pad { mapping: "standard".into(), buttons, axes: vec![(say[1] + shake(0.0)).clamp(-1.0, 1.0), (say[0] + shake(1.0)).clamp(-1.0, 1.0), 0.0, 0.0], ..Default::default() })
            }
            Hands::Keys => {
                // A finger decides ten times a second.
                if i >= next_key {
                    next_key = i + 6;
                    let now = [f.controls.pitch, f.controls.roll, f.controls.yaw];
                    for k in 0..3 {
                        let short = say[k] - now[k];
                        held[k] = if say[k] > 0.04 && short > 0.03 { 1 } else if say[k] < -0.04 && short < -0.03 { -1 } else { 0 };
                    }
                }
                held[3] = lift;
                keys = [["KeyS", "KeyW"], ["KeyD", "KeyA"], ["KeyE", "KeyQ"], ["KeyR", "KeyF"]].iter().zip(held).filter(|(_, h)| *h != 0).map(|(k, h)| k[if h > 0 { 0 } else { 1 }].to_string()).collect();
                None
            }
        };
        if let Some(pad) = pad {
            tracking = input::gamepad::poll(&tracking, std::slice::from_ref(&pad), &Saved::new()).0;
        }
        f = flight::tick(ac, &earth, &f, &Inputs::new(&keys, &tracking), FRAME);
    }
    Outcome { drift, lost }
}

/// How many of eighteen pilots, from hasty to timid, still hover after half a
/// minute.
fn hovering(hands: Hands, help: Help) -> usize {
    let ac = Aircraft::from_json(&std::fs::read_to_string("assets/aircraft/r22/flight.json").unwrap()).unwrap();
    let skills: Vec<Skill> = [0.6, 1.2, 2.0].iter().flat_map(|&p| [0.15, 0.4, 0.8].iter().flat_map(move |&d| [0.04, 0.08].iter().map(move |&v| Skill { p, d, v }))).collect();
    let out = laps::parallel::map(&skills, |_, &s| hover(&ac, hands, help, s, 30.0));
    let kept: Vec<&Outcome> = out.iter().filter(|o| o.lost.is_none()).collect();
    let near = kept.iter().filter(|o| o.drift < 5.0).count();
    println!("{hands:?} {help:?}: {} of {} hover, {near} within 5 m, the best to {:.1} m", kept.len(), out.len(), kept.iter().map(|o| o.drift).fold(99.0, f64::min));
    kept.len()
}

const STILL: Help = Help { rest: true, wind: 0.0, late: 14 };
const WINDY: Help = Help { wind: 4.0, ..STILL };

#[test]
fn a_thumb_hovers_it() {
    assert!(hovering(Hands::Pad, STILL) >= 15);
    assert!(hovering(Hands::Pad, WINDY) >= 11);
    assert!(hovering(Hands::Pad, Help { late: 20, ..WINDY }) >= 7);
}

#[test]
fn keys_hover_it() {
    assert!(hovering(Hands::Keys, STILL) >= 10);
    assert!(hovering(Hands::Keys, WINDY) >= 8);
    assert!(hovering(Hands::Keys, Help { late: 20, ..WINDY }) >= 5);
}

/// The rest is needed: without it far fewer do.
#[test]
fn without_a_rest_few_do() {
    assert!(hovering(Hands::Pad, Help { rest: false, ..STILL }) < 8);
}

/// The same flight at 60, 20 and 7 frames a second, with the engine cut
/// after 5 s: the rotor turns the same.
#[test]
fn the_frame_rate_does_not_turn_the_rotor() {
    let ac = Aircraft::from_json(&std::fs::read_to_string("assets/aircraft/r22/flight.json").unwrap()).unwrap();
    let airport = session::airport::Airport::from_json(&std::fs::read_to_string("assets/airports/kpao.runways.json").unwrap()).unwrap();
    let site = Geodetic { height: 200.0, ..flightlab::site() };
    let (state, c) = steady(&ac, &Earth::SMOOTH, &State::at(site, 0.0, 0.0), &Controls::default(), [25.0, 0.0], Hold::Climb(0.0)).unwrap();
    let start = session::rotorcraft::settled(Flight { state, ..Flight::in_air(&ac, &Earth::SMOOTH, &airport.site("31").unwrap()) }, Some((state, c)));
    let run = |frames: usize| {
        let mut f = start;
        (0..8 * frames)
            .map(|i| {
                f.controls.cutoff = i >= 5 * frames;
                f = flight::tick(&ac, &Earth::SMOOTH, &f, &Inputs::new(&Keys::new(), &Tracking::default()), 1.0 / frames as f64);
                f.state.rotors.speed
            })
            .skip(frames - 1)
            .step_by(frames)
            .collect::<Vec<f64>>()
    };
    let smooth = run(60);
    assert!(smooth[..5].iter().all(|w| (w / smooth[0] - 1.0).abs() < 0.01), "{smooth:?}");
    for frames in [20, 7] {
        let now = run(frames);
        println!("{frames} a second: {now:.2?}, and at 60: {smooth:.2?}");
        assert!(now.iter().zip(&smooth).all(|(a, b)| (a / b - 1.0).abs() < 0.01));
    }
}
