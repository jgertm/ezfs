//! The aircraft menu in the real page, in the pinned headless Chrome.
//!
//! With the build's list, `assets/aircraft.json`, the menu offers what is
//! in it, and picking the one there starts the flight again with it. With
//! a list made for this test (`manifest=`, `:test_aircraft` in the BUILD
//! file), whose second aircraft is the 172S's files under another name
//! and at other paths, picking it fetches its model and its flight model
//! and flies them, and the weight and balance menu follows it.

mod page;

use std::io;
use std::time::Duration;

use page::{click, flight, menu, open, press};

/// The names on the menu's buttons, in order.
fn offered(chrome: &mut browser::Chrome) -> io::Result<serde_json::Value> {
    chrome.evaluate("[...document.querySelectorAll('#menu button.aircraft')].map(b => [b.dataset.id, b.querySelector('b').textContent])")
}

/// An aircraft's card's speeds, as the pilot reads them: symbol, name
/// and value of each row.
fn speeds(chrome: &mut browser::Chrome, id: &str) -> io::Result<serde_json::Value> {
    chrome.evaluate(&format!(
        "[...document.querySelectorAll('#menu button[data-id={id}] table.speeds tr')].map(r => [...r.cells].map(c => c.textContent.replace(/\\s+/g, ' ').trim()))"
    ))
}

/// The list of aircraft as the server has it.
fn manifest(chrome: &mut browser::Chrome, path: &str) -> io::Result<serde_json::Value> {
    chrome.evaluate(&format!("fetch('/{path}').then(r => r.json()).then(l => l.map(a => [a.id, a.name]))"))
}

/// Whether the page has fetched a file at this path.
fn fetched(chrome: &mut browser::Chrome, path: &str) -> io::Result<bool> {
    let value = chrome.evaluate(&format!(
        "performance.getEntriesByType('resource').some(e => new URL(e.name).pathname === '/{path}')"
    ))?;
    Ok(value == serde_json::json!(true))
}

#[test]
fn the_menu_offers_the_build_list_and_picking_restarts() -> io::Result<()> {
    let (_server, chrome) = &mut open("still")?;
    // Off on final, so that a start on the runway shows.
    press(chrome, "Digit2")?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).datum_height > 100", Duration::from_secs(300))?;

    press(chrome, "KeyL")?;
    assert_eq!(menu(chrome)?, "Aircraft");
    let listed = manifest(chrome, "assets/aircraft.json")?;
    assert_eq!(listed, serde_json::json!([["c172sp", "Cessna 172S Skyhawk SP"], ["pc21", "Pilatus PC-21"]]));
    assert_eq!(offered(chrome)?, listed);
    // The picture is fetched once the menu is open: wait for it, as
    // someone looking at the menu would.
    chrome
        .wait_for(
            "document.querySelector('#menu button.aircraft img').complete && document.querySelector('#menu button.aircraft img').naturalWidth > 0",
            Duration::from_secs(60),
        )
        .map_err(|e| std::io::Error::other(format!("the preview picture did not load: {e}")))?;
    // The picture is the small one made for the chooser, twice the size
    // it is shown at.
    let size = chrome.evaluate("(i => [i.naturalWidth, i.naturalHeight])(document.querySelector('#menu button.aircraft img'))")?;
    assert_eq!(size, serde_json::json!([240, 144]));

    // Each card tells the pilot the aircraft's speeds, as its handbook or
    // type certificate gives them (its airframe file's [speeds]).
    assert_eq!(
        speeds(chrome, "c172sp")?,
        serde_json::json!([
            ["Vr", "Rotate", "55 KIAS"],
            ["Vy", "Best climb", "74 KIAS"],
            ["", "Approach", "60–70 KIAS"],
            ["", "Cruise", "124 KTAS at 8,500 ft"],
            ["Vne", "Never exceed", "163 KIAS"],
        ])
    );
    assert_eq!(
        speeds(chrome, "pc21")?,
        serde_json::json!([
            ["Vr", "Rotate", "92 KIAS report"],
            ["Vy", "Best climb", "187 KEAS model"],
            ["", "Approach", "110 KIAS report"],
            ["", "Cruise", "335 KTAS at 10,000 ft"],
            ["Vmo / Mmo", "Never exceed", "370 KEAS · M 0.72"],
        ])
    );
    // Where each comes from, for whoever points at it.
    let source = chrome.evaluate("document.querySelector('#menu button[data-id=c172sp] tr[data-kind=never_exceed]').title")?;
    assert!(source.as_str().unwrap_or("").contains("poh:2-4"), "{source}");
    let provenance = chrome.evaluate(
        "[...document.querySelectorAll('#menu button[data-id=pc21] tr')].map(r => [r.dataset.kind, r.dataset.provenance, r.title.split(':')[0]])",
    )?;
    assert_eq!(
        provenance,
        serde_json::json!([
            ["rotation", "reported", "From a pilot report"],
            ["best_climb", "model", "From the flight model"],
            ["approach", "reported", "From a pilot report"],
            ["cruise", "published", "Published"],
            ["never_exceed", "published", "Published"],
        ])
    );
    let rotation = chrome.evaluate("document.querySelector('#menu button[data-id=pc21] tr[data-kind=rotation]').title")?;
    assert!(rotation.as_str().unwrap_or("").contains("flight_test"), "{rotation}");

    click(chrome, "#menu button[data-id=c172sp]")?;
    chrome.wait_for("document.body.dataset.menu === undefined", Duration::from_secs(300))?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).datum_height < 5", Duration::from_secs(300))?;
    assert_eq!(flight(chrome)?["aircraft"], "Cessna 172S Skyhawk SP");
    let search = chrome.evaluate("location.search")?;
    assert!(search.as_str().unwrap_or("").contains("aircraft=c172sp"), "{search}");

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}

