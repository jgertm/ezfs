//! Another aircraft picked in the real page, in the pinned headless
//! Chrome.
//!
//! With a list made for this test (`manifest=`, `:test_aircraft` in the
//! BUILD file), whose second aircraft is the 172S's files under another
//! name and at other paths, picking it fetches its model and its flight
//! model, and the picture settles again at the exposure it had.
//!
//! A browser test: the fetches are the page's, and the exposure is
//! metered from the picture drawn. What the menu offers and what
//! picking does to the flight are held without a browser
//! (`headless_aircraft.rs`).

use crate::page;

use std::io;
use std::time::Duration;

use page::{flight, menu, open, press};

/// The names on the menu's buttons, in order.
fn offered(chrome: &mut browser::Chrome) -> io::Result<serde_json::Value> {
    chrome.evaluate("JSON.parse(document.body.dataset.pause).entries.map(e=>[e.id,e.name])")
}

/// The list of aircraft as the server has it.
fn manifest(chrome: &mut browser::Chrome, path: &str) -> io::Result<serde_json::Value> {
    chrome.evaluate(&format!(
        "fetch('/{path}').then(r => r.json()).then(l => l.map(a => [a.id, a.name]))"
    ))
}

/// Whether the page has fetched a file at this path.
fn fetched(chrome: &mut browser::Chrome, path: &str) -> io::Result<bool> {
    let value = chrome.evaluate(&format!(
        "performance.getEntriesByType('resource').some(e => new URL(e.name).pathname === '/{path}')"
    ))?;
    Ok(value == serde_json::json!(true))
}

/// The exposure the picture has settled at, EV100, once it has.
fn exposure(chrome: &mut browser::Chrome) -> io::Result<f64> {
    chrome.wait_for(
        "document.body.dataset.settled === 'true' && document.body.dataset.probe !== undefined",
        chrome.patience(),
    )?;
    Ok(chrome
        .evaluate("JSON.parse(document.body.dataset.probe).ev100")?
        .as_f64()
        .unwrap_or(f64::NAN))
}

#[test]
fn picking_another_aircraft_flies_its_files() -> io::Result<()> {
    const LIST: &str = "app/test_aircraft/aircraft.json";
    // The aircraft's own lights off, and kept off by the change of
    // aircraft: the eye adapts to them, and they light the runway and
    // glare by how each aircraft sits on its gear and where in its
    // strobes' flash the picture is taken.
    let (_server, chrome) = &mut open(&format!(
        "still&probe=320,240&manifest={LIST}&lights=off&{}",
        page::DAY
    ))?;
    assert_eq!(flight(chrome)?["aircraft"], "Cessna 172S Skyhawk SP");
    let before = exposure(chrome)?;
    // Whether the page has said that its picture is not settled since.
    chrome.evaluate(
        "window.unsettled = false; new MutationObserver(() => { if (document.body.dataset.settled === 'false') window.unsettled = true; })
            .observe(document.body, { attributes: true, attributeFilter: ['data-settled'] }); true",
    )?;
    // The page's record of what it fetched fills up with terrain; start
    // it afresh, and give it room.
    chrome.evaluate(
        "performance.clearResourceTimings(); performance.setResourceTimingBufferSize(100000); true",
    )?;

    press(chrome, "KeyL")?;
    let listed = manifest(chrome, LIST)?;
    assert_eq!(
        listed,
        serde_json::json!([
            ["c172sp", "Cessna 172S Skyhawk SP"],
            ["test", "Test Skyhawk"]
        ])
    );
    assert_eq!(offered(chrome)?, listed);
    page::pause_action(chrome, "aircraft", "test")?;
    chrome.wait_for(
        "!JSON.parse(document.body.dataset.pause).busy",
        Duration::from_secs(60),
    )?;
    assert_eq!(flight(chrome)?["aircraft"], "Cessna 172S Skyhawk SP");
    page::pause_resume(chrome)?;
    chrome.wait_for(
        "JSON.parse(document.body.dataset.flight).aircraft === 'Test Skyhawk'",
        Duration::from_secs(300),
    )?;
    assert_eq!(menu(chrome)?, "");
    assert!(
        fetched(chrome, "app/test_aircraft/test.glb")?,
        "the model was not fetched"
    );
    assert!(
        fetched(chrome, "app/test_aircraft/flight.json")?,
        "the flight model was not fetched"
    );
    // A new aircraft is a new picture, settled again: here at the same
    // exposure, the test aircraft being the 172S under another name.
    let after = exposure(chrome)?;
    assert_eq!(
        chrome.evaluate("window.unsettled")?,
        serde_json::json!(true),
        "the picture never stopped being settled"
    );
    assert!(
        (after - before).abs() < 0.05,
        "exposed at EV {after} after the change, {before} before"
    );

    // The weight and balance menu is the new aircraft's.
    press(chrome, "KeyB")?;
    let title =
        chrome.evaluate("(p=>p.entries[p.entry].name)(JSON.parse(document.body.dataset.pause))")?;
    assert_eq!(title, "Test Skyhawk");
    page::pause_discard(chrome)?;

    // And back.
    press(chrome, "KeyL")?;
    page::pause_action(chrome, "aircraft", "c172sp")?;
    chrome.wait_for(
        "!JSON.parse(document.body.dataset.pause).busy",
        Duration::from_secs(60),
    )?;
    page::pause_resume(chrome)?;
    chrome.wait_for(
        "JSON.parse(document.body.dataset.flight).aircraft === 'Cessna 172S Skyhawk SP'",
        Duration::from_secs(300),
    )?;

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
