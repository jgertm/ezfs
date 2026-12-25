//! The instruments' strip, with the touch controls (`Sim::show_touch`):
//! what it shows and in how many rows, on phones both ways and on a
//! tablet both ways. Each window is its CSS size times the device's
//! pixel ratio. The controls are laid out without safe-area insets.

use headless::{Sim, frames};
use serde_json::Value;

/// A viewport in CSS pixels, its device pixel ratio, and the readouts
/// and rows of the strip wanted there.
struct Case {
    name: &'static str,
    css: (u32, u32),
    ratio: u32,
    shows: &'static [&'static str],
    rows: usize,
}

const SIX: &[&str] = &["IAS KT", "ALT FT", "HDG", "VS FPM", "TRIM", "FLAPS"];
const FOUR: &[&str] = &["IAS KT", "ALT FT", "HDG", "VS FPM"];

const CASES: [Case; 4] = [
    Case { name: "iPhone SE on its side", css: (667, 375), ratio: 2, shows: SIX, rows: 2 },
    Case { name: "iPhone 14 upright", css: (390, 844), ratio: 3, shows: FOUR, rows: 1 },
    Case { name: "iPad Pro 11-inch", css: (1210, 834), ratio: 2, shows: SIX, rows: 1 },
    Case { name: "iPad Pro 11-inch upright", css: (834, 1210), ratio: 2, shows: SIX, rows: 1 },
];

fn drawn(sim: &mut Sim, case: &Case) -> Value {
    let (w, h) = case.css;
    sim.resize(case.ratio * w, case.ratio * h);
    sim.show_touch(Some((w as f64, h as f64)));
    frames(sim, 2);
    sim.touch_drawn()
}

#[test]
fn the_strip_shows_its_readouts_in_its_rows() {
    let mut sim = headless::loaded(&format!("still&{}", headless::PLAIN), headless::SMALL);
    for case in &CASES {
        let d = drawn(&mut sim, case);
        let shows: Vec<&str> = d["shows"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(shows, case.shows, "{}", case.name);
        // A row is a readout over its label: their cap heights and the
        // room between them.
        let (value, label) = (d["sizes"][0].as_f64().unwrap(), d["sizes"][1].as_f64().unwrap());
        let strip = &d["strip"];
        let height = strip[3].as_f64().unwrap() - strip[1].as_f64().unwrap();
        let rows = (height / (value + label + 3.0)).floor() as usize;
        assert_eq!(rows, case.rows, "{}: {height:.0} px high, {value:.0} and {label:.0} a row", case.name);
    }
}

/// Without the touch controls no readout runs into the next one or out of
/// the window, however narrow it is: the Talon has the longest values.
#[test]
fn the_readouts_of_a_narrow_window_stay_apart() {
    for aircraft in ["f4u", "t38a"] {
        let mut sim = headless::loaded(&format!("still&aircraft={aircraft}&agl=3000&{}", headless::PLAIN), headless::SMALL);
        for (w, h) in [(390, 780), (640, 400), (960, 540), (1280, 800), (1920, 1080), (3024, 1726)] {
            sim.resize(w, h);
            frames(&mut sim, 2);
            let all = sim.readouts();
            assert!(all.len() >= 9, "{aircraft}: {all:?}");
            for (i, (id, [left, top, width, height], drawn)) in all.iter().enumerate() {
                let what = format!("{aircraft}, {w} by {h}: {id}");
                assert!(drawn < width, "{what} is {drawn} wide in {width}");
                assert!(*left >= 0.0 && left + width <= w as f32 && *top >= 0.0 && top + height <= h as f32, "{what} is out of the window");
                for (other, [l, t, wide, high], _) in &all[i + 1..] {
                    let apart = left + width <= l + 0.5 || l + wide <= left + 0.5 || top + height <= t + 0.5 || t + high <= top + 0.5;
                    assert!(apart, "{what} runs into {other}");
                }
            }
            let rows = all.iter().map(|(_, [_, top, ..], _)| *top as i32).collect::<std::collections::BTreeSet<_>>().len();
            assert_eq!(rows == 1, w >= 960, "{aircraft}, {w} by {h}: {rows} rows");
        }
    }
}
