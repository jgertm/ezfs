//! Joysticks fly the simulator: a VKB Gladiator EVO R, a VKB STECS
//! throttle, and a gamepad beside them. What the two VKB devices report
//! is what they did report, moved by hand (`sticks/`); the simulator
//! gets it as Chrome on Linux and the native program give it.
//!
//! A recording is text, a line for each fact, taken from the kernel's
//! event device:
//!
//! - `device <vendor> <product> <name>`, the ids in hexadecimal;
//! - `axis <code> <min> <max>`, in the order of the codes;
//! - `button <first code> <last code>`;
//! - `at <part>`: the part of the recording where that control is moved;
//! - `<ms from the part's start> <A or K> <code> <value>`: an axis or a
//!   button. Those at 0 say where the axes were before; no button is
//!   down then. An axis is given every 50 ms at most.

use app::native::{hold_clock, skip_clock};
use headless::{Sim, flight, json, menu, pause, text};
use input::Pad;

const STICK: &str = include_str!("sticks/gladiator.txt");
const THROTTLE: &str = include_str!("sticks/stecs.txt");
const FRAME: f64 = 1000.0 / 60.0;

/// A device, and what it reports now.
struct Device {
    recording: &'static str,
    axes: Vec<(u32, f64, f64)>,
    buttons: Vec<u32>,
    pad: Pad,
}

fn numbers(line: &str) -> Vec<f64> {
    line.split(' ').filter_map(|word| word.parse().ok()).collect()
}

impl Device {
    /// As it is before the first part of its recording.
    fn new(recording: &'static str, index: u32) -> Device {
        let lines = |key: &'static str| recording.lines().filter_map(move |line| line.strip_prefix(key));
        let (vendor, rest) = lines("device ").next().and_then(|l| l.split_once(' ')).expect("a device");
        let (product, name) = rest.split_once(' ').expect("a product");
        let axes: Vec<_> = lines("axis ").map(numbers).map(|n| (n[0] as u32, n[1], n[2])).collect();
        let buttons: Vec<u32> = lines("button ").map(numbers).flat_map(|n| n[0] as u32..=n[1] as u32).collect();
        let pad = Pad {
            index,
            id: format!("{name} (Vendor: {vendor} Product: {product})"),
            axes: vec![0.0; axes.len()],
            buttons: vec![0.0; buttons.len()],
            ..Default::default()
        };
        let mut device = Device { recording, axes, buttons, pad };
        let first = recording.lines().find_map(|line| line.strip_prefix("at ")).expect("a part");
        for (_, event) in device.part(first).iter().take_while(|(ms, _)| *ms == 0.0) {
            device.take(event);
        }
        device
    }

    /// The events of a part, each with its time.
    fn part(&self, name: &str) -> Vec<(f64, &'static str)> {
        let part: Vec<_> = self
            .recording
            .lines()
            .skip_while(|line| line.strip_prefix("at ") != Some(name))
            .skip(1)
            .take_while(|line| !line.starts_with("at "))
            .map(|line| line.split_once(' ').expect("a time"))
            .map(|(ms, event)| (ms.parse().expect("a time"), event))
            .collect();
        assert!(!part.is_empty(), "no part {name}");
        part
    }

    fn take(&mut self, event: &str) {
        let n = numbers(event);
        let (code, value) = (n[0] as u32, n[1]);
        if event.starts_with('A') {
            let at = self.axes.iter().position(|a| a.0 == code).expect("an axis");
            let (_, min, max) = self.axes[at];
            self.pad.axes[at] = (2.0 * value - min - max) / (max - min);
        } else {
            let at = self.buttons.iter().position(|&b| b == code).expect("a button");
            self.pad.buttons[at] = value;
        }
        self.pad.timestamp += 1.0;
    }
}

/// The simulator and what is plugged in.
struct Rig {
    sim: Sim,
    devices: Vec<Device>,
    pads: Vec<Pad>,
}

impl Rig {
    /// The clock is held from here on: the time from frame to frame is the
    /// test's, whatever the machine's load. The throttle follows a lever at
    /// a rate, and where it is at a recording's end depends on that time.
    fn new(query: &str) -> Rig {
        let sim = headless::settled(&format!("{query}&date=2026-04-20&time=17:30&{}", headless::PLAIN), headless::SMALL);
        hold_clock();
        Rig { sim, devices: Vec::new(), pads: Vec::new() }
    }

