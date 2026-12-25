//! The autopilot's panel, worked as a player does, from the list to the
//! flight: with a gamepad on a screen of the Deck's size, with the keys on a
//! desktop, and with taps on a phone. The outputs have a picture of each
//! state, made from the frame's triangles over a plain sky and ground.

mod raster;

use app::native::skip_clock;
use headless::{Sim, flight, key, step};
use raster::{raster_over, write};
use serde_json::{Value, json};

/// 2026-06-21 17:00 UTC.
const BEGINS: f64 = 1_782_061_200.0;

/// How the panel is worked.
enum By {
    Keys,
    Pad(input::Pad),
    Taps,
}

struct Player {
    sim: Sim,
    by: By,
    /// Device pixels of the window for each of the page's.
    ratio: f32,
    name: &'static str,
    count: usize,
}

/// A Skyhawk's flight over the Bay at 50 m/s, 900 m up, down at 500 ft/min
/// from its hundredth second.
fn trace() -> Vec<u8> {
    let reports: Vec<Value> = (0..200)
        .map(|n| {
            let t = 4.0 * n as f64;
            let feet = 3000.0 - 500.0 / 60.0 * (t - 100.0).clamp(0.0, 180.0);
            json!([t, 37.5 + 0.0018 * n as f64, -122.2, (feet / 25.0).round() * 25.0, 97.2, 0.0, 0, 0, null, "adsb_icao", feet - 50.0])
        })
        .collect();
    json!({"icao": "abcdef", "t": "C172", "timestamp": BEGINS, "trace": reports}).to_string().into_bytes()
}

/// Frames, a sixtieth of a second after one another.
fn pass(sim: &mut Sim, n: usize) {
    for _ in 0..n {
        skip_clock(1000.0 / 60.0);
        sim.fly();
    }
}

impl Player {
    fn start(name: &'static str, query: &str) -> Player {
        let (size, by, ratio) = match name {
            "desktop" => ((1920, 1080), By::Keys, 1.0),
            "deck" => ((1280, 800), By::Pad(headless::pad("Fake Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)", "standard")), 1.0),
            _ => ((1334, 750), By::Taps, 2.0),
        };
        let mut sim = headless::start(&format!("?stepped&sound=off&camera=chase&{}&detail=0.01{query}", headless::PLAIN), size);
        if matches!(by, By::Taps) {
            sim.show_touch(Some((667.0, 375.0)));
        }
        step(&mut sim);
        if let By::Pad(pad) = &by {
            sim.set_pads(vec![pad.clone()]);
            pass(&mut sim, 2);
        }
        Player { sim, by, ratio, name, count: 0 }
    }

    fn fly(&mut self, seconds: f64) {
        (0..(seconds * 10.0) as usize).for_each(|_| step(&mut self.sim));
    }

    fn hit(&mut self, button: usize, code: &str) {
        match &mut self.by {
            By::Pad(pad) => {
                for value in [1.0, 0.0] {
                    pad.buttons[button] = value;
                    pad.timestamp += 1.0;
                    self.sim.set_pads(vec![pad.clone()]);
                    pass(&mut self.sim, 2);
                }
            }
            _ => {
                key(&mut self.sim, code);
                pass(&mut self.sim, 1);
            }
        }
    }

    fn open(&mut self) {
        self.hit(2, "Digit1");
        assert_eq!(flight(&self.sim)["actions"], true);
    }

    fn rows(&self) -> Vec<String> {
        serde_json::from_value(flight(&self.sim)["actions_rows"].clone()).unwrap()
    }

    /// Chooses the row of `action` and works it, each of `ways` once: -1
    /// left, 1 right, 0 A.
    fn work(&mut self, action: &str, ways: &[i32]) {
        let rows = self.rows();
        let row = rows.iter().position(|r| r == action).unwrap_or_else(|| panic!("no {action} in {rows:?}"));
        if matches!(self.by, By::Taps) {
            let drawn = self.sim.touch_drawn();
            let [left, top, right, bottom]: [f32; 4] = serde_json::from_value(drawn["list_rows"][row].clone()).unwrap_or_else(|e| panic!("{e}: {drawn}"));
            for way in ways {
                let at = match way {
                    -1 => left + (right - left) * 0.04,
                    1 => left + (right - left) * 0.96,
                    _ => (left + right) * 0.5,
                };
                assert!(self.sim.touch_down(9, at * self.ratio, (top + bottom) * 0.5 * self.ratio));
                self.sim.touch_up(9);
                pass(&mut self.sim, 1);
            }
            return;
        }
        for _ in 0..rows.len() {
            if flight(&self.sim)["actions_row"] == action {
                break;
            }
            self.hit(13, "ArrowDown");
        }
        assert_eq!(flight(&self.sim)["actions_row"], action);
        for way in ways {
            match way {
                -1 => self.hit(14, "ArrowLeft"),
                1 => self.hit(15, "ArrowRight"),
                _ => self.hit(0, "Enter"),
            }
        }
    }

    /// The instrument line's modes.
    fn modes(&self) -> String {
        flight(&self.sim)["automatics"]["modes"].as_str().unwrap().to_string()
    }