/// The exposure the picture has settled at, EV100, once it has.
fn exposure(chrome: &mut browser::Chrome) -> io::Result<f64> {
    chrome.wait_for(
        "document.body.dataset.settled === 'true' && document.body.dataset.probe !== undefined",
        Duration::from_secs(900),
    )?;
    Ok(chrome.evaluate("JSON.parse(document.body.dataset.probe).ev100")?.as_f64().unwrap_or(f64::NAN))
}

#[test]
fn picking_another_aircraft_flies_its_files() -> io::Result<()> {
    const LIST: &str = "app/test_aircraft/aircraft.json";
    let (_server, chrome) = &mut open(&format!("still&probe=320,240&manifest={LIST}"))?;
    assert_eq!(flight(chrome)?["aircraft"], "Cessna 172S Skyhawk SP");
    let before = exposure(chrome)?;
    // Whether the page has said that its picture is not settled since.
    chrome.evaluate(
        "window.unsettled = false; new MutationObserver(() => { if (document.body.dataset.settled === 'false') window.unsettled = true; })
            .observe(document.body, { attributes: true, attributeFilter: ['data-settled'] }); true",
    )?;
    // The page's record of what it fetched fills up with terrain; start
    // it afresh, and give it room.
    chrome.evaluate("performance.clearResourceTimings(); performance.setResourceTimingBufferSize(100000); true")?;

    press(chrome, "KeyL")?;
    let listed = manifest(chrome, LIST)?;
    assert_eq!(listed, serde_json::json!([["c172sp", "Cessna 172S Skyhawk SP"], ["test", "Test Skyhawk"]]));
    assert_eq!(offered(chrome)?, listed);
    click(chrome, "#menu button[data-id=test]")?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).aircraft === 'Test Skyhawk'", Duration::from_secs(300))?;
    assert_eq!(menu(chrome)?, "");
    assert!(fetched(chrome, "app/test_aircraft/test.glb")?, "the model was not fetched");
    assert!(fetched(chrome, "app/test_aircraft/flight.json")?, "the flight model was not fetched");
    // A new aircraft is a new picture, settled again: here at the same
    // exposure, the test aircraft being the 172S under another name.
    let after = exposure(chrome)?;
    assert_eq!(chrome.evaluate("window.unsettled")?, serde_json::json!(true), "the picture never stopped being settled");
    assert!((after - before).abs() < 0.05, "exposed at EV {after} after the change, {before} before");

    // The weight and balance menu is the new aircraft's.
    press(chrome, "KeyB")?;
    let title = chrome.evaluate("document.querySelector('#menu h2 span').textContent")?;
    assert_eq!(title, "Test Skyhawk");
    press(chrome, "Escape")?;

    // And back.
    press(chrome, "KeyL")?;
    click(chrome, "#menu button[data-id=c172sp]")?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).aircraft === 'Cessna 172S Skyhawk SP'", Duration::from_secs(300))?;

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