    fn plug(&mut self, recording: &'static str) {
        let index = 1 << 16 | self.devices.len() as u32;
        self.devices.push(Device::new(recording, index));
        self.frames(3);
    }

    fn frame(&mut self) {
        let pads = self.pads.iter().chain(self.devices.iter().map(|d| &d.pad));
        self.sim.set_pads(pads.cloned().collect());
        skip_clock(FRAME);
        self.sim.fly();
    }

    fn frames(&mut self, n: usize) {
        (0..n).for_each(|_| self.frame());
    }

    /// Plays a part of a device's recording, at its own pace, and two
    /// frames more; what `see` sees in each frame.
    fn play<T>(&mut self, recording: &'static str, part: &str, see: impl Fn(&Sim) -> T) -> Vec<T> {
        let at = self.devices.iter().position(|d| std::ptr::eq(d.recording, recording)).expect("it is plugged in");
        let events = self.devices[at].part(part);
        self.run(at, &events, see)
    }

    /// The same from its end to its start.
    fn rewind<T>(&mut self, recording: &'static str, part: &str, see: impl Fn(&Sim) -> T) -> Vec<T> {
        let at = self.devices.iter().position(|d| std::ptr::eq(d.recording, recording)).expect("it is plugged in");
        let events = self.devices[at].part(part);
        let end = events.last().expect("an event").0;
        let events: Vec<_> = events.into_iter().rev().map(|(ms, event)| (end - ms, event)).collect();
        self.run(at, &events, see)
    }

