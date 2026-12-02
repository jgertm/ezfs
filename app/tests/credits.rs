//! The credits in the real page, in the pinned headless Chrome: the
//! credit OpenStreetMap's licence prescribes stands on the page with its
//! link before anything is touched; the Credits control opens the menu
//! with every source the build gathered, OpenStreetMap and the elevation
//! data among them, the changes a licence asks to be shown, and the
//! crates of the page; its button and Escape
//! close it; and the flight keys work before and after, and not while it
//! is open.
//!
//! The picture of the open menu is left in the test's outputs,
//! `credits.png`.

use std::io;

mod page;
use page::{control, held, menu, open, press, step};

const COPYRIGHT: &str = "https://www.openstreetmap.org/copyright";

fn string(chrome: &mut browser::Chrome, expression: &str) -> io::Result<String> {
    Ok(chrome
        .evaluate(expression)?
        .as_str()
        .unwrap_or("")
        .to_string())
}

fn flaps(chrome: &mut browser::Chrome) -> io::Result<f64> {
    step(chrome)?;
    control(chrome, "flaps")
}

#[test]
fn the_credits_open_and_close() -> io::Result<()> {
    let (_server, mut chrome) = open(&format!("still&stepped&{}", page::NIGHT))?;
    let chrome = &mut chrome;
    let notice = string(
        chrome,
        &format!("document.querySelector('#credits-notices a[href={COPYRIGHT:?}]')?.textContent"),
    )?;
    assert_eq!(notice, "© OpenStreetMap contributors");
    press(chrome, "KeyX")?;
    assert!((flaps(chrome)? - 1.0 / 3.0).abs() < 1e-6);
    press(chrome, "Escape")?;
    page::pause_action(chrome, "row", "Credits")?;
    assert_eq!(menu(chrome)?, "Credits");
    let credits = page::pause(chrome)?["credits"].clone();
    let sources = credits["sources"].as_array().unwrap();
    let osm = sources
        .iter()
        .find(|s| s["module"] == "openstreetmap")
        .unwrap();
    assert_eq!(osm["attribution"], "© OpenStreetMap contributors");
    assert_eq!(osm["attribution_url"], COPYRIGHT);
    assert!(
        osm["licence"]
            .as_str()
            .unwrap()
            .contains("Open Database License 1.0")
    );
    for (module, name) in [
        ("usgs_3dep", "3D Elevation Program"),
        ("noaa_etopo", "ETOPO 2022"),
    ] {
        let source = sources.iter().find(|s| s["module"] == module).unwrap();
        assert!(source["name"].as_str().unwrap().contains(name));
        assert!(
            source["licence"]
                .as_str()
                .unwrap()
                .starts_with("Public domain")
        );
    }
    let cie = sources
        .iter()
        .find(|s| s["name"].as_str().unwrap().contains("CIE 1931"))
        .unwrap();
    assert!(
        cie["licence"]
            .as_str()
            .unwrap()
            .contains("Creative Commons Attribution-ShareAlike 4.0 International")
    );
    assert!(
        cie["changes"]
            .as_str()
            .unwrap()
            .contains("Not shipped as published")
    );
    let crates = credits["crates"].as_array().unwrap();
    assert!(crates.len() > 20 && crates.iter().any(|c| c["name"] == "wgpu"));
    let rows = page::pause(chrome)?["rows"].to_string();
    assert!(rows.contains("OpenStreetMap") && rows.contains("CIE 1931"));
    if let Ok(outputs) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        page::frames(chrome, 2)?;
        std::fs::write(
            std::path::Path::new(&outputs).join("credits.png"),
            chrome.screenshot()?,
        )?;
    }
    press(chrome, "KeyX")?;
    assert!((flaps(chrome)? - 1.0 / 3.0).abs() < 1e-6);
    press(chrome, "Escape")?;
    assert_eq!(menu(chrome)?, "Paused");
    page::pause_resume(chrome)?;
    press(chrome, "Space")?;
    assert_eq!(menu(chrome)?, "");
    press(chrome, "KeyX")?;
    assert!((flaps(chrome)? - 2.0 / 3.0).abs() < 1e-6);
    assert!(held(chrome, "KeyS", 3, "pitch")? > 0.3);
    press(chrome, "Escape")?;
    page::pause_action(chrome, "row", "Credits")?;
    page::pause_action(chrome, "back", "")?;
    assert_eq!(menu(chrome)?, "Paused");
    page::pause_resume(chrome)?;
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "{problems:#?}");
    Ok(())
}
