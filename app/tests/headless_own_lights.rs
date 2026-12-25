//! The aircraft's own lights in the pictures of a flight at night: how
//! much glare each has from the chase camera, from farther away and from
//! the cockpit, through its flashes. For each aircraft of the build's list.

use std::collections::BTreeMap;

use glam::Vec3;
use render::Lamp;

/// 500 ft: `OBSERVER` in app/src/lights.rs.
const OBSERVER: f32 = 152.4;

fn luminance(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// The own lights at each sixtieth of 1.5 s: the period of the slowest
/// flash that 14 CFR 23.1401 permits, 40 a minute.
fn cycle(aircraft: &str, view: &str) -> Vec<Lamp> {
    let query = format!("?stepped=60&carried&date=2026-06-15&time=07:00&agl=600&aircraft={aircraft}&{view}&{}", headless::PLAIN);
    let mut sim = headless::loaded(&query, headless::SMALL);
    (1..=90)
        .flat_map(|n| {
            sim.steps(n);
            headless::frames(&mut sim, 1);
            sim.own_lamps()
        })
        .collect()
}

/// The illuminance that makes a light's glare at the camera, lx.
fn glare(lamp: &Lamp) -> f32 {
    luminance(lamp.night) * lamp.glare[2] / lamp.offset.length_squared()
}

fn aircraft() -> Vec<String> {
    let list: serde_json::Value = serde_json::from_str(&std::fs::read_to_string("assets/aircraft/aircraft.json").expect("the list")).expect("JSON");
    list.as_array().expect("a list").iter().map(|a| a["id"].as_str().expect("an id").to_string()).collect()
}

/// From the chase camera a light has the glare that it has from 500 ft,
/// and all its intensity. From farther than that it has all its glare.
#[test]
fn a_camera_outside_gives_the_glare_of_an_observer() {
    let all = aircraft();
    assert!(all.len() >= 3, "{all:?}");
    std::thread::scope(|threads| {
        for id in &all {
            threads.spawn(move || {
                let near = cycle(id, "camera=chase");
                assert!(!near.is_empty(), "{id} has no lights");
                for lamp in near.iter().filter(|lamp| luminance(lamp.night) > 0.0) {
                    let d = lamp.offset.length();
                    assert!(d < 64.0, "{id}: a light {d} m from the chase camera, where lights.wgsl does not hold its brightness");
                    assert!(glare(lamp) <= 1.001 * luminance(lamp.night) / OBSERVER.powi(2), "{id}: {lamp:?}");
                }
                // Straight behind at another distance: the glare's own share
                // of a flash and of a steady light.
                let far = cycle(id, "camera=chase&chase=0,0,400,10");
                assert!(far.iter().all(|lamp| lamp.offset.length() > OBSERVER && lamp.glare[2] > 0.3), "{id}");
            });
        }
    });
}

/// The 172's beacon: red, 45 flashes a minute, as bright as 14 CFR 23.1401
/// asks. From the chase camera, its glare is calm. The regulation's
/// intensity and the full glare are there for one who is far.
#[test]
fn the_beacon_flashes_calmly_near_and_brightly_far() {
    let beacon = |lamps: Vec<Lamp>| -> (f32, f32) {
        // The brightest red light: the flash of the beacon.
        let lamp = lamps.into_iter().filter(|l| l.night.x > 4.0 * l.night.y).max_by(|a, b| luminance(a.night).total_cmp(&luminance(b.night))).expect("a red flash");
        (luminance(lamp.night), glare(&lamp))
    };
    let (_, near) = beacon(cycle("c172sp", "camera=chase"));
    let (intensity, far) = beacon(cycle("c172sp", "camera=chase&chase=0,-15.3,400,10"));
    // Level with it, 400 cd effective, drawn for 0.15 s: 400 (0.2 + 0.15) / 0.15.
    assert!((intensity - 933.3).abs() < 1.0, "{intensity} cd");
    assert!((far * 400.0 * 400.0 / 400.0 - 1.0).abs() < 0.05, "{far} lx from 400 m");
    // CIE 146:2002's veil a degree from it is some 15 cd/m² for a lux: less
    // than a town's night sky or a lit road adds, not 30 cd/m².
    assert!(near * 15.0 < 0.3, "{near} lx from the chase camera");
}

/// The pilot's eye is in the cockpit: a light that it sees has all its
/// glare there.
#[test]
fn the_pilot_has_the_lights_own_glare() {
    let mut shares = BTreeMap::new();
    for lamp in cycle("c172sp", "camera=cockpit") {
        *shares.entry((lamp.glare[2] * 1000.0).round() as u32).or_insert(0) += 1;
    }
    // Steady, the beacon's 0.15 / 0.35 and the strobes' 0.1 / 0.3.
    assert!(shares.keys().all(|share| [1000, 429, 333].contains(share)), "{shares:?}");
}
