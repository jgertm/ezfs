//! A learner of the first-flight tutorial in the real program on a
//! stepped simulator (`?stepped=30`, a thirtieth of a second a frame).
//! The learner reads only what the page publishes: `data-tutorial`,
//! `data-flight` and `data-controls`.
//!
//! The touch learner is a pad with the touch controls' id: the controls'
//! own model turns thumbs into that pad (`input::touch`) and has its own
//! tests. On the way to San Carlos the learner does what the words say and
//! nothing else, half a second late and by steps.
//!
//! headless_tutorial.rs, headless_tutorial_sloppy.rs and
//! headless_kept_pads.rs share it. Each uses a part of it.
#![allow(dead_code)]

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
const SIZE: (u32, u32) = (320, 100);
/// The most the stick moves to hold the nose, of its travel.
const STICK: f64 = 0.6;
/// The least push in a stall, of the stick's travel.
const PUSH: f64 = -0.2;

/// Which input the learner flies with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hands {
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
pub enum Style {
    Careful,
    /// The turn held on to `overshoot` degrees, the wings `bank` degrees
    /// off level after it, and the climb stopped at `level` ft. On the way
    /// down, the throttle stops a little off the setting in the words.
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
    /// The heading at the step's start, degrees, and the altitude, ft.
    keep: f64,
    feet: f64,
    /// The step's phase, and the frames in it.
    phase: (i64, usize),
    /// On the way down: the attitude, degrees, and the power held, and for
    /// how many frames the words have been the same.
    aim: f64,
    power: f64,
    heard: usize,
    words: u64,
    /// The force that the hand feels, and the trim's key: which way, 1 nose up,
    /// for how many frames the words have asked for it, and for how many more it
    /// is held.
    felt: f64,
    trims: (f64, i32, i32),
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
    /// The pitch trim held, 1 nose up.
    trim: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Press {
    Choose,
    Autopilot,
    /// The Actions button, a short press: on a pad or touch, it opens
    /// the list; at the keyboard, the autopilot's key.
    Tap,
    Pause,
    FlapsDown,
    FlapsUp,
    /// The mouse on the picture: it flies again after a menu.
    Click,
}

/// The runway: where the aircraft starts on it, degrees, and its heading.
#[derive(Clone, Copy)]
struct Runway {
    lat: f64,
    lon: f64,
    heading: f64,
}

/// San Carlos's runway 30, from its threshold (`ksql.runways.json`): what a
/// pilot sees ahead in the landing.
const SAN_CARLOS: Runway = Runway { lat: 37.509_190_6, lon: -122.246_521_4, heading: 318.03 };

impl Runway {
    fn from(flight: &Value) -> Runway {
        Runway { lat: number(flight, "lat"), lon: number(flight, "lon"), heading: number(flight, "heading") }
    }

