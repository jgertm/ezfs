//! The first-flight tutorial flown from START to its end in the real
//! program, once at the keyboard and once with a pad, on a stepped
//! simulator (`?stepped=30`, a thirtieth of a second a frame). The
//! learner reads only what the page publishes: `data-tutorial`,
//! `data-flight` and `data-controls`. At the end the autopilot flies, at
//! `LEVEL`, between `TURN` and `HILLS` degrees left of the runway. The
//! flight from there over the terrain is `//assets/terrain:tutorial_test`.

use std::collections::HashSet;
use std::time::Instant;

use headless::Sim;
use serde_json::Value;
use session::pilot::{Wanted, hands};

/// A frame's time, s: the address's `stepped=30`.
const DT: f64 = 1.0 / 30.0;
/// The scenery the test does not fly over is left out: it costs most of
/// a frame's time, and the terrain alone is the ground.
const ADDRESS: &str = "?tutorial&stepped=30&landmarks=off&lamps=off&shadows=off&casters=off&buildings=none&roads=off";
/// A small window: nothing is looked at.
const SIZE: (u32, u32) = (320, 200);
/// The heading the learner keeps after the turn, degrees left of the
/// runway: between `tutorial::TURN` and `tutorial::HILLS`.
const KEEP: f64 = 20.0;
/// The most the stick moves to hold the nose, of its travel.
const STICK: f64 = 0.6;

/// Which input the learner flies with.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hands {
    Keys,
    Pad,
}

/// What the learner sees in a frame.
struct Seen {
    tutorial: Value,
    flight: Value,
    controls: sim::Controls,
}

fn see(sim: &Sim) -> Seen {
    Seen {
        tutorial: sim.body("data-tutorial").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null),
        flight: headless::json(sim, "data-flight"),
        controls: serde_json::from_value(headless::json(sim, "data-controls")).expect("data-controls"),
    }
}

fn number(v: &Value, name: &str) -> f64 {
    v[name].as_f64().unwrap_or_else(|| panic!("no {name} in {v}"))
}

/// What the learner remembers: the step, the frames on it, the nose it
/// holds the stick for, and the attitude a frame before, for its rates.
#[derive(Clone, Copy, Default)]
struct Mind {
    step: i64,
    frames: usize,
    held: f64,
    yaw: f64,
    pitch: f64,
    bank: f64,
    heading: f64,
}

/// The way from `from` to `to`, degrees, -180 to 180.
fn turned(from: f64, to: f64) -> f64 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

/// What the learner wants this frame: the controls, and the buttons
/// that the step asks for (`Press`).
#[derive(Default)]
struct Want {
    controls: Option<Wanted>,
    press: Option<Press>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Press {
    Choose,
    Autopilot,
    Pause,
}

/// The runway: where the aircraft starts on it, degrees, and its heading.
#[derive(Clone, Copy)]
struct Runway {
    lat: f64,
    lon: f64,
    heading: f64,
}

impl Runway {
    fn from(flight: &Value) -> Runway {
        Runway { lat: number(flight, "lat"), lon: number(flight, "lon"), heading: number(flight, "heading") }
    }

