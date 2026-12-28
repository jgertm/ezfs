//! The credits, without a browser and without a GPU (`//app:headless`):
//! the Credits row opens the screen with every source the build
//! gathered, OpenStreetMap and the elevation data among them, the
//! changes a licence asks to be shown, and the crates of the program;
//! Escape closes it; and the flight keys work before and after, and
//! not while it is open.
//!
//! The credit that stands on the shipped page before anything is
//! touched is the page's own element: the browser's smoke test reads it
//! (`tests/smoke.rs`).

use headless::{choose, control, held, key, menu, pause, press, resume, settled, step};

const COPYRIGHT: &str = "https://www.openstreetmap.org/copyright";

fn flaps(sim: &mut headless::Sim) -> f64 {
    step(sim);
    control(sim, "flaps")
}

#[test]
fn the_credits_open_and_close() {
    let sim = &mut settled(&format!("?still&stepped&date=2026-04-21&time=05:30&{}", headless::PLAIN), headless::SMALL);
    // The 172 starts with a notch of flap.
    press(sim, "KeyX", "x");
    assert!((flaps(sim) - 2.0 / 3.0).abs() < 1e-6);
    key(sim, "Escape");
    choose(sim, "Credits");
    assert_eq!(menu(sim), "Credits");
    let credits = pause(sim)["credits"].clone();
    let sources = credits["sources"].as_array().unwrap();
    let osm = sources.iter().find(|s| s["module"] == "openstreetmap").unwrap();
    assert_eq!(osm["attribution"], "© OpenStreetMap contributors");
    assert_eq!(osm["attribution_url"], COPYRIGHT);
    assert!(osm["licence"].as_str().unwrap().contains("Open Database License 1.0"));
    for (module, name) in [("usgs_3dep", "3D Elevation Program"), ("noaa_etopo", "ETOPO 2022")] {
        let source = sources.iter().find(|s| s["module"] == module).unwrap();
        assert!(source["name"].as_str().unwrap().contains(name));
        assert!(source["licence"].as_str().unwrap().starts_with("Public domain"));
    }
    let cie = sources.iter().find(|s| s["name"].as_str().unwrap().contains("CIE 1931")).unwrap();
    assert!(cie["licence"].as_str().unwrap().contains("Creative Commons Attribution-ShareAlike 4.0 International"));
    assert!(cie["changes"].as_str().unwrap().contains("does not contain the published data"));
    let crates = credits["crates"].as_array().unwrap();
    assert!(crates.len() > 20 && crates.iter().any(|c| c["name"] == "wgpu"));
    let rows = pause(sim)["rows"].to_string();
    assert!(rows.contains("OpenStreetMap") && rows.contains("CIE 1931"));

    // The flight keys work nothing while it is open.
    press(sim, "KeyX", "x");
    assert!((flaps(sim) - 2.0 / 3.0).abs() < 1e-6);
    key(sim, "Escape");
    assert_eq!(menu(sim), "Paused");
    resume(sim);
    press(sim, "KeyX", "x");
    assert!((flaps(sim) - 1.0).abs() < 1e-6);
    assert!(held(sim, "KeyS", "s", 3, "pitch") > 0.3);
    key(sim, "Escape");
    choose(sim, "Credits");
    key(sim, "Escape");
    assert_eq!(menu(sim), "Paused");
    resume(sim);
}