    fn run<T>(&mut self, at: usize, events: &[(f64, &'static str)], see: impl Fn(&Sim) -> T) -> Vec<T> {
        let frames = (events.last().expect("an event").0 / FRAME) as usize + 3;
        let mut left = events.iter().peekable();
        self.devices[at].pad.buttons.fill(0.0);
        (0..frames)
            .map(|n| {
                while let Some((_, event)) = left.next_if(|(ms, _)| *ms <= n as f64 * FRAME) {
                    self.devices[at].take(event);
                }
                self.frame();
                see(&self.sim)
            })
            .collect()
    }

    fn control(&self, name: &str) -> f64 {
        control(name)(&self.sim)
    }
}

fn control(name: &str) -> impl Fn(&Sim) -> f64 {
    move |sim| headless::control(sim, name)
}

fn least(values: &[f64]) -> f64 {
    values.iter().copied().fold(f64::INFINITY, f64::min)
}

fn most(values: &[f64]) -> f64 {
    values.iter().copied().fold(f64::NEG_INFINITY, f64::max)
}

/// Whether the least of them comes before the most.
fn falls_first(values: &[f64]) -> bool {
    let at = |v: f64| values.iter().position(|&w| w == v);
    at(least(values)) < at(most(values))
}

/// The stick alone, on a parked aircraft: every control of it, each way.
#[test]
fn the_stick_has_every_control() {
    let mut rig = Rig::new("?still&aircraft=pc21");
    rig.plug(STICK);
    assert_eq!(text(&rig.sim, "pad"), "VKBsim Gladiator EVO R");
    let help = text(&rig.sim, "help-rows");
    for name in ["TWIST", "THROTTLE", "TRIGGER", "A3 ↑ ↓", "A4 ↑", "F3"] {
        assert!(help.contains(name), "{name} is not in {help}");
    }
    assert!(!help.contains("L2") && !help.contains("left stick"), "{help}");

    // The whole of each axis, to its stops, and back to the middle.
    for (part, name, falls) in [("roll", "roll", true), ("pitch", "pitch", false), ("twist", "yaw", true)] {
        let seen = rig.play(STICK, part, control(name));
        assert_eq!((least(&seen), most(&seen)), (-1.0, 1.0), "{name}");
        assert_eq!(falls_first(&seen), falls, "{name}");
        assert_eq!(seen.last(), Some(&0.0), "{name} at rest");
    }

    // The lever was left at full: it opens nothing until it moves.
    assert_eq!(rig.control("throttle"), 0.0);
    rig.sim.key_down("KeyR", "r", false);
    rig.frames(30);
    rig.sim.key_up("KeyR");
    let set = rig.control("throttle");
    rig.frames(30);
    assert!(set > 0.05 && set < 0.95 && rig.control("throttle") == set, "{set}");
    let seen = rig.play(STICK, "lever", control("throttle"));
    assert_eq!(seen.last(), Some(&0.0));
    let seen = rig.rewind(STICK, "lever", control("throttle"));
    assert_eq!((least(&seen), most(&seen)), (0.0, 1.0));
    // But for what the hand and the sensor shake.
    assert!(seen.windows(2).all(|w| w[1] > w[0] - 0.01), "{seen:?}");
    rig.play(STICK, "lever", |_| ());

    // The trigger is the brakes here, and its second stage changes nothing.
    let seen = rig.play(STICK, "trigger", control("brake"));
    assert_eq!((most(&seen), seen.last()), (1.0, Some(&0.0)));

    // The hat looks, the same way as two switches and as two axes.
    for part in ["hat", "look"] {
        let look = |sim: &Sim| [0, 1].map(|i| flight(sim)["look"][i].as_f64().unwrap());
        let start = look(&rig.sim);
        let seen = rig.play(STICK, part, look);
        let first = seen.iter().find(|v| **v != start).expect("the view turns");
        assert!(first[1] > start[1] && first[0] == start[0], "{part}: up first, {start:?} to {first:?}");
        let side = seen.iter().find(|v| v[0] != start[0]).expect("it turns to the side");
        let right = if side[0] > start[0] { "+" } else { "-" };
        assert_eq!(right, "+", "{part}: then right");
        rig.play(STICK, "C1", |_| ());
        rig.frames(90);
        assert_eq!(look(&rig.sim), [0.0, 0.0], "C1 looks ahead again");
    }

    // Trims, flaps, airbrake, view.
    let trims = |sim: &Sim| ["trim", "roll_trim"].map(|name| control(name)(sim));
    let start = trims(&rig.sim);
    let seen = rig.play(STICK, "A3", trims);
    let first = |i: usize| seen.iter().map(|t| t[i]).find(|&t| t != start[i]).expect("a trim moves");
    assert!(first(0) < start[0] && first(1) > start[1], "up is nose down, right is right: {seen:?}");
    let camera = |sim: &Sim| flight(sim)["camera"].clone();
    let before = camera(&rig.sim);
    rig.play(STICK, "B1", |_| ());
    assert_ne!(camera(&rig.sim), before);
    let seen = rig.play(STICK, "A4", |sim| ["flaps", "airbrake", "gear"].map(|name| control(name)(sim)));
    assert!(seen.windows(2).any(|w| w[1][0] > w[0][0]), "A4 back lowers the flaps");
    assert_eq!(seen.last().map(|c| [c[1], c[2]]), Some([1.0, 1.0]), "the airbrake's and the gear's levers");
}

/// A press of the hat A3 trims for level flight, also one that touches a
/// direction of it, and the screen says nothing of it.
#[test]
fn a_press_of_the_hat_trims_for_level_flight() {
    let mut side = None;
    for touched in [None, Some(5), Some(6)] {
        let mut rig = Rig::new("?aircraft=pc21&agl=1500&speed=90");
        rig.plug(STICK);
        rig.frames(30);
        let trims = |rig: &Rig| (rig.control("trim"), rig.control("roll_trim"));
        let start = trims(&rig);
        // The stick's first button is the kernel's 288.
        for (button, frames) in [(Some(9), 1), (touched, 4)] {
            if let Some(button) = button {
                rig.devices[0].take(&format!("K {} 1", 288 + button));
            }
            rig.frames(frames);
        }
        for button in [Some(9), touched].into_iter().flatten() {
            rig.devices[0].take(&format!("K {} 0", 288 + button));
        }
        rig.frames(90);
        let end = trims(&rig);
        assert!((end.0 - start.0).abs() > 0.005, "{touched:?}: the trim moved: {start:?} to {end:?}");
        assert!((end.1 - *side.get_or_insert(end.1)).abs() < 1e-3, "{touched:?}: a direction touched moves no roll trim: {end:?}");
        assert_eq!(text(&rig.sim, "warning"), "");
    }
}

/// The menus and the list, by the stick alone.
#[test]
fn the_stick_works_the_menus() {
    let mut rig = Rig::new("?still&aircraft=pc21");
    rig.plug(STICK);
    rig.play(STICK, "F3", |_| ());
    assert_eq!(menu(&rig.sim), "Paused");
    let focus = |sim: &Sim| pause(sim)["focus"].as_u64().unwrap();
    for part in ["hat", "look"] {
        let seen = rig.play(STICK, part, focus);
        assert!(seen.windows(2).any(|w| w[0] != w[1]), "{part} moves the focus: {seen:?}");
        // To the side it may have opened nothing: it is the same menu.
        assert_eq!(menu(&rig.sim), "Paused");
    }
    // The trigger chooses, A2 goes back.
    headless::focus_row(&mut rig.sim, "Weather");
    rig.play(STICK, "trigger", |_| ());
    assert_ne!(menu(&rig.sim), "Paused");
    rig.play(STICK, "A2", |_| ());
    assert_eq!(menu(&rig.sim), "Paused");
    rig.play(STICK, "F3", |_| ());
    rig.frames(30);
    assert_eq!(menu(&rig.sim), "");

    // D1 opens the list; the hat chooses in it and does not turn the view.
    rig.play(STICK, "D1", |_| ());
    assert_eq!(flight(&rig.sim)["actions"], true);
    let (row, look) = (flight(&rig.sim)["actions_row"].clone(), flight(&rig.sim)["look"].clone());
    let seen = rig.play(STICK, "hat", |sim| flight(sim)["actions_row"].clone());
    assert!(seen.iter().any(|r| *r != row), "the hat moves the row");
    assert_eq!(flight(&rig.sim)["look"], look);
    rig.play(STICK, "D1", |_| ());
    assert_eq!(flight(&rig.sim)["actions"], false);
}

/// A hand that rests on the stick, or presses a button on it, leaves the
/// autopilot on and does not move the aircraft; a push takes it back.
#[test]
fn a_resting_hand_leaves_the_autopilot_on() {
    let mut rig = Rig::new("?aircraft=pc21&agl=1500");
    rig.plug(STICK);
    let on = |sim: &Sim| flight(sim)["autopilot"] == true;
    let bank = |sim: &Sim| flight(sim)["bank"].as_f64().unwrap();
    // Of 4095, so an eighth of the travel each way, and more on the push.
    let to = |rig: &mut Rig, roll: u32, pitch: u32, frames: usize| {
        rig.devices[0].take(&format!("A 0 {roll}"));
        rig.devices[0].take(&format!("A 1 {pitch}"));
        rig.frames(frames);
    };
    to(&mut rig, 2100, 2010, 5);
    rig.sim.key_down("Backslash", "\\", false);
    rig.sim.key_up("Backslash");
    rig.frames(300);
    assert!(on(&rig.sim), "it engages");
    let before = bank(&rig.sim);
    for (roll, pitch) in [(2300, 2050), (1800, 2250), (2050, 1800), (2300, 2300)] {
        to(&mut rig, roll, pitch, 60);
        assert!(on(&rig.sim), "the hand at {roll}, {pitch}");
        assert!((bank(&rig.sim) - before).abs() < 1.0, "the wings: {before} to {}", bank(&rig.sim));
    }
    to(&mut rig, 3100, 2050, 3);
    assert!(!on(&rig.sim), "a push");
}

/// In the air: the stick banks and pitches the aircraft; pulled out it
/// leaves the controls in the middle, and the Deck's own fly on; back in,
/// it flies again.
#[test]
fn a_flight_with_two_pads() {
    let mut rig = Rig::new("?aircraft=pc21&agl=1500");
    rig.pads.push(headless::pad("Steam Deck (STANDARD GAMEPAD Vendor: 28de Product: 1205)", "standard"));
    rig.plug(STICK);
    let shown = |name: &'static str| move |sim: &Sim| flight(sim)[name].as_f64().unwrap();
    let throttle = rig.control("throttle");
    let bank = rig.play(STICK, "roll", shown("bank"));
    assert!(least(&bank) < -20.0, "it banks left first: {}", least(&bank));
    assert!(bank.last().unwrap() > &(least(&bank) + 20.0), "then right");
    assert_eq!(text(&rig.sim, "pad"), "VKBsim Gladiator EVO R");
    assert_eq!(rig.control("throttle"), throttle, "a lever nobody moved");
    let before = shown("pitch")(&rig.sim);
    let pitch = rig.play(STICK, "pitch", shown("pitch"));
    assert!(most(&pitch) > before + 5.0, "stick back raises the nose: {before} to {}", most(&pitch));

    // The Deck's stick, moved, takes over; the Gladiator lies at rest.
    rig.pads[0].axes[0] = 1.0;
    rig.pads[0].timestamp = 1e6;
    rig.frames(30);
    assert_eq!((text(&rig.sim, "pad").as_str(), rig.control("roll")), ("Steam Deck", 1.0));
    rig.pads[0].axes[0] = 0.0;
    rig.frames(30);
    assert_eq!(text(&rig.sim, "pad"), "Steam Deck", "a stick at rest takes nothing");

    // The Gladiator, gone in the middle of a turn.
    let events = rig.devices[0].part("roll");
    let turn: Vec<_> = events.into_iter().take_while(|(ms, _)| *ms < 700.0).collect();
    let seen = rig.run(0, &turn, control("roll"));
    assert!(least(&seen) < -0.5, "{seen:?}");
    let throttle = rig.control("throttle");
    let gone = rig.devices.remove(0);
    rig.frames(60);
    assert_eq!((rig.control("roll"), rig.control("throttle")), (0.0, throttle));
    assert_eq!(text(&rig.sim, "pad"), "Steam Deck");
    drop(gone);
    rig.plug(STICK);
    rig.frames(30);
    assert_eq!((rig.control("roll"), rig.control("throttle")), (0.0, throttle));
    assert_eq!(least(&rig.play(STICK, "roll", control("roll"))), -1.0);
}

/// The throttle beside the stick, beside the Deck's own controls, and by
/// itself: its levers and its switches do the same.
#[test]
fn the_throttle_goes_with_whatever_flies() {
    let mut rig = Rig::new("?still&aircraft=pc21");
    rig.plug(THROTTLE);
    for with in ["nothing", "the Deck", "the stick"] {
        match with {
            "the Deck" => rig.pads.push(headless::pad("Steam Deck (STANDARD GAMEPAD Vendor: 28de Product: 1205)", "standard")),
            "the stick" => {
                rig.pads.clear();
                rig.plug(STICK);
                assert_eq!(rig.control("throttle"), 0.0, "the stick's own lever, at full, is not the one in use");
            }
            _ => {}
        }
        rig.frames(3);
        for part in ["levers", "left", "right"] {
            let seen = rig.play(THROTTLE, part, control("throttle"));
            assert_eq!((most(&seen), seen.last()), (1.0, Some(&0.0)), "{part} with {with}");
        }
        // The brake switch: forward stows the airbrake, back puts it out.
        let seen = rig.play(THROTTLE, "BRK", control("airbrake"));
        assert_eq!((least(&seen), seen.last()), (0.0, Some(&1.0)), "with {with}");
        // The gear's lever: up, then down, whatever it was.
        let seen = rig.play(THROTTLE, "LEVER", control("gear"));
        assert_eq!((most(&seen), seen.last()), (1.0, Some(&0.0)), "with {with}");
        assert!(rig.play(THROTTLE, "SW1", control("flaps")).windows(2).any(|w| w[1] > w[0]) || with != "nothing");
        // Each click of the encoder is a press of 40 ms: up, then down.
        let start = rig.control("trim");
        let seen = rig.play(THROTTLE, "EN1", control("trim"));
        assert!(seen.iter().any(|&t| t != start), "the trim with {with}");
        let help = text(&rig.sim, "help-rows");
        let names: &[&str] = match with {
            "nothing" => &["THROTTLE", "SW1 ↑"],
            "the Deck" => &["R1 L1", "/ THROTTLE", "/ SW1 ↑"],
            // The stick's own names first; the levers that have a place
            // for each way before its buttons.
            _ => &["STICK", "THROTTLE", "A4 ↑", "LEVER ↑ ↓", "BRK"],
        };
        for name in names {
            assert!(help.contains(name), "with {with}, {name} is not in {help}");
        }
    }
    // The stick's own lever takes the throttle when it is moved, and the
    // STECS takes it back; neither jumps.
    for (device, part) in [(STICK, "lever"), (THROTTLE, "levers"), (STICK, "lever")] {
        rig.sim.key_down("KeyR", "r", false);
        rig.frames(20);
        rig.sim.key_up("KeyR");
        rig.play(device, part, |_| ());
        rig.frames(30);
        assert_eq!(rig.control("throttle"), 0.0, "{part}, moved to idle");
        let seen = rig.rewind(device, part, control("throttle"));
        assert_eq!(most(&seen), 1.0, "{part}");
        rig.frames(60);
    }
    // And beside a gamepad that flies.
    rig.pads.push(headless::pad("Steam Deck (STANDARD GAMEPAD Vendor: 28de Product: 1205)", "standard"));
    rig.pads[0].axes[0] = 1.0;
    rig.pads[0].timestamp = 1e6;
    rig.frames(30);
    assert_eq!(text(&rig.sim, "pad"), "Steam Deck");
    let seen = rig.play(STICK, "lever", control("throttle"));
    assert_eq!((seen.first(), seen.last()), (Some(&1.0), Some(&0.0)));
    rig.pads.clear();
    rig.frames(3);
    // And the stick flies with it there.
    let seen = rig.play(STICK, "roll", control("roll"));
    assert_eq!((least(&seen), most(&seen)), (-1.0, 1.0));
}

/// In Air Combat the trigger fires.
#[test]
fn the_trigger_fires() {
    let mut rig = Rig::new("?aircraft=f4u&mode=combat&camera=cockpit");
    rig.plug(STICK);
    let fired = |sim: &Sim| json(sim, "data-combat")["fired"].as_u64().unwrap();
    assert_eq!(fired(&rig.sim), 0);
    rig.play(STICK, "trigger", |_| ());
    let n = fired(&rig.sim);
    assert!(n > 0);
    rig.frames(30);
    assert_eq!(fired(&rig.sim), n, "let go, it stops");
}

/// The throttle's pinky button locks the view on the target from any
/// camera, and lets it go: the head turns ahead and is then free. Free
/// flight has no such view.
#[test]
fn the_pinky_button_locks_the_view_and_lets_it_go() {
    let mut rig = Rig::new("?aircraft=f4u&mode=combat&camera=chase&enemy-fire=off&turbulence=off");
    for _ in 0..900 {
        rig.frame();
        if json(&rig.sim, "data-combat")["ready"] == true { break; }
    }
    rig.plug(STICK);
    rig.plug(THROTTLE);
    let press = |rig: &mut Rig| {
        for event in ["K 297 1", "K 297 0"] {
            rig.devices[1].take(event);
            rig.frames(3);
        }
    };
    let view = |rig: &Rig| {
        let f = json(&rig.sim, "data-flight");
        (f["camera"].as_str().unwrap().to_string(), f["lock"].clone())
    };
    assert_eq!(view(&rig).0, "Chase");
    press(&mut rig);
    let (camera, lock) = view(&rig);
    assert!(camera == "Cockpit" && !lock.is_null(), "{camera} {lock}");
    // To another target, well off the nose, and back ahead, without a jump.
    rig.sim.key_down("Tab", "Tab", false);
    rig.frames(150);
    rig.sim.key_up("Tab");
    press(&mut rig);
    let mut gaze = Vec::new();
    for _ in 0..300 {
        rig.frame();
        let lock = view(&rig).1;
        if lock.is_null() { break; }
        gaze.push(lock[0].as_f64().unwrap().hypot(lock[1].as_f64().unwrap()));
    }
    let (camera, lock) = view(&rig);
    assert!(camera == "Cockpit" && lock.is_null(), "{camera} {lock}");
    assert!(gaze.last().is_some_and(|&a| a < 0.02) && gaze.windows(2).all(|w| (w[1] - w[0]).abs() < 0.12), "{gaze:?}");
    // Again, on.
    press(&mut rig);
    assert!(!view(&rig).1.is_null());
}

/// The break turn names the button to look back with as the devices print
/// it: the camera button of the stick, and with the throttle its pinky
/// button, which turns the view to the enemy behind from any camera.
#[test]
fn the_break_turn_names_the_button_that_looks_back() {
    let mut rig = Rig::new("?aircraft=bf109&mode=combat&lesson=break&camera=chase");
    let words = |rig: &Rig| json(&rig.sim, "data-lesson")["words"].as_str().unwrap_or_default().to_string();
    rig.plug(STICK);
    let waits = (0..3000).any(|_| {
        rig.frame();
        words(&rig).contains("LOOK BACK")
    });
    assert!(waits && words(&rig).contains("[B1]"), "{}", words(&rig));
    rig.plug(THROTTLE);
    assert!(words(&rig).contains("[PINKY]"), "{}", words(&rig));
    for event in ["K 297 1", "K 297 0"] {
        rig.devices[1].take(event);
        rig.frames(3);
    }
    rig.frames(60);
    let f = json(&rig.sim, "data-flight");
    assert!(f["camera"] == "Cockpit" && f["lock"][0].as_f64().is_some_and(|a| a.abs() > 1.5), "{f}");
}
