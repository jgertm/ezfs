//! A flight goes on in another program (native/swap/README.md): one
//! simulator says all of its flight, and a second takes it up. What the two
//! programs say to each other is tested in `//native/swap:swap_test`.

use headless::{Sim, frames, json as data, pad};
use serde_json::{Value, json};

fn query(more: &str) -> String {
    format!("?date=2026-04-20&time=17:30&{}&{more}", headless::PLAIN)
}

const ALOFT: &str = "lat=37.55&lon=-122.2&agl=600&heading=300";

/// `n` frames at 60 Hz of a clock that is held.
fn fly(sim: &mut Sim, n: usize) {
    for _ in 0..n {
        app::native::skip_clock(1000.0 / 60.0);
        sim.fly();
    }
}

/// What two clocks round a time to.
const CLOCKS: f64 = 1e-6;
/// What the ground does to the enemies' ways: far off it is coarse, and how
/// coarse hangs on when its tiles came (record/README.md, "Limits").
const GROUNDS: f64 = 1e-2;

/// Where two values differ by more than `within`, each with both.
fn differ(a: &Value, b: &Value, within: f64) -> Vec<String> {
    differ_at(a, b, within, "")
}

fn differ_at(a: &Value, b: &Value, within: f64, at: &str) -> Vec<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => x.iter().flat_map(|(k, v)| differ_at(v, &y.get(k).cloned().unwrap_or_default(), within, &format!("{at}.{k}"))).collect(),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().flat_map(|(n, (v, w))| differ_at(v, w, within, &format!("{at}.{n}"))).collect(),
        (Value::Number(x), Value::Number(y)) if (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() <= within * x.as_f64().unwrap().abs().max(1.0) => Vec::new(),
        _ if a == b => Vec::new(),
        _ => vec![format!("{at}: {a} and {b}")],
    }
}

fn told(sim: &Sim) -> Value {
    serde_json::to_value(sim.hand_over()).unwrap()
}

fn read(json: &str) -> Value {
    serde_json::from_str(json).unwrap()
}

/// The flight that `query` starts, flown by `pilot`, in two simulators: one
/// hands it over, and both then fly `n` frames more.
fn on_both_sides(query: &str, n: usize, pilot: impl Fn(&mut Sim)) -> (Value, Value) {
    let mut old = headless::loaded(query, headless::SMALL);
    app::native::hold_clock();
    pilot(&mut old);
    let left = told(&old);
    assert!(old.may_hand_over());
    fly(&mut old, n);
    let there = old.flight_json();
    drop(old);
    let (mut new, handover, why) = headless::take_up(&left.to_string(), headless::SMALL);
    assert_eq!(why, None);
    let same = told(&new);
    for part in ["address", "place", "flight", "combat", "lesson", "tutorial"] {
        assert_eq!(same[part], left[part], "{part}");
    }
    fly(&mut new, 5);
    assert_eq!(told(&new)["flight"], left["flight"], "the flight is held");
    new.release(&handover);
    fly(&mut new, n);
    // A flight that stands for a lesson's words has not seen the hands yet.
    let flown = |json: &str| {
        let mut flown = read(json);
        flown.as_object_mut().unwrap().remove("trigger_safe").expect("what the hand holds");
        flown
    };
    (flown(&there), flown(&new.flight_json()))
}

#[test]
fn a_flight_goes_on_as_it_was() {
    let (old, new) = on_both_sides(&query(&format!("{ALOFT}&clouds=FEW030&auto-rudder=on")), 120, |sim| {
        let mut stick = pad("stick", "standard");
        (stick.axes[0], stick.axes[1]) = (0.5, 0.2);
        sim.set_pads(vec![stick.clone()]);
        fly(sim, 60);
        (stick.axes[0], stick.axes[1], stick.timestamp) = (0.0, 0.0, 2.0);
        sim.set_pads(vec![stick]);
        headless::press(sim, "KeyC", "c");
        fly(sim, 60);
    });
    assert_eq!(differ(&old, &new, CLOCKS), Vec::<String>::new(), "two seconds later");
    assert_eq!(new["auto_rudder"]["on"], true, "{}", new["auto_rudder"]);
}

#[test]
fn a_round_of_air_combat_goes_on_with_its_score() {
    let (old, new) = on_both_sides(&query("mode=combat&aircraft=f4u&airport=KHAF"), 60, |sim| {
        sim.key_down("Space", " ", false);
        fly(sim, 90);
        assert!(!sim.quiet(), "the guns fire");
        sim.key_up("Space");
        fly(sim, 30);
    });
    assert!(!old["combat"]["enemies"].as_array().unwrap().is_empty());
    assert!(old["combat"]["fired"].as_u64().unwrap() > 60, "{}", old["combat"]["fired"]);
    assert_eq!(differ(&old, &new, GROUNDS), Vec::<String>::new(), "a second later");
}

#[test]
fn a_lesson_goes_on_at_its_step() {
    let (old, new) = on_both_sides(&query("aircraft=f4u&mode=combat&lesson=guns"), 60, |sim| {
        headless::until(sim, 900, "the step on its ground", |sim| data(sim, "data-combat")["ready"] == true && sim.may_hand_over());
        fly(sim, 30);
        assert_eq!(told(sim)["lesson"][0]["step"], 0, "{}", told(sim)["lesson"]);
    });
    assert_eq!(differ(&old, &new, CLOCKS), Vec::<String>::new(), "a second later");
}

