//! The first-flight tutorial in the page, end to end with the keys: an
//! address starts it at its step, START and SKIP on the intro, the
//! Paused screen's rows start it, move it and end it, and the first
//! visit's control shows once per browser.

mod page;

use std::io;

use browser::Chrome;
use serde_json::Value;

fn tutorial(chrome: &mut Chrome) -> io::Result<Value> {
    let text = chrome.evaluate("document.body.dataset.tutorial ?? '{}'")?;
    Ok(serde_json::from_str(text.as_str().unwrap_or("{}")).unwrap_or_default())
}

/// The page's address now, its query.
fn address(chrome: &mut Chrome) -> io::Result<String> {
    Ok(chrome.evaluate("location.search")?.as_str().unwrap_or("").to_string())
}

fn wait_step(chrome: &mut Chrome, name: &str) -> io::Result<()> {
    chrome.wait_for(&format!("JSON.parse(document.body.dataset.tutorial ?? '{{}}').name === '{name}'"), chrome.patience())?;
    Ok(())
}

fn query(extra: &str) -> String {
    format!("{extra}&{}&{}", page::SCALE, page::DAY)
}

#[test]
fn the_intro_starts_or_skips_and_an_address_names_the_step() -> io::Result<()> {
    let (_server, mut chrome) = page::open(&query("tutorial&wind=270,12"))?;
    let chrome = &mut chrome;
    wait_step(chrome, "intro")?;
    assert_eq!(tutorial(chrome)?["focus"], 0);
    page::press(chrome, "ArrowDown")?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial).focus === 1", chrome.patience())?;
    page::press(chrome, "ArrowUp")?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial).focus === 0", chrome.patience())?;
    page::press(chrome, "Enter")?;
    wait_step(chrome, "pitch")?;
    assert!(address(chrome)?.contains("tutorial=pitch"), "{}", address(chrome)?);

    // SKIP: no tutorial, and the address keeps all but `tutorial`.
    chrome.evaluate(&format!("window.ezfsScene('?{}')", query("tutorial&wind=270,12")))?;
    wait_step(chrome, "intro")?;
    page::press(chrome, "ArrowDown")?;
    page::press(chrome, "Enter")?;
    chrome.wait_for("document.body.dataset.tutorial === undefined", chrome.patience())?;
    let after = address(chrome)?;
    assert!(!after.contains("tutorial"), "{after}");
    assert!(after.contains("wind=270"), "{after}");

    // An address that names a step starts there.
    chrome.evaluate(&format!("window.ezfsScene('?{}')", query("tutorial=climb")))?;
    wait_step(chrome, "climb")?;
    Ok(())
}

#[test]
fn the_paused_screen_starts_moves_and_ends_the_tutorial() -> io::Result<()> {
    let (_server, mut chrome) = page::open(&query("runway=13"))?;
    let chrome = &mut chrome;
    page::press(chrome, "Escape")?;
    chrome.wait_for("document.body.dataset.menu === 'Paused'", chrome.patience())?;
    page::pause_action(chrome, "row", "TUTORIAL")?;
    chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;
    wait_step(chrome, "intro")?;
    page::press(chrome, "Enter")?;
    wait_step(chrome, "pitch")?;
    // On runway 31, though the flight was on 13.
    chrome.wait_for("Math.abs(JSON.parse(document.body.dataset.flight).heading - 322) < 5", chrome.patience())?;

    // Right on the step's row: the next step.
    page::press(chrome, "Escape")?;
    chrome.wait_for("document.body.dataset.menu === 'Paused'", chrome.patience())?;
    page::pause_focus(chrome, "row", "TUTORIAL 1/12")?;
    page::press(chrome, "ArrowRight")?;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial).name === 'tap'", chrome.patience())?;
    assert!(page::pause(chrome)?["rows"].as_array().unwrap().iter().any(|r| r.as_str().unwrap_or("").starts_with("TUTORIAL 2/12")), "{}", page::pause(chrome)?);

    // END TUTORIAL: the flight the player had, on 13.
    page::pause_action(chrome, "row", "END TUTORIAL")?;
    chrome.wait_for("!document.body.dataset.menu && document.body.dataset.tutorial === undefined", chrome.patience())?;
    chrome.wait_for("Math.abs(JSON.parse(document.body.dataset.flight).heading - 142) < 5", chrome.patience())?;
    assert!(!address(chrome)?.contains("tutorial"));
    Ok(())
}

#[test]
fn a_first_visit_offers_the_tutorial_once() -> io::Result<()> {
    let q = query("offer");
    let (server, mut chrome) = page::open(&q)?;
    let chrome = &mut chrome;
    chrome.wait_for("JSON.parse(document.body.dataset.tutorial ?? '{}').offer === true", chrome.patience())?;
    // The same browser again: not offered.
    chrome.open(&format!("http://localhost:{}/?{q}", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    page::frames(chrome, 5)?;
    assert_eq!(chrome.evaluate("document.body.dataset.tutorial ?? null")?, Value::Null);
    Ok(())
}
