//! The fighter lessons in the simulator, without a browser and without a GPU
//! (`//app:headless`): an address and the menu start one, a pilot with a
//! stick flies to the mark that is drawn, a mistake starts the step again,
//! and the menu marks the one done. That each lesson teaches what works is
//! tested in `//lessons:flown_test`.

use headless::{Sim, act, flight, frames, json as data, key, loaded, menu, pad, press, until};
use serde_json::Value;

const RATE: f64 = 50.0;

fn start(more: &str) -> Sim {
    let mut sim = loaded(&format!("?aircraft=f4u&date=2026-04-20&time=17:30&stepped={RATE}&camera=cockpit&{}{more}", headless::PLAIN), headless::SMALL);
    frames(&mut sim, 1);
    sim
}

fn lesson(sim: &Sim) -> Value {
    sim.body("data-lesson").map_or(Value::Null, |_| data(sim, "data-lesson"))
}

fn step(sim: &mut Sim) {
    sim.steps(1);
    until(sim, 60, "a step", |sim| sim.body("data-steps").as_deref() == Some("0"));
}

/// Until the flight goes on from the step's start.
fn begun(sim: &mut Sim, step_number: u64) {
    until(sim, 900, "the step on its ground", |sim| data(sim, "data-combat")["ready"] == true);
    (0..400).any(|_| {
        step(sim);
        lesson(sim)["stands"] == false
    });
    assert_eq!((lesson(sim)["step"].as_u64(), &lesson(sim)["stands"]), (Some(step_number), &Value::Bool(false)), "{}", lesson(sim));
}

/// The stick held toward a place in the picture, banked to it and pulled.
fn toward(sim: &Sim, stick: &mut input::gamepad::Pad, [x, y]: [f64; 2]) {
    let bank = flight(sim)["bank"].as_f64().unwrap();
    let banked = (x * 1.6 * 300.0).clamp(-75.0, 75.0);
    stick.axes[0] = ((banked - bank) * 0.04).clamp(-1.0, 1.0);
    stick.axes[1] = (y * 2.0 + x.abs().min(0.5) * 0.8 + 0.1).clamp(-0.4, 0.8);
    stick.timestamp += 1.0;
}

fn mark(sim: &Sim) -> Option<[f64; 2]> {
    let m = &lesson(sim)["mark"];
    Some([m[0].as_f64()?, m[1].as_f64()?])
}

#[test]
fn an_address_starts_a_lesson_and_the_mark_leads_through_its_first_step() {
    let mut sim = start("&mode=combat&lesson=guns");
    let l = lesson(&sim);
    assert_eq!((&l["lesson"], &l["stands"]), (&"guns".into(), &true.into()), "{l}");
    assert_eq!((&l["rep"], &l["of"]), (&0.into(), &5.into()), "{l}");
    begun(&mut sim, 0);
    // One enemy, ahead, and the flight still and clear.
    let c = data(&sim, "data-combat");
    assert_eq!(c["targets"].as_array().unwrap().len(), 1, "{c}");
    assert_eq!(data(&sim, "data-weather")["wind"], serde_json::json!([0.0, 0.0, 0.0]));
    let mut stick = pad("stick", "standard");
    let done = (0..(40.0 * RATE) as usize).any(|_| {
        toward(&sim, &mut stick, mark(&sim).unwrap_or([0.5, 0.2]));
        sim.set_pads(vec![stick.clone()]);
        step(&mut sim);
        lesson(&sim)["step"] == 1
    });
    assert!(done, "{} {}", lesson(&sim), data(&sim, "data-combat"));
    assert!(lesson(&sim)["words"].as_str().unwrap().contains("[A]"), "{}", lesson(&sim));
}