/// An older version's words lack what is new, and this one's may have what
/// an older one does not know.
#[test]
fn a_field_that_is_missing_takes_its_default_and_one_unknown_is_passed_over() {
    let mut old = headless::loaded(&query(ALOFT), headless::SMALL);
    fly(&mut old, 30);
    let mut left = told(&old);
    drop(old);
    let fields = left.as_object_mut().unwrap();
    for gone in ["hands", "exposure", "level", "menu", "tutorial", "lesson"] {
        assert!(fields.remove(gone).is_some(), "{gone}");
    }
    fields.insert("of tomorrow".into(), json!({"a": 1}));
    let (mut new, handover, why) = headless::take_up(&left.to_string(), headless::SMALL);
    assert_eq!(why, None);
    new.release(&handover);
    fly(&mut new, 1);
    assert_eq!(told(&new)["address"], left["address"]);
}

#[test]
fn a_flight_that_cannot_be_read_starts_anew_at_its_place() {
    let mut old = headless::loaded(&query(ALOFT), headless::SMALL);
    fly(&mut old, 30);
    let left = told(&old);
    drop(old);
    let broken = [("flight", json!({"state": "of tomorrow"})), ("format", json!(4_000_000)), ("shape", json!([1, 1]))];
    for (part, value) in broken {
        let mut left = left.clone();
        left[part] = value;
        let (new, _, why) = headless::take_up(&left.to_string(), headless::SMALL);
        assert!(why.is_some(), "{part}");
        let (at, was) = (told(&new)["place"].clone(), &left["place"]);
        let off = |key: &str| (at[key].as_f64().unwrap() - was[key].as_f64().unwrap()).abs();
        assert!(off("lat") < 1e-3 && off("lon") < 1e-3 && off("agl") < 5.0 && off("heading") < 1.0 && off("speed") < 8.0, "{part}: {at} for {was}");
    }
}

/// The new program starts with the lever anywhere: what matters is where it
/// is against where the old one had it.
#[test]
fn a_lever_moved_meanwhile_is_run_to_and_one_left_alone_moves_nothing() {
    let throttle = |sim: &Sim| headless::control(sim, "throttle");
    // The Gladiator's axes as the system numbers them (tests/sticks/gladiator.txt): the third is its lever.
    let lever = |at: f64, index: u32| {
        let mut axes = vec![0.0; 10];
        axes[2] = 2.0 * at - 1.0;
        input::Pad { index, axes, buttons: vec![0.0; 80], timestamp: 1.0 + at, ..pad("VKBsim Gladiator EVO R (Vendor: 231d Product: 0200)", "") }
    };
    let comes = |a: f64, b: f64| assert!((a - b).abs() < 0.03, "{a} for {b}");
    let mut old = headless::loaded(&query(ALOFT), headless::SMALL);
    app::native::hold_clock();
    old.set_pads(vec![lever(0.3, 0)]);
    fly(&mut old, 10);
    old.set_pads(vec![lever(0.7, 0)]);
    fly(&mut old, 60);
    comes(throttle(&old), 0.7);
    let left = told(&old).to_string();
    drop(old);
    for (at, first) in [(0.7, 0.7), (0.2, 0.7)] {
        let (mut new, handover, _) = headless::take_up(&left, headless::SMALL);
        app::native::hold_clock();
        // The device has another number here.
        new.set_pads(vec![lever(at, 3)]);
        fly(&mut new, 10);
        assert_eq!(told(&new)["hands"]["lever"]["of"], 0, "held: nothing takes the throttle");
        new.release(&handover);
        fly(&mut new, 1);
        assert!((throttle(&new) - first).abs() < 0.05, "{} with the lever at {at}", throttle(&new));
        fly(&mut new, 60);
        comes(throttle(&new), at);
        frames(&mut new, 1);
    }
}

/// Whatever is held down as the new program takes the flight, or pressed
/// while it stands, does nothing until it is let go and pressed again.
#[test]
fn a_trigger_and_buttons_that_are_held_do_nothing() {
    let controls = |sim: &Sim| data(sim, "data-controls");
    let fired = |sim: &Sim| told(sim)["combat"]["fired"].as_u64().unwrap();
    // All but the bumpers, which move the throttle as long as they are held,
    // and Start, which pauses the flight at any time.
    let holds = |from: usize, time: f64| {
        let buttons = (0..17).map(|b| f64::from(u8::from(b >= from && ![4, 5, 9].contains(&b)))).collect();
        input::Pad { buttons, timestamp: time, ..pad("Test pad (STANDARD GAMEPAD Vendor: 045e Product: 028e)", "standard") }
    };
    let mut old = headless::loaded(&query("mode=combat&aircraft=f4u&airport=KHAF"), headless::SMALL);
    app::native::hold_clock();
    fly(&mut old, 30);
    let left = told(&old);
    let before = controls(&old);
    drop(old);
    // Held since before the new program, and pressed as it holds the flight.
    for at_first in [0, 17] {
        let (mut new, handover, _) = headless::take_up(&left.to_string(), headless::SMALL);
        app::native::hold_clock();
        new.set_pads(vec![holds(at_first, 1.0)]);
        fly(&mut new, 3);
        new.set_pads(vec![holds(0, 2.0)]);
        fly(&mut new, 3);
        new.release(&handover);
        fly(&mut new, 60);
        assert_eq!(fired(&new), left["combat"]["fired"].as_u64().unwrap(), "no round");
        assert_eq!(headless::menu(&new), "");
        for control in ["gear", "flaps", "throttle", "airbrake"] {
            assert_eq!(controls(&new)[control], before[control], "{control}");
        }
        // Let go, and pulled again.
        new.set_pads(vec![holds(17, 3.0)]);
        fly(&mut new, 3);
        let mut pulls = holds(17, 4.0);
        pulls.buttons[0] = 1.0;
        new.set_pads(vec![pulls]);
        fly(&mut new, 30);
        assert!(fired(&new) > left["combat"]["fired"].as_u64().unwrap(), "it fires");
    }
}
