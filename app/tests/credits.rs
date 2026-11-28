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
use page::{click, control, held, menu, open, press, step};

const COPYRIGHT: &str = "https://www.openstreetmap.org/copyright";

fn string(chrome: &mut browser::Chrome, expression: &str) -> io::Result<String> {
    Ok(chrome.evaluate(expression)?.as_str().unwrap_or("").to_string())
}

fn flaps(chrome: &mut browser::Chrome) -> io::Result<f64> {
    step(chrome)?;
    control(chrome, "flaps")
}

#[test]
fn the_credits_open_and_close() -> io::Result<()> {
    let (_server, mut chrome) = open(&format!("still&stepped&{}", page::NIGHT))?;
    let chrome = &mut chrome;

    // On the page without anyone asking: the control, and OpenStreetMap's
    // credit beside it, linked as the licence asks.
    let shown = chrome.evaluate(
        "(() => { const r = document.getElementById('credits').getBoundingClientRect(); \
         return getComputedStyle(document.getElementById('credits')).visibility === 'visible' \
             && r.width > 0 && r.bottom <= innerHeight && r.right <= innerWidth && r.left >= 0; })()",
    )?;
    assert_eq!(shown, serde_json::json!(true), "the Credits control is not on the screen");
    assert_eq!(string(chrome, "document.getElementById('credits-open').textContent")?, "Credits");
    let notice = string(chrome, &format!("document.querySelector('#credits-notices a[href={COPYRIGHT:?}]')?.textContent"))?;
    assert_eq!(notice, "© OpenStreetMap contributors");

    // Closed, it is not in the way of a flight key.
    assert_eq!(menu(chrome)?, "");
    press(chrome, "KeyX")?;
    assert!((flaps(chrome)? - 1.0 / 3.0).abs() < 1e-6);

    click(chrome, "#credits-open")?;
    assert_eq!(menu(chrome)?, "Credits");
    let osm = string(chrome, &format!("document.querySelector('#menu li[data-module=openstreetmap] a[href={COPYRIGHT:?}]')?.textContent"))?;
    assert_eq!(osm, "© OpenStreetMap contributors");
    let odbl = string(chrome, "document.querySelector('#menu li[data-module=openstreetmap]').textContent")?;
    assert!(odbl.contains("Open Database License 1.0"), "{odbl}");
    // The elevation: the Bay Area's and the world's.
    for (module, name) in [("usgs_3dep", "3D Elevation Program"), ("noaa_etopo", "ETOPO 2022")] {
        let entry = string(chrome, &format!("document.querySelector('#menu li[data-module={module}]')?.textContent"))?;
        assert!(entry.contains(name) && entry.contains("Public domain"), "{module}: {entry:?}");
    }
    // A licence that asks for changes to be indicated has them shown: the
    // CIE's colour-matching functions, under CC BY-SA 4.0.
    let cie = string(
        chrome,
        "[...document.querySelectorAll('#menu li[data-module=sky_data]')].map(li => li.textContent).find(t => t.includes('CIE 1931'))",
    )?;
    assert!(cie.contains("Creative Commons Attribution-ShareAlike 4.0 International") && cie.contains("Not shipped as published"), "{cie:?}");
    let crates = string(chrome, "[...document.querySelectorAll('#menu ul.crates li')].map(li => li.textContent).join('\\n')")?;
    assert!(crates.lines().count() > 20 && crates.lines().any(|line| line.starts_with("wgpu ")), "{crates}");
    if let Ok(outputs) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        page::frames(chrome, 2)?;
        std::fs::write(std::path::Path::new(&outputs).join("credits.png"), chrome.screenshot()?)?;
    }

    // Open, it holds the flight and its keys.
    press(chrome, "KeyX")?;
    assert!((flaps(chrome)? - 1.0 / 3.0).abs() < 1e-6, "a flight key worked under the open menu");

    // Escape closes it, and the keys fly again: the control did not keep
    // the keyboard, so Space is the brakes and not a second click.
    press(chrome, "Escape")?;
    assert_eq!(menu(chrome)?, "");
    press(chrome, "Space")?;
    assert_eq!(menu(chrome)?, "", "Space opened the credits again");
    press(chrome, "KeyX")?;
    assert!((flaps(chrome)? - 2.0 / 3.0).abs() < 1e-6, "the flap key after the credits closed");
    let pitch = held(chrome, "KeyS", 3, "pitch")?;
    assert!(pitch > 0.3, "S held for three steps left the stick at {pitch}");

    // Its button closes it too, and the control closes what it opened.
    click(chrome, "#credits-open")?;
    click(chrome, "#menu [data-action=close]")?;
    assert_eq!(menu(chrome)?, "");
    click(chrome, "#credits-open")?;
    assert_eq!(menu(chrome)?, "Credits");
    click(chrome, "#credits-open")?;
    assert_eq!(menu(chrome)?, "");

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
