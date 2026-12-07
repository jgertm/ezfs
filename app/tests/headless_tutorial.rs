//! The first-flight tutorial flown in the real program on a stepped
//! simulator (`?stepped=30`, a thirtieth of a second a frame). The
//! learner reads only what the page publishes: `data-tutorial`,
//! `data-flight` and `data-controls`.
//!
//! - Careful learners, at the keyboard and with a pad, fly from START to
//!   the end as the words say.
//! - Sloppy learners, one for each family of input, fly from the climb
//!   to the end: they turn on far past the change asked for, never quite
//!   level the wings, level off at 600 or 1500 ft after an overshoot, and
//!   on a pad or touch tap the Actions button before they hold it. They
//!   finish with no TRY AGAIN.
//!
//! The touch learner is a pad with the touch controls' id: the controls'
//! own model turns thumbs into that pad (`input::touch`) and has its own
//! tests. At the end the autopilot flies.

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
/// The most the stick moves to hold the nose, of its travel.
const STICK: f64 = 0.6;

/// Which input the learner flies with.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hands {
    Keys,
    Pad,
    /// The mouse as the stick, the keys for the rest.
    Mouse,
    /// A pad with the touch controls' id.
    Touch,
}

impl Hands {
    fn family(self) -> &'static str {
        match self {
            Hands::Keys => "keys",
            Hands::Pad => "pad",
            Hands::Mouse => "mouse",
            Hands::Touch => "touch",
        }
    }
}

/// How the learner flies after the climb.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Style {
    Careful,
    /// The turn held on to `overshoot` degrees, the wings `bank` degrees
    /// off level after it, and the climb stopped at `level` ft.
    Sloppy { overshoot: f64, bank: f64, level: f64 },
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
    /// The heading at the step's start, degrees.
    keep: f64,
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
    /// The Actions button, a short press: on a pad or touch, it opens
    /// the list; at the keyboard, the autopilot's key.
    Tap,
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

fn learn(mind: Mind, seen: &Seen, runway: Runway, style: Style) -> (Mind, Want) {
    let (t, f) = (&seen.tutorial, &seen.flight);
    let step = t["step"].as_i64().unwrap_or(-1);
    let (pitch, bank, heading) = (number(f, "pitch"), number(f, "bank"), number(f, "heading"));
    let fresh = Mind { step, held: seen.controls.pitch, yaw: seen.controls.yaw, pitch, bank, heading, keep: heading, ..Mind::default() };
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
    let on_ground = f["on_ground"].as_bool().unwrap_or(true);
    let want = |controls| Want { controls: Some(controls), press: None };
    let name = t["name"].as_str().unwrap_or("");
    let wanted = match name {
        "intro" => Want { controls: None, press: (mind.frames == 15).then_some(Press::Choose) },
        "pitch" => want(Wanted { pitch: both, ..idle }),
        // A tap of 0.1 s every half second.
        "tap" => Want { controls: (mind.frames % 15 < 3).then_some(Wanted { pitch: 1.0, ..idle }), press: None },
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
            let roll = match style {
                Style::Careful => if ways(1) { wings(0.0) } else { wings(-14.0) },
                Style::Sloppy { overshoot, bank, .. } => {
                    if -turned(mind.keep, heading) < overshoot { wings(-20.0) } else { wings(-bank) }
                }
            };
            want(Wanted { pitch: nose(&mut mind, 7.0), roll, throttle: 1.0, ..idle })
        }
        "level" => {
            let (feet, off, gain) = match style {
                Style::Careful => (1000.0, 0.0, 0.01),
                Style::Sloppy { bank, level, .. } => (level, -bank, 0.03),
            };
            // A nose for the vertical speed the altitude wants: a sloppy
            // hand goes past it.
            let vs = (3.0 * (feet - number(f, "alt"))).clamp(-1000.0, 1000.0);
            let aim = (2.3 + gain * (vs - number(f, "vs"))).clamp(-5.0, 9.0);
            let roll = if matches!(style, Style::Careful) { keep(mind.keep, 10.0) } else { wings(off) };
            want(Wanted { pitch: nose(&mut mind, aim), roll, throttle: 1.0, ..idle })
        }
        // Hands off: a hand on the stick would disconnect the autopilot.
        // A sloppy learner taps first, reads the words that say to hold,
        // then holds.
        "hold" => {
            let press = match style {
                Style::Careful => (mind.frames == 15).then_some(Press::Autopilot),
                Style::Sloppy { .. } if t["tapped"] == true => (mind.frames == 75).then_some(Press::Autopilot),
                Style::Sloppy { .. } => (mind.frames == 15).then_some(Press::Tap),
            };
            Want { controls: None, press }
        }
        "menu" => Want { controls: None, press: matches!(mind.frames, 15 | 45).then_some(Press::Pause) },
        other => panic!("no learner for the step {other:?}: {t}"),
    };
    (mind, wanted)
}

