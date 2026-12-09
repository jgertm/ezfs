//! The instruments' strip with the touch controls (`Sim::show_touch`):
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