/// Upright and across, on the smallest phones, the panel is clear of the
/// radar with each lesson's words, and with the coach's gauges.
#[test]
fn between_the_touch_controls_the_radar_is_below_the_panel() {
    for (size, css) in [((750, 1106), (375.0, 553.0)), ((1334, 750), (667.0, 375.0))] {
        let mut sim = loaded(&format!("?aircraft=f4u&mode=combat&lesson=break&date=2026-04-20&time=17:30&stepped={RATE}&camera=cockpit&{}", headless::PLAIN), size);
        sim.show_touch(Some(css));
        until(&mut sim, 900, "the lesson on its ground", |sim| data(sim, "data-combat")["ready"] == true && sim.lesson_and_radar().is_some());
        for stands in [true, false] {
            if !stands {
                begun(&mut sim, 0);
            }
            frames(&mut sim, 2);
            let (panel, [_, top, _, height]) = sim.lesson_and_radar().expect("a panel and the radar");
            assert!(top >= panel && top + height < 0.7 * size.1 as f32, "{css:?} {stands}: panel to {panel}, radar {top} to {}", top + height);
        }
    }
}

/// The longest warnings lie on neither the radar nor the score, in a round
/// and in a lesson, on the smallest phones and on a wide screen.
#[test]
fn a_warning_is_clear_of_the_radar_and_the_score() {
    let meet = |a: [f32; 4], b: [f32; 4]| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
    for (size, css) in [((750, 1106), Some((375.0, 553.0))), ((1334, 750), Some((667.0, 375.0))), ((1280, 800), None)] {
        for more in ["", "&lesson=break"] {
            let mut sim = loaded(&format!("?aircraft=f4u&mode=combat{more}&date=2026-04-20&time=17:30&stepped={RATE}&camera=cockpit&{}", headless::PLAIN), size);
            sim.show_touch(css);
            until(&mut sim, 900, "the round on its ground", |sim| data(sim, "data-combat")["ready"] == true && sim.warning_places("STALL").is_some());
            for words in ["RIGHT AILERON LOST", "RIGHT WING TIP LOST", "FLAPS OVERSPEED", "STALL"] {
                let (lines, score, radar) = sim.warning_places(words).unwrap();
                for line in &lines {
                    let inside = line[0] >= 0.0 && line[0] + line[2] <= size.0 as f32 && line[1] + line[3] < 0.6 * size.1 as f32;
                    assert!(inside && !meet(*line, score) && !meet(*line, radar), "{css:?} {more} {words}: {lines:?}, score {score:?}, radar {radar:?}");
                }
            }
        }
    }
}

#[test]
fn a_mistake_starts_the_step_again_and_the_menu_starts_and_ends_lessons() {
    let mut sim = start("");
    assert_eq!(lesson(&sim), Value::Null);
    key(&mut sim, "Escape");
    act(&mut sim, "row", "Fighter lessons");
    assert_eq!(menu(&sim), "Fighter lessons");
    act(&mut sim, "row", "HIGH YO-YO");
    until(&mut sim, 900, "the menu closed", |sim| menu(sim).is_empty());
    assert!(sim.address().contains("lesson=high-yo-yo") && sim.address().contains("mode=combat"), "{}", sim.address());
    begun(&mut sim, 0);
    // Straight into the ground.
    let mut stick = pad("stick", "standard");
    stick.axes[1] = -1.0;
    sim.set_pads(vec![stick.clone()]);
    let again = (0..(60.0 * RATE) as usize).any(|_| {
        step(&mut sim);
        lesson(&sim)["again"] == true
    });
    assert!(again, "{}", flight(&sim));
    sim.set_pads(vec![pad("stick", "standard")]);
    begun(&mut sim, 0);
    assert_eq!((&lesson(&sim)["mistakes"], &flight(&sim)["crashed"]), (&1.into(), &false.into()));
    // Enter starts it again at any time.
    press(&mut sim, "Enter", "Enter");
    frames(&mut sim, 2);
    assert_eq!(lesson(&sim)["stands"], true);

    key(&mut sim, "Escape");
    act(&mut sim, "row", "Fighter lessons");
    act(&mut sim, "row", "End lesson");
    until(&mut sim, 900, "the lesson over", |sim| menu(sim).is_empty() && sim.body("data-lesson").is_none() && sim.body("data-combat").is_none());
    assert!(!sim.address().contains("lesson") && !sim.address().contains("combat"), "{}", sim.address());
    assert_eq!(flight(&sim)["crashed"], false);
}