/// The learner's hands on the keyboard, the mouse or the pad, as the
/// frames go.
struct Body {
    hands: Hands,
    keys: HashSet<String>,
    /// Frames left of a pad button held for a press, and the button.
    button: Option<(usize, usize)>,
    clock: f64,
    /// Where the mouse has moved the stick, CSS pixels from its centre.
    mouse: (f64, f64),
}

/// The mouse's travel to the stick's stop, CSS pixels: the default
/// `input::mouse::Tuning`.
const TRAVEL: f64 = 400.0;

impl Body {
    fn new(hands: Hands) -> Body {
        Body { hands, keys: HashSet::new(), button: None, clock: 0.0, mouse: (0.0, 0.0) }
    }

    fn act(&mut self, sim: &mut Sim, want: &Want, controls: &sim::Controls) {
        match self.hands {
            Hands::Keys | Hands::Mouse => {
                let mouse = self.hands == Hands::Mouse;
                // With the mouse, the keys do all but the stick.
                let (wanted, held) = match want.controls {
                    Some(w) if mouse => (Some(Wanted { pitch: 0.0, roll: 0.0, ..w }), sim::Controls { pitch: 0.0, roll: 0.0, ..*controls }),
                    w => (w, *controls),
                };
                if mouse && want.press != Some(Press::Pause) {
                    let (roll, pitch) = want.controls.map_or((0.0, 0.0), |w| (w.roll, w.pitch));
                    let to = (roll * TRAVEL, pitch * TRAVEL);
                    let (dx, dy) = (to.0 - self.mouse.0, to.1 - self.mouse.1);
                    if dx != 0.0 || dy != 0.0 {
                        sim.mouse_moved(dx, dy);
                        self.mouse = to;
                    }
                }
                let mut keys: HashSet<String> = wanted.map(|w| hands(&w, &held)).unwrap_or_default().into_iter().collect();
                let tap = match want.press {
                    Some(Press::Choose) => Some("Enter"),
                    Some(Press::Autopilot | Press::Tap) => Some("Backslash"),
                    Some(Press::Pause) => Some("KeyP"),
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
            Hands::Pad | Hands::Touch => {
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
                // A: choose; X held a second: the autopilot, a tenth: the
                // list; Start: the menu.
                self.button = match want.press {
                    Some(Press::Choose) => Some((0, 3)),
                    Some(Press::Autopilot) => Some((2, (1.0 / DT) as usize)),
                    Some(Press::Tap) => Some((2, 3)),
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
                    id: if self.hands == Hands::Touch { input::touch::ID.into() } else { "Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e Product: 0b13)".into() },
                    mapping: "standard".into(),
                    timestamp: self.clock,
                    axes,
                    buttons,
                    ..Default::default()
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

/// The tutorial flown with `hands` in `style` to its end: from its intro
/// when careful, from the climb when sloppy.
fn fly(hands: Hands, style: Style) {
    let began = Instant::now();
    let careful = style == Style::Careful;
    let first = if careful { "intro" } else { "climb" };
    let address = if careful { ADDRESS.to_string() } else { ADDRESS.replace("?tutorial&", "?tutorial=climb&") };
    let mut sim = headless::start(&address, SIZE);
    let mut body = Body::new(hands);
    if hands == Hands::Mouse {
        sim.mouse_captured();
    }
    headless::until(&mut sim, 1200, first, |sim| sim.body("data-tutorial").is_some_and(|t| t.contains(&format!("\"{first}\""))));
    let mut mind = Mind::default();
    let (mut names, mut frames, mut tapped) = (Vec::<String>::new(), 0usize, false);
    // The runway's line: the flight starts on it, at the runway or in
    // the climb, pointing along it.
    let runway = Runway::from(&headless::json(&sim, "data-flight"));
    loop {
        let seen = see(&sim);
        if seen.tutorial["ended"] == true {
            break;
        }
        let name = seen.tutorial["name"].as_str().unwrap_or("").to_string();
        if names.last() != Some(&name) {
            eprintln!("{hands:?} {style:?}: {name} at {:.1} s, {:.0} ft, heading {:.0} ({:.1} s here)", frames as f64 * DT, number(&seen.flight, "alt"), number(&seen.flight, "heading"), began.elapsed().as_secs_f64());
            names.push(name.clone());
        }
        if seen.tutorial["again"] == true {
            panic!("{hands:?} {style:?}: a mistake in {name}: {}", seen.flight);
        }
        tapped |= seen.tutorial["tapped"] == true;
        // The learner touches nothing on the intro: the family is the
        // input used last.
        assert!(name == "intro" || name == first || seen.tutorial["family"] == hands.family(), "{}", seen.tutorial);
        let (next, want) = learn(mind, &seen, runway, style);
        mind = next;
        body.act(&mut sim, &want, &seen.controls);
        frame(&mut sim);
        frames += 1;
        assert!(frames < (600.0 / DT) as usize, "{hands:?} {style:?}: not done after 600 s, in {name}");
    }
    let family = match hands {
        Hands::Keys => session::tutorial::Family::Keys,
        Hands::Pad => session::tutorial::Family::Pad,
        Hands::Mouse => session::tutorial::Family::Mouse,
        Hands::Touch => session::tutorial::Family::Touch,
    };
    let from = session::tutorial::named(first).unwrap();
    let expected: Vec<&str> = session::tutorial::STEPS[from..].iter().filter(|s| s.only.is_none_or(|only| only == family)).map(|s| s.name).collect();
    assert_eq!(names, expected);
    // A tap on a pad or touch opened the list, which the step closed.
    assert_eq!(tapped, !careful && matches!(hands, Hands::Pad | Hands::Touch), "{hands:?} {style:?}");
    let end = headless::json(&sim, "data-flight");
    assert_eq!(end["autopilot"], true, "{end}");
    eprintln!(
        "{hands:?} {style:?}: ended after {:.1} s, {:.0} degrees from the runway's heading, {:.0} ft ({:.1} s here)",
        frames as f64 * DT,
        turned(runway.heading, number(&end, "heading")),
        number(&end, "alt"),
        began.elapsed().as_secs_f64()
    );
}

#[test]
fn a_learner_at_the_keyboard_flies_the_whole_tutorial() {
    fly(Hands::Keys, Style::Careful);
}

#[test]
fn a_learner_with_a_pad_flies_the_whole_tutorial() {
    fly(Hands::Pad, Style::Careful);
}

#[test]
fn a_sloppy_learner_at_the_keyboard_makes_no_mistake() {
    fly(Hands::Keys, Style::Sloppy { overshoot: 50.0, bank: 12.0, level: 600.0 });
}

#[test]
fn a_sloppy_learner_with_the_mouse_makes_no_mistake() {
    fly(Hands::Mouse, Style::Sloppy { overshoot: 40.0, bank: -10.0, level: 1500.0 });
}

#[test]
fn a_sloppy_learner_with_a_pad_makes_no_mistake() {
    fly(Hands::Pad, Style::Sloppy { overshoot: 45.0, bank: 15.0, level: 1500.0 });
}

#[test]
fn a_sloppy_learner_on_touch_makes_no_mistake() {
    fly(Hands::Touch, Style::Sloppy { overshoot: 40.0, bank: 10.0, level: 600.0 });
}