    /// How far right of the runway's centre line `flight` is, m.
    fn right_of(&self, flight: &Value) -> f64 {
        let r = 6_371_000.0_f64;
        let north = (number(flight, "lat") - self.lat).to_radians() * r;
        let east = (number(flight, "lon") - self.lon).to_radians() * r * self.lat.to_radians().cos();
        let h = self.heading.to_radians();
        east * h.cos() - north * h.sin()
    }
}

fn learn(mind: Mind, seen: &Seen, runway: Runway) -> (Mind, Want) {
    let (t, f) = (&seen.tutorial, &seen.flight);
    let step = t["step"].as_i64().unwrap_or(-1);
    let (pitch, bank, heading) = (number(f, "pitch"), number(f, "bank"), number(f, "heading"));
    let fresh = Mind { step, held: seen.controls.pitch, yaw: seen.controls.yaw, pitch, bank, heading, ..Mind::default() };
    let mut mind = if mind.step == step { mind } else { fresh };
    mind.frames += 1;
    let (q, p, r) = ((pitch - mind.pitch) / DT, (bank - mind.bank) / DT, turned(mind.heading, heading) / DT);
    (mind.pitch, mind.bank, mind.heading) = (pitch, bank, heading);
    let idle = Wanted { pitch: 0.0, roll: 0.0, yaw: 0.0, throttle: seen.controls.throttle, brake: false };
    let ways = |n: usize| t["ways"][n].as_bool().unwrap_or(false);
    let both = if ways(0) { -0.8 } else { 0.8 };
    // The stick that brings the nose to `aim`, degrees, and wings to
    // `wings`, degrees; the hand learns where the stick holds the nose.
    let nose = |mind: &mut Mind, aim: f64| {
        let off = (aim - pitch).to_radians();
        let raw = mind.held + 3.0 * off - 0.8 * q.to_radians();
        let stick = raw.clamp(-STICK, STICK);
        if raw == stick || (raw - stick) * off < 0.0 {
            mind.held += 1.5 * off * DT;
        }
        stick
    };
    let wings = |to: f64| (2.0 * (to - bank).to_radians() - 0.5 * p.to_radians()).clamp(-0.5, 0.5);
    // Back to the runway's centre line, and along it.
    let line = runway.heading - (2.0 * runway.right_of(f)).clamp(-10.0, 10.0);
    // Along the line with the pedals, on the ground.
    let pedals = |mind: &mut Mind| {
        let off = turned(heading, line).to_radians();
        mind.yaw = (mind.yaw + 2.0 * off * DT).clamp(-1.0, 1.0);
        (mind.yaw + 4.0 * off - 1.5 * r.to_radians()).clamp(-1.0, 1.0)
    };
    // Wings that turn to `aim` and keep it, banked at most `most`.
    let keep = |aim: f64, most: f64| wings((0.7 * turned(heading, aim)).clamp(-most, most));
    let left = runway.heading - KEEP;
    let on_ground = f["on_ground"].as_bool().unwrap_or(true);
    let want = |controls| Want { controls: Some(controls), press: None };
    let name = t["name"].as_str().unwrap_or("");
    let wanted = match name {
        "intro" => Want { controls: None, press: (mind.frames == 15).then_some(Press::Choose) },
        "pitch" => want(Wanted { pitch: both, ..idle }),
        "tap" => want(Wanted { pitch: 0.3, ..idle }),
        "roll" => want(Wanted { roll: both, ..idle }),
        "yaw" => want(Wanted { yaw: both, ..idle }),
        "brake" => want(Wanted { brake: true, ..idle }),
        "power" => want(Wanted { throttle: 1.0, ..idle }),
        "roll-out" => want(Wanted { yaw: pedals(&mut mind), throttle: 1.0, ..idle }),
        "rotate" | "climb" => {
            let aim = if number(f, "ias") < 55.0 { 0.0 } else { 8.0 };
            let (roll, yaw) = if on_ground { (wings(0.0), pedals(&mut mind)) } else { (keep(line, 10.0), 0.0) };
            want(Wanted { pitch: nose(&mut mind, aim), roll, yaw, throttle: 1.0, ..idle })
        }
        "turn" => {
            want(Wanted { pitch: nose(&mut mind, 7.0), roll: keep(left, 15.0), throttle: 1.0, ..idle })
        }
        "level" => {
            let aim = if number(f, "alt") < 1000.0 { 7.0 } else { (2.3 - 0.01 * number(f, "vs")).clamp(-3.0, 7.0) };
            want(Wanted { pitch: nose(&mut mind, aim), roll: keep(left, 10.0), throttle: 1.0, ..idle })
        }
        // Hands off: a hand on the stick would disconnect the autopilot.
        "hold" => Want { controls: None, press: (mind.frames == 15).then_some(Press::Autopilot) },
        "menu" => Want { controls: None, press: matches!(mind.frames, 15 | 45).then_some(Press::Pause) },
        other => panic!("no learner for the step {other:?}: {t}"),
    };
    (mind, wanted)
}

/// The learner's hands on the keyboard or the pad, as the frames go.
struct Body {
    hands: Hands,
    keys: HashSet<String>,
    /// Frames left of a pad button held for a press, and the button.
    button: Option<(usize, usize)>,
    clock: f64,
}

impl Body {
    fn new(hands: Hands) -> Body {
        Body { hands, keys: HashSet::new(), button: None, clock: 0.0 }
    }