    /// The heading back to the runway's centre line, and along it, degrees.
    fn line(&self, flight: &Value) -> f64 {
        self.heading - (2.0 * self.right_of(flight)).clamp(-10.0, 10.0)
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

/// The throttle setting that the coach's words say, 0 to 1.
fn power_said(tutorial: &Value) -> Option<f64> {
    let words = tutorial["words"].as_str()?;
    Some(words.rsplit_once(" IS AT ")?.1.split(' ').next()?.parse::<f64>().ok()? / 100.0)
}

/// The heading that the coach's words say to turn to, degrees.
fn heading_said(tutorial: &Value) -> Option<f64> {
    let turns = matches!(tutorial["coach"].as_str(), Some("Left" | "Right"));
    let words = tutorial["words"].as_str().filter(|_| turns)?;
    words.split("HDG ").nth(1)?.get(..3)?.parse().ok()
}

fn learn(mind: Mind, seen: &Seen, runway: Runway, style: Style) -> (Mind, Want) {
    let (t, f) = (&seen.tutorial, &seen.flight);
    let step = t["step"].as_i64().unwrap_or(-1);
    let (pitch, bank, heading) = (number(f, "pitch"), number(f, "bank"), number(f, "heading"));
    let fresh = Mind { step, held: seen.controls.pitch, yaw: seen.controls.yaw, pitch, bank, heading, keep: heading, feet: number(f, "alt"), aim: pitch, power: seen.controls.throttle, ..Mind::default() };
    let mut mind = if mind.step == step { mind } else { fresh };
    mind.frames += 1;
    let phase = t["phase"].as_i64().unwrap_or(0);
    mind.phase = if mind.phase.0 == phase { (phase, mind.phase.1 + 1) } else { (phase, 1) };
    // A card: read for half a second, and on, a fresh press each time.
    if !t["card"].is_null() {
        let press = (mind.frames % 15 == 0).then_some(Press::Choose);
        // The step's own time starts after its last card, however many it has.
        let frames = if press.is_some() { 0 } else { mind.frames };
        return (Mind { phase: (phase, 0), frames, ..mind }, Want { press, ..Want::default() });
    }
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
    let line = runway.line(f);
    let landing = SAN_CARLOS.line(f);
    // Along the line with the pedals, on the ground.
    let pedals = |mind: &mut Mind| {
        let off = turned(heading, line).to_radians();
        mind.yaw = (mind.yaw + 2.0 * off * DT).clamp(-1.0, 1.0);
        (mind.yaw + 4.0 * off - 1.5 * r.to_radians()).clamp(-1.0, 1.0)
    };
    // Wings that turn to `aim` and keep it, banked at most `most`.
    let keep = |aim: f64, most: f64| wings((0.7 * turned(heading, aim)).clamp(-most, most));
    let on_ground = f["on_ground"].as_bool().unwrap_or(true);
    let want = |controls| Want { controls: Some(controls), ..Want::default() };
    let name = t["name"].as_str().unwrap_or("");
    let careful = style == Style::Careful;
    let lean = if careful { 0.0 } else { 8.0 };
    let wanted = match name {
        "intro" => Want { press: (mind.frames == 15).then_some(Press::Choose), ..Want::default() },
        "pitch" => want(Wanted { pitch: both, ..idle }),
        // A tap of 0.1 s every half second.
        "tap" => Want { controls: (mind.frames % 15 < 3).then_some(Wanted { pitch: 1.0, ..idle }), ..Want::default() },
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
                Style::Careful => if ways(1) { wings(0.0) } else { wings(24.0) },
                Style::Sloppy { overshoot, bank, .. } => {
                    if turned(mind.keep, heading) < overshoot { wings(26.0) } else { wings(bank) }
                }
            };
            want(Wanted { pitch: nose(&mut mind, 7.0), roll, throttle: 1.0, ..idle })
        }
        "level" => {
            let (feet, off, gain) = match style {
                Style::Careful => (1000.0, 0.0, 0.01),
                Style::Sloppy { bank, level, .. } => (level, bank, 0.03),
            };
            // A nose for the vertical speed the altitude wants: a sloppy
            // hand goes past it.
            let vs = (3.0 * (feet - number(f, "alt"))).clamp(-1000.0, 1000.0);
            let aim = (2.3 + gain * (vs - number(f, "vs"))).clamp(-5.0, 9.0);
            let roll = if matches!(style, Style::Careful) { keep(mind.keep, 10.0) } else { wings(off) };
            want(Wanted { pitch: nose(&mut mind, aim), roll, throttle: 1.0, ..idle })
        }
        // The nose held level, and the stick let go where the words say so.
        "trim" if phase == 2 && t["coach"].is_null() => {
            mind.held = 0.0;
            Want::default()
        }
        "trim" => {
            let aim = pitch + (-0.02 * number(f, "vs")).clamp(-4.0, 4.0);
            want(Wanted { pitch: nose(&mut mind, aim), roll: wings(0.0), ..idle })
        }
        "trade" => want(Wanted { pitch: nose(&mut mind, if phase == 0 { 14.0 } else { -5.0 }), roll: wings(lean), ..idle }),
        // A sloppy hand lets the altitude go.
        "slow" => {
            let vs = if careful { (8.0 * (mind.feet - number(f, "alt"))).clamp(-500.0, 500.0) } else { -500.0 };
            let aim = pitch + (0.02 * (vs - number(f, "vs"))).clamp(-4.0, 4.0);
            want(Wanted { pitch: nose(&mut mind, aim), roll: wings(lean), throttle: 0.0, ..idle })
        }
        "stall" => want(Wanted { pitch: 0.9, roll: wings(lean), throttle: 0.0, ..idle }),
        // A sloppy learner reads for two seconds with the stick back.
        "recover" if phase == 0 && !careful && mind.frames < 60 => want(Wanted { pitch: 0.6, throttle: 0.0, ..idle }),
        "recover" => {
            // The pull is let go first.
            if phase == 0 {
                mind.held = 0.0;
            }
            let ias = number(f, "ias");
            let aim = [-10.0, -3.0, if ias < 65.0 { 0.0 } else { 5.0 }, (7.0 + 0.6 * (ias - 80.0)).clamp(0.0, 11.0)][phase as usize];
            let pitch = nose(&mut mind, aim);
            // The words say to push until the stall is gone, also in a
            // second stall with the nose far down: no pull until then.
            want(Wanted { pitch: if phase == 0 { pitch.min(PUSH) } else { pitch }, roll: wings(0.0), throttle: if phase == 0 { 0.0 } else { 1.0 }, ..idle })
        }
        "flaps" => {
            let press = match mind.phase {
                (1, 15) => Some(Press::FlapsDown),
                (3, 15) => Some(Press::FlapsUp),
                _ => None,
            };
            let aim = if phase == 0 { 12.0 } else { 5.0 };
            Want { press, ..want(Wanted { pitch: nose(&mut mind, aim), roll: wings(lean), throttle: 1.0, ..idle }) }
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
            Want { press, ..Want::default() }
        }
        "menu" => Want { press: matches!(mind.frames, 15 | 45).then_some(Press::Pause), ..Want::default() },
        "join" | "approach" | "final" | "land" if name != "land" || phase == 0 => {
            // The coach's advice, or the step's own words.
            let said = t["coach"].as_str().unwrap_or("");
            let words = said.bytes().fold(1, |n: u64, b| n.wrapping_mul(31).wrapping_add(b as u64));
            mind.heard = if mind.words == words { mind.heard + 1 } else { 0 };
            mind.words = words;
            // A sloppy hand stops a little past the number, or short of it.
            let past = if careful { 0.0 } else { 0.03 };
            // Half a second to read; then again if it is still said after three and a half.
            if mind.heard >= 15 && (mind.heard - 15) % 105 == 0 {
                match said {
                    "HighPower" | "FastPower" | "Floats" => mind.power = mind.power.min(power_said(t).expect("a setting") - past),
                    "LowPower" | "SlowPower" | "Sinks" => mind.power = mind.power.max(power_said(t).expect("a setting") + past),
                    "HighNose" | "SlowNose" | "Climbs" => mind.aim -= 2.0,
                    "LowNose" | "FastNose" => mind.aim += 2.0,
                    "" if matches!(name, "approach" | "final") && phase < 2 && mind.heard < 30 => mind.power -= 0.1,
                    _ => {}
                }
            }
            if name == "join" && mind.phase == (1, 30) && said.is_empty() {
                mind.power -= 0.3;
            }
            mind.power = mind.power.clamp(0.0, 1.0);
            // A turn until HDG shows what the words say.
            let to = heading_said(t).filter(|_| mind.heard >= 15).map_or(0.0, |to| turned(heading, to));
            let roll = if to.abs() > 2.0 { wings((2.0 * to).clamp(-19.0, 19.0)) } else if name == "land" { keep(landing, 8.0) } else { wings(0.1 * lean) };
            let press = match (name, mind.phase) {
                ("join", (0, 15)) if t["words"].as_str().is_some_and(|w| w.starts_with("CLICK")) => Some(Press::Click),
                ("approach", (1, 15)) | ("final", (1, 15 | 30)) => Some(Press::FlapsDown),
                _ => None,
            };
            // The stick lets go of the autopilot, past its `BREAKOUT`.
            let aim = mind.aim;
            let pitch = if name == "join" && phase == 0 { 0.6 } else { nose(&mut mind, aim) };
            Want { press, ..want(Wanted { pitch, roll, throttle: mind.power, ..idle }) }
        }
        // The nose up slowly, to eight degrees, and along the runway.
        "land" => {
            mind.aim = (mind.aim + if phase == 2 { 2.0 } else { 0.6 } * DT).min(8.0);
            let aim = mind.aim;
            want(Wanted { pitch: nose(&mut mind, aim), roll: keep(landing, 8.0), throttle: 0.0, ..idle })
        }
        "stop" => {
            let off = turned(heading, landing).to_radians();
            want(Wanted { yaw: (4.0 * off - 1.5 * r.to_radians()).clamp(-1.0, 1.0), throttle: 0.0, brake: phase == 1, ..idle })
        }
        "around" => {
            let ias = number(f, "ias");
            let aim = if ias < 58.0 { 2.0 } else { 6.0 + 0.6 * (ias - 70.0) };
            let press = matches!(mind.phase, (1, 15) | (3, 15 | 30 | 45)).then_some(Press::FlapsUp);
            let to = heading_said(t).map_or(0.0, |to| turned(heading, to));
            Want { press, ..want(Wanted { pitch: nose(&mut mind, aim.clamp(0.0, 11.0)), roll: wings((2.0 * to).clamp(-17.0, 17.0)), throttle: 1.0, ..idle }) }
        }
        other => panic!("no learner for the step {other:?}: {t}"),
    };
    let trim = trims(&mut mind, seen, name, phase, careful);
    (mind, Want { trim, ..wanted })
}

/// Which way the learner holds the trim's key: the way the words name, until
/// they go away. A sloppy one holds it a little longer.
fn trims(mind: &mut Mind, seen: &Seen, name: &str, phase: i64, careful: bool) -> f64 {
    mind.felt += (seen.controls.pitch - mind.felt) * DT;
    let said = seen.tutorial["coach"].as_str().unwrap_or("");
    let way = match said {
        "TrimUp" | "Falls" => 1.0,
        "TrimDown" | "Rises" => -1.0,
        "" if name == "trim" && phase == 1 => -1.0,
        _ => 0.0,
    };
    // Read for half a second. Then the key is held until the words go away, and
    // for a reaction time after that; "a moment" is a second, and another one
    // to feel what is left.
    let late = if careful { 0.25 } else { 0.4 };
    mind.trims = match mind.trims {
        (_, read, left) if way != 0.0 && read < 15 => (way, read + 1, left - 1),
        (_, read, _) if way != 0.0 && matches!(said, "Rises" | "Falls") => (way, read + 1, i32::from((read - 15) % 60 < 30 && mind.felt * way > 0.01)),
        (_, read, _) if way != 0.0 => (way, read + 1, (late / DT) as i32),
        (to, _, left) => (to, 0, left - 1),
    };
    if mind.trims.2 > 0 { mind.trims.0 } else { 0.0 }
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
                if want.trim != 0.0 {
                    keys.insert(if want.trim > 0.0 { "KeyG" } else { "KeyT" }.into());
                }
                let tap = match want.press {
                    Some(Press::Choose) => Some("Enter"),
                    Some(Press::Autopilot | Press::Tap) => Some("Backslash"),
                    Some(Press::Pause) => Some("KeyP"),
                    Some(Press::FlapsDown) => Some("KeyX"),
                    Some(Press::FlapsUp) => Some("KeyZ"),
                    Some(Press::Click) => {
                        sim.mouse_captured();
                        self.mouse = (0.0, 0.0);
                        None
                    }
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
                    } else if controls.throttle - w.throttle > 0.01 {
                        buttons[4] = 1.0;
                    }
                }
                // The d-pad up is nose down, as the stick is.
                buttons[13] = want.trim.max(0.0);
                buttons[12] = (-want.trim).max(0.0);
                // A: choose; the d-pad: flaps; X held a second: the autopilot, a tenth: the
                // list; Start: the menu.
                self.button = match want.press {
                    // A finger on the card.
                    Some(Press::Choose) if self.hands == Hands::Touch => {
                        // It is where it was drawn: one frame in twenty is, when the
                        // GPU is not behind. The flight stands still in them.
                        (0..20).for_each(|_| frame(sim));
                        headless::until(sim, 400, "the card drawn", |sim| sim.tutorial_tapped().is_some());
                        let [x, y, w, h] = sim.tutorial_tapped().expect("a card to tap");
                        assert!(sim.pointer(x + w / 2.0, y + h / 2.0));
                        None
                    }
                    Some(Press::FlapsDown) => Some((15, 3)),
                    Some(Press::FlapsUp) => Some((14, 3)),
                    Some(Press::Choose) => Some((0, 3)),
                    Some(Press::Autopilot) => Some((2, (1.0 / DT) as usize)),
                    Some(Press::Tap) => Some((2, 3)),
                    Some(Press::Pause) => Some((9, 3)),
                    Some(Press::Click) | None => self.button,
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

/// The tutorial flown with `hands` in `style` to its end: from its beginning
/// when careful, from the climb when sloppy.
pub fn fly(hands: Hands, style: Style) {
    let careful = style == Style::Careful;
    // The intro's choices are not cards that the finger here can find.
    let first = match (careful, hands) {
        (true, Hands::Touch) => "pitch",
        (true, _) => "intro",
        _ => "climb",
    };
    let address = if first == "intro" { ADDRESS.to_string() } else { ADDRESS.replace("?tutorial&", &format!("?tutorial={first}&")) };
    let mut sim = headless::start(&format!("{address}&{}", headless::PLAIN), SIZE);
    if hands == Hands::Mouse {
        sim.mouse_captured();
    }
    let (names, tapped) = finish(&mut sim, hands, style, first);
    let family = match hands {
        Hands::Keys => session::tutorial::Family::Keys,
        Hands::Pad => session::tutorial::Family::Pad,
        Hands::Mouse => session::tutorial::Family::Mouse,
        Hands::Touch => session::tutorial::Family::Touch,
    };
    let from = session::tutorial::named(first).unwrap();
    let steps: Vec<&str> = session::tutorial::STEPS[from..].iter().filter(|s| !s.aside && s.only.is_none_or(|only| only == family)).map(|s| s.name).collect();
    // Each step in its order, down to a landing on the first approach.
    assert_eq!(names, steps, "{hands:?} {style:?}");
    // A tap on a pad or touch opened the list, which the step closed.
    assert_eq!(tapped, !careful && matches!(hands, Hands::Pad | Hands::Touch), "{hands:?} {style:?}");
}

/// The tutorial flown in `sim` from its step `first` until it ends, standing
/// on San Carlos's runway: the steps in turn, and whether a tap in the
/// autopilot's step was seen.
pub fn finish(sim: &mut Sim, hands: Hands, style: Style, first: &str) -> (Vec<String>, bool) {
    let began = Instant::now();
    let mut body = Body::new(hands);
    headless::until(sim, 1200, first, |sim| sim.body("data-tutorial").is_some_and(|t| t.contains(&format!("\"{first}\""))));
    // The aircraft is placed for the step in the frame after.
    (0..2).for_each(|_| frame(sim));
    let mut mind = Mind::default();
    let (mut names, mut frames, mut tapped) = (Vec::<String>::new(), 0usize, false);
    // The runway's line: the flight starts on it, at the runway or in
    // the climb, pointing along it.
    let runway = Runway::from(&headless::json(sim, "data-flight"));
    loop {
        let seen = see(sim);
        if seen.tutorial["ended"] == true {
            break;
        }
        let name = seen.tutorial["name"].as_str().unwrap_or("").to_string();
        if names.last() != Some(&name) {
            eprintln!("{hands:?} {style:?}: {name} at {:.1} s, {:.0} kt, {:.0} ft, heading {:.0} ({:.1} s here)", frames as f64 * DT, number(&seen.flight, "ias"), number(&seen.flight, "alt"), number(&seen.flight, "heading"), began.elapsed().as_secs_f64());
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
        // The coach's words on the trim, as they come.
        if want.trim != 0.0 && mind.trims.2 <= 0 {
            eprintln!("{hands:?} {style:?}: {name} trims {:+.0} at {:.1} s, {:.0} kt, trim {:+.3}, force {:+.3}: {}", want.trim, frames as f64 * DT, number(&seen.flight, "ias"), seen.controls.trim, next.felt, seen.tutorial["words"].as_str().unwrap_or(""));
        }
        mind = next;
        body.act(sim, &want, &seen.controls);
        frame(sim);
        frames += 1;
        assert!(frames < (1500.0 / DT) as usize, "{hands:?} {style:?}: not done after 1500 s, in {name}");
    }
    let end = headless::json(sim, "data-flight");
    assert!(end["airport"] == "KSQL" && end["on_ground"] == true && end["crashed"] == false && number(&end, "ias") < 1.0, "{end}");
    eprintln!("{hands:?} {style:?}: ended after {:.1} s ({:.1} s here)", frames as f64 * DT, began.elapsed().as_secs_f64());
    (names, tapped)
}