    fn picture(&mut self, state: &str) {
        self.count += 1;
        let frame = self.sim.menu_frame();
        let (w, h) = (frame.size.0 as usize, frame.size.1 as usize);
        let behind = |_: usize, y: usize| {
            let t = y as f32 / h as f32 / 0.55;
            if t < 1.0 { [0.30 + 0.35 * t, 0.48 + 0.24 * t, 0.70 + 0.12 * t] } else { [0.36, 0.41, 0.30].map(|c| c - 0.12 * (t - 1.0)) }
        };
        println!("{} {state}: {}", self.name, self.modes());
        write(&format!("{}-{}-{state}", self.name, self.count), w as u32, h as u32, &raster_over(&frame.corners(), w, h, behind));
    }
}

fn works(name: &'static str) {
    let p = &mut Player::start(name, "&aircraft=pc21&airport=KOAK&agl=1500&speed=100&gear=up&autopilot&date=2026-06-21&time=20:00");
    p.fly(12.0);
    p.open();
    p.picture("list");
    p.work("Panel", &[0]);
    p.work("Autothrottle", &[1]);
    p.fly(3.0);
    p.work("Altitude", &[]);
    p.picture("level");
    let held = p.modes();
    assert!(held.starts_with("AP  LVL  ALT ") && !held.contains("SEL"), "{held}");

    // An altitude alone moves nothing. A flies it, and it stays there.
    p.work("Altitude", &[1, 1, 1, 1]);
    p.fly(3.0);
    p.picture("selected");
    assert!(p.modes().starts_with(&format!("{held}  SEL ")), "{}", p.modes());
    p.work("Altitude", &[0]);
    p.fly(6.0);
    p.picture("climbing-flc");
    assert!(p.modes().contains("  FLC ") && p.modes().contains("  ALT "), "{}", p.modes());
    headless::steps_until(&mut p.sim, 1500, "the capture", |sim| flight(sim)["automatics"]["modes"].as_str().unwrap().contains("ALT CAP"));
    p.picture("capture");
    p.fly(25.0);
    let there = p.modes();
    assert!(there.starts_with("AP  LVL  ALT ") && there != held && !there.contains("SEL"), "{there}");

    // Down in VS, and up away from the altitude selected.
    p.work("Altitude", &[-1, -1, -1]);
    p.work("Vertical", &[1]);
    p.fly(6.0);
    p.picture("descending-vs");
    assert!(p.modes().contains("  VS -") && p.modes().contains("  ALT "), "{}", p.modes());
    p.work("Lateral", &[1]);
    p.work("Heading", &[1, 1, 1]);
    while !p.modes().contains("VS +") {
        p.work("Climb", &[1]);
    }
    p.work("Climb", &[1, 1, 1, 1]);
    p.fly(4.0);
    p.picture("vs-away");
    assert!(p.modes().contains("  SEL "), "{}", p.modes());

    p.work("Autopilot", &[-1]);
    p.fly(1.0);
    p.picture("off");
    assert_eq!(p.rows().into_iter().filter(|r| r != "Back").collect::<Vec<_>>(), ["Autopilot", "Speed", "Autothrottle"]);
}

fn follows(name: &'static str) {
    let file = app::native::hold_recording(trace()).unwrap();
    let p = &mut Player::start(name, &format!("&trace={file}"));
    p.fly(4.0);
    p.open();
    p.work("Panel", &[0]);
    p.work("Vertical", &[]);
    p.picture("nav-vnav");
    assert_eq!(p.modes(), "AP  NAV  VNAV");
    p.work("Vertical", &[-1]);
    p.fly(2.0);
    p.picture("nav-flc");
    assert!(p.modes().starts_with("AP  NAV  FLC "), "{}", p.modes());
}

#[test]
fn a_pad_works_the_panel() {
    works("deck");
}

#[test]
fn keys_work_the_panel() {
    works("desktop");
}

#[test]
fn taps_work_the_panel() {
    works("phone");
}

#[test]
fn a_path_has_nav_and_vnav() {
    follows("deck");
}

/// The displays of the cockpits show the modes and what is selected.
#[test]
fn the_glass_cockpits_show_them() {
    for id in ["pc21", "sr22", "b738", "crj7"] {
        let p = &mut Player::start("deck", &format!("&aircraft={id}&airport=KOAK&agl=1500&speed=90&gear=up&autopilot&date=2026-06-21&time=20:00"));
        p.fly(12.0);
        p.open();
        p.work("Panel", &[0]);
        p.work("Autothrottle", &[1]);
        p.work("Lateral", &[1]);
        p.work("Heading", &[1, 1]);
        p.work("Altitude", &[1, 1, 0]);
        p.fly(3.0);
        // Out of the list, and into the cockpit.
        p.hit(1, "Backspace");
        p.hit(1, "Backspace");
        for _ in 0..6 {
            if flight(&p.sim)["camera"] == "Cockpit" {
                break;
            }
            headless::press(&mut p.sim, "KeyC", "c");
            pass(&mut p.sim, 2);
        }
        p.fly(0.5);
        let (w, h) = (1280, 800);
        write(&format!("cockpit-{id}"), w, h, &raster_over(&p.sim.over_picture(), w as usize, h as usize, |_, _| [0.4, 0.55, 0.7]));
    }
}