    fn act(&mut self, sim: &mut Sim, want: &Want, controls: &sim::Controls) {
        match self.hands {
            Hands::Keys => {
                let mut keys: HashSet<String> = want.controls.map(|w| hands(&w, controls)).unwrap_or_default().into_iter().collect();
                let tap = match want.press {
                    Some(Press::Choose) => Some("Enter"),
                    Some(Press::Autopilot) => Some("Backslash"),
                    Some(Press::Pause) => Some("Escape"),
                    None => None,
                };
                for gone in self.keys.difference(&keys) {
                    sim.key_up(gone);
                }
                for new in keys.difference(&self.keys) {
                    sim.key_down(new, "", false);
                }
                if let Some(code) = tap {
                    headless::press(sim, code, "");
                }
                keys.retain(|k| Some(k.as_str()) != tap);
                self.keys = keys;
            }
            Hands::Pad => {
                let mut axes = vec![0.0; 4];
                let mut buttons = vec![0.0; 17];
                if let Some(w) = want.controls {
                    (axes[0], axes[1]) = (w.roll, w.pitch);
                    buttons[7] = w.yaw.max(0.0);
                    buttons[6] = (-w.yaw).max(0.0);
                    buttons[0] = if w.brake { 1.0 } else { 0.0 };
                    if w.throttle - controls.throttle > 0.01 {
                        buttons[5] = 1.0;
                    }
                }
                // A: choose; X held a second: the autopilot; Start: the menu.
                self.button = match want.press {
                    Some(Press::Choose) => Some((0, 3)),
                    Some(Press::Autopilot) => Some((2, (1.0 / DT) as usize)),
                    Some(Press::Pause) => Some((9, 3)),
                    None => self.button,
                };
                if let Some((b, left)) = self.button {
                    buttons[b] = 1.0;
                    self.button = (left > 1).then_some((b, left - 1));
                }
                self.clock += DT * 1000.0;
                let pad = input::Pad {
                    index: 0,
                    id: "Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e Product: 0b13)".into(),
                    mapping: "standard".into(),
                    timestamp: self.clock,
                    axes,
                    buttons,
                };
                sim.set_pads(vec![pad]);
            }
        }
    }
}

/// One frame: a step asked for, and taken.
fn frame(sim: &mut Sim) {
    sim.steps(1);
    sim.fly();
}

/// The tutorial flown from its intro to its end with `hands`.
fn fly(hands: Hands) {
    let began = Instant::now();
    let mut sim = headless::start(ADDRESS, SIZE);
    headless::until(&mut sim, 1200, "the intro", |sim| sim.body("data-tutorial").is_some_and(|t| t.contains("\"intro\"")));
    let (mut mind, mut body) = (Mind::default(), Body::new(hands));
    let (mut names, mut frames) = (Vec::<String>::new(), 0usize);
    let runway = Runway::from(&headless::json(&sim, "data-flight"));
    loop {
        let seen = see(&sim);
        if seen.tutorial["ended"] == true {
            break;
        }
        let name = seen.tutorial["name"].as_str().unwrap_or("").to_string();
        if names.last() != Some(&name) {
            eprintln!("{hands:?}: {name} at {:.1} s ({:.1} s here)", frames as f64 * DT, began.elapsed().as_secs_f64());
            names.push(name.clone());
        }
        if seen.tutorial["again"] == true {
            panic!("{hands:?}: a mistake in {name}: {}", seen.flight);
        }
        // The learner touches nothing on the intro: the family is the
        // input used last.
        assert!(name == "intro" || seen.tutorial["family"] == match hands { Hands::Keys => "keys", Hands::Pad => "pad" }, "{}", seen.tutorial);
        let (next, want) = learn(mind, &seen, runway);
        mind = next;
        body.act(&mut sim, &want, &seen.controls);
        frame(&mut sim);
        frames += 1;
        assert!(frames < (600.0 / DT) as usize, "{hands:?}: not done after 600 s, in {name}");
    }
    let expected: Vec<&str> = session::tutorial::STEPS
        .iter()
        .filter(|s| s.only.is_none_or(|only| (only == session::tutorial::Family::Keys) == (hands == Hands::Keys)))
        .map(|s| s.name)
        .collect();
    assert_eq!(names, expected);
    // The end: the autopilot flies, left of the runway towards the bay.
    let end = headless::json(&sim, "data-flight");
    assert_eq!(end["autopilot"], true, "{end}");
    let left = -turned(runway.heading, number(&end, "heading"));
    eprintln!("{hands:?}: ended after {:.1} s, {left:.1} degrees left of the runway", frames as f64 * DT);
    assert!((session::tutorial::TURN..session::tutorial::HILLS).contains(&left), "ends {left:.1} degrees left: {end}");
    assert!((number(&end, "alt") - session::tutorial::LEVEL).abs() < 100.0, "{end}");
    eprintln!("{hands:?}: {:.1} s here", began.elapsed().as_secs_f64());
}

#[test]
fn a_learner_at_the_keyboard_flies_the_whole_tutorial() {
    fly(Hands::Keys);
}

#[test]
fn a_learner_with_a_pad_flies_the_whole_tutorial() {
    fly(Hands::Pad);
}
