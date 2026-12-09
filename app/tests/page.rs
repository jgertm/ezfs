//! What the browser tests share: the page opened in the pinned headless
//! Chrome, a pilot's hands on its keys and mouse, and what the page
//! shows of the flight.

// Each test uses some of these.
#![allow(dead_code)]

use std::io;
use std::path::Path;

use browser::{Chrome, Page};
use serde_json::Value;

/// When the page a test opens is. Every test says, in each address it
/// opens: the page otherwise takes the wall clock's date and time
/// (`app/src/start.rs`), and a test that passes by day fails at night,
/// as two did for as long as it was night in California. `DAY` is the
/// gallery's (`gallery/defs.bzl`, `DATE` and `TIME`), a spring morning;
/// `NIGHT` is its night scenes', midnight after the new moon of 2026
/// June 15.
pub const DAY: &str = "date=2026-04-20&time=17:30";
pub const NIGHT: &str = "date=2026-06-15&time=07:00";
/// A summer sunrise, the sun 10 degrees up in the east north east over
/// the Bay, for a test of long shadows: 06:50 Pacific Daylight Time.
pub const SUNRISE: &str = "date=2026-06-21&time=13:50";

/// Panics unless the query of an address says when it is: `DAY`.
pub fn dated(query: &str) {
    assert!(
        query.contains("date=") && query.contains("time="),
        "{query:?} does not say when it is: add page::DAY or page::NIGHT"
    );
}

/// The render scale a test's page holds: the full size. Without it a
/// flight's scale is chosen from how fast frames come (`render::scale`),
/// which on a worker shared by eight Chromes is the worker's load, not
/// the page's: the telemetry test's page dropped to 0.75 (2026-11-30).
pub const SCALE: &str = "scale=off";
/// `SCALE`, with the ground chosen as for a picture a quarter as tall
/// (`detail`, app/src/start.rs): for a test that looks at no ground far
/// from the aircraft. The page is complete a third sooner. The ground
/// the aircraft stands and flies on is the same.
pub const COARSE: &str = "scale=off&detail=0.25";

/// Panics unless the query of an address says when it is and holds its
/// render scale: `SCALE`, or a page that chooses none (`still`, `driven`
/// or a survey's, app/src/lib.rs).
pub fn fixed(query: &str) {
    dated(query);
    let keys: Vec<&str> = query
        .trim_start_matches('?')
        .split('&')
        .map(|p| p.split('=').next().unwrap_or(""))
        .collect();
    assert!(
        ["scale", "still", "driven", "survey"]
            .iter()
            .any(|k| keys.contains(k)),
        "{query:?} lets the page choose its render scale by the worker's load: add page::SCALE"
    );
}

/// Starts the server the build gave the test as `SERVER`, and opens the
/// page with `query`, its picture complete.
pub fn open(query: &str) -> io::Result<(gallery::Server, Chrome)> {
    open_in(query, |width, height| Chrome::launch(width, height, browser::Renderer::of_test()?))
}

/// `open`, in the browser that `launch` starts at a size.
pub fn open_in<P: Page>(query: &str, launch: impl FnOnce(u32, u32) -> io::Result<P>) -> io::Result<(gallery::Server, P)> {
    fixed(query);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let mut page = launch(640, 480)?;
    page.open(&format!("http://localhost:{}/?{query}", server.port))?;
    let patience = page.patience();
    page.wait_for("document.body?.dataset.settled === 'true'", patience)?;
    Ok((server, page))
}

/// The checks of the smoke test that each browser engine passes
/// (app/tests/engines.rs): the page, opened with `open_in`, drew a
/// picture and flies, its pause menu opens and closes, and it logged no
/// panic, uncaught error, or WebGPU validation error. The adapter the
/// page sees is printed.
pub fn starts<P: Page>(p: &mut P) -> io::Result<()> {
    let name = p.browser();
    let patience = p.patience();
    let agent = p.evaluate("navigator.userAgent")?;
    let adapter = p.evaluate(
        "navigator.gpu.requestAdapter({powerPreference: 'high-performance'}).then(a => a && \
         {vendor: a.info.vendor, architecture: a.info.architecture, device: a.info.device, \
          description: a.info.description, fallback: a.info.isFallbackAdapter ?? a.isFallbackAdapter ?? null})",
    )?;
    eprintln!("{name}: {agent}\n{name}'s adapter: {adapter}");
    assert!(adapter.is_object(), "{name} gives the page no WebGPU adapter");
    assert_ne!(adapter["fallback"], Value::Bool(true), "{name} gives the page a fallback adapter, a CPU's");

    // Nothing stopped the page, and its device was not lost.
    let fatal = p.evaluate("document.querySelector('#status.fatal')?.textContent ?? ''")?;
    assert_eq!(fatal, "", "the page stopped in {name}");
    let recovering = p.evaluate("document.body.classList.contains('recovering')")?;
    assert_eq!(recovering, false, "the page lost its GPU device in {name}");

    // The scene is drawn: the sky's and the ground's shades are many
    // colours, the page's own text and panels few.
    let (_, pixels) = gallery::pixels(&p.screenshot()?).map_err(io::Error::other)?;
    let colours = pixels.iter().collect::<std::collections::HashSet<_>>().len();
    assert!(colours > 2000, "{name} shows a picture of {colours} colours: no scene");

    // The flight goes on, frame by frame.
    let clock = "JSON.parse(document.body.dataset.flight ?? '{}').utc ?? null";
    let before = p.evaluate(clock)?.as_f64().expect("a clock");
    p.wait_for(&format!("({clock}) > {before}"), patience)?;
    for _ in 0..10 {
        p.evaluate("new Promise(done => requestAnimationFrame(() => done(true)))")?;
    }

    // Escape opens the pause menu, and Escape closes it.
    for menu in ["document.body.dataset.menu === 'Paused'", "!document.body.dataset.menu"] {
        p.key("Escape", true)?;
        p.key("Escape", false)?;
        p.wait_for(menu, patience)?;
    }

    let problems = gallery::problems_in(p.console());
    assert!(problems.is_empty(), "the page reported in {name}: {problems:#?}");
    Ok(())
}

/// What the page says flies, and how: the body's `data-flight`.
pub fn flight(chrome: &mut Chrome) -> io::Result<Value> {
    let text = chrome.evaluate("document.body.dataset.flight ?? '{}'")?;
    Ok(serde_json::from_str(text.as_str().unwrap_or("{}")).unwrap_or(Value::Null))
}

pub fn number(chrome: &mut Chrome, expression: &str) -> io::Result<f64> {
    Ok(chrome.evaluate(expression)?.as_f64().unwrap_or(f64::NAN))
}

/// The menu that is open, by its title, or "".
pub fn menu(chrome: &mut Chrome) -> io::Result<String> {
    Ok(chrome
        .evaluate("document.body.dataset.menu ?? ''")?
        .as_str()
        .unwrap_or("")
        .to_string())
}

/// Presses and lets go of a key, by its code.
pub fn press(chrome: &mut Chrome, code: &str) -> io::Result<()> {
    chrome.key(code, true)?;
    chrome.key(code, false)
}

/// Clicks the middle of the first element `selector` finds, with the
/// mouse, scrolled into view first as a pilot would.
pub fn click(chrome: &mut Chrome, selector: &str) -> io::Result<()> {
    let at = chrome.evaluate(&format!(
        "(() => {{ const e = document.querySelector({selector:?}); e.scrollIntoView({{block: 'nearest'}}); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }})()"
    ))?;
    let (x, y) = (
        at[0].as_f64().unwrap_or(f64::NAN),
        at[1].as_f64().unwrap_or(f64::NAN),
    );
    assert!(
        x.is_finite() && y.is_finite(),
        "nothing to click at {selector}"
    );
    chrome.click(x, y)
}

/// Clicks into a field of the open menu and types `text` over what is
/// in it.
pub fn fill(chrome: &mut Chrome, id: &str, text: &str) -> io::Result<()> {
    pause_action(chrome, "field", id)?;
    let state = pause(chrome)?;
    for _ in state["editing"]["value"].as_str().unwrap_or("").chars() {
        press(chrome, "Backspace")?;
    }
    for c in text.chars() {
        chrome.type_key("Unidentified", &c.to_string(), false)?;
    }
    press(chrome, "Enter")
}

/// Lets the page draw `n` more frames.
pub fn frames(chrome: &mut Chrome, n: usize) -> io::Result<()> {
    for _ in 0..n {
        chrome.evaluate("new Promise(done => requestAnimationFrame(() => done(true)))")?;
    }
    Ok(())
}

/// The mean of the picture's channels, 0 to 255.
pub fn brightness(chrome: &mut Chrome) -> io::Result<f64> {
    let (_, pixels) = gallery::pixels(&chrome.screenshot()?).map_err(io::Error::other)?;
    Ok(pixels
        .iter()
        .flat_map(|p| p.iter().map(|&c| c as f64))
        .sum::<f64>()
        / (3 * pixels.len()) as f64)
}

/// An instrument's readout, as a number.
pub fn readout(chrome: &mut Chrome, id: &str) -> io::Result<f64> {
    Ok(text(chrome, id)?
        .replace('+', "")
        .parse()
        .unwrap_or(f64::NAN))
}

/// An instrument's readout, as it is written.
pub fn text(chrome: &mut Chrome, id: &str) -> io::Result<String> {
    let value = chrome.evaluate(&format!("document.getElementById('{id}').textContent"))?;
    Ok(value.as_str().unwrap_or("").to_string())
}

/// Where a control is: the body's `data-controls`.
pub fn control(chrome: &mut Chrome, name: &str) -> io::Result<f64> {
    let value = chrome.evaluate("JSON.parse(document.body.dataset.controls ?? '{}')")?;
    Ok(value[name].as_f64().unwrap_or(f64::NAN))
}

/// Has a page opened with `stepped` fly one more step, a tenth of a
/// second, and waits for it to have drawn it.
pub fn step(chrome: &mut Chrome) -> io::Result<()> {
    chrome
        .evaluate(
            "new Promise(done => { document.body.dataset.steps = '1'; \
             const wait = () => document.body.dataset.steps === '0' ? done(true) : requestAnimationFrame(wait); \
             requestAnimationFrame(wait); })",
        )
        .map(|_| ())
}

/// Steps the flight until `expression` holds, for at most `steps`.
pub fn until(chrome: &mut Chrome, expression: &str, steps: usize) -> io::Result<()> {
    for _ in 0..steps {
        if chrome.evaluate(expression)?.as_bool() == Some(true) {
            return Ok(());
        }
        step(chrome)?;
    }
    Err(io::Error::other(format!(
        "{expression} still not true after {steps} steps"
    )))
}

/// Holds a key for `steps` of the flight and lets it go; where the
/// control `name` was with the key still down.
pub fn held(chrome: &mut Chrome, code: &str, steps: usize, name: &str) -> io::Result<f64> {
    chrome.key(code, true)?;
    for _ in 0..steps {
        step(chrome)?;
    }
    let moved = control(chrome, name)?;
    chrome.key(code, false)?;
    Ok(moved)
}

/// The same Rust inspection surface native hosts use; all edits below still
/// go through real keyboard events and the GPU menu's focused row.
pub fn pause(chrome: &mut Chrome) -> io::Result<Value> {
    chrome.evaluate("JSON.parse(document.body.dataset.pause ?? 'null')")
}

/// Moves the open menu's focus to the first row whose label starts with
/// `label`, by the arrow keys, without choosing it.
pub fn focus_row(chrome: &mut Chrome, label: &str) -> io::Result<()> {
    let state = pause(chrome)?;
    let rows = state["rows"].as_array().ok_or_else(|| io::Error::other("no pause menu"))?;
    let target = rows
        .iter()
        .position(|r| r.as_str().unwrap_or("").starts_with(label))
        .ok_or_else(|| io::Error::other(format!("no row {label} in {state}")))?;
    for _ in 0..=rows.len() {
        let focus = pause(chrome)?["focus"].as_u64().unwrap_or(0) as usize;
        if focus == target {
            return Ok(());
        }
        press(chrome, if target > focus { "ArrowDown" } else { "ArrowUp" })?;
    }
    Err(io::Error::other(format!("could not focus {label}")))
}

pub fn pause_action(chrome: &mut Chrome, kind: &str, value: &str) -> io::Result<()> {
    pause_focus(chrome, kind, value)?;
    press(chrome, "Enter")
}

/// Focuses the row of an action, by its kind and value, with the arrows.
pub fn pause_focus(chrome: &mut Chrome, kind: &str, value: &str) -> io::Result<()> {
    let state = pause(chrome)?;
    let actions = state["actions"]
        .as_array()
        .ok_or_else(|| io::Error::other("no pause menu"))?;
    let target = actions
        .iter()
        .position(|a| a["kind"] == kind && a["value"] == value)
        .ok_or_else(|| io::Error::other(format!("no {kind} {value} in {state}")))?;
    let focus = state["focus"].as_u64().unwrap() as usize;
    let key = if target >= focus { "ArrowDown" } else { "ArrowUp" };
    for _ in 0..=actions.len() {
        if pause(chrome)?["focus"].as_u64() == Some(target as u64) { break; }
        press(chrome, key)?;
    }
    assert_eq!(pause(chrome)?["focus"].as_u64(), Some(target as u64));
    Ok(())
}

/// Turns a picker, the field `id`'s row, with → until its row says
/// `value`: the haze's type, the weather's preset.
pub fn pick(chrome: &mut Chrome, id: &str, value: &str) -> io::Result<()> {
    pause_focus(chrome, "field", id)?;
    for _ in 0..16 {
        let state = pause(chrome)?;
        let label = state["actions"].as_array().and_then(|a| a.iter().find(|a| a["kind"] == "field" && a["value"] == id)).and_then(|a| a["label"].as_str()).unwrap_or("").to_string();
        if label.to_lowercase().ends_with(&value.to_lowercase()) {
            return Ok(());
        }
        press(chrome, "ArrowRight")?;
    }
    Err(io::Error::other(format!("{id} never came to {value}")))
}

pub fn pause_resume(chrome: &mut Chrome) -> io::Result<()> {
    press(chrome, "KeyP")?;
    chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;
    Ok(())
}

pub fn pause_discard(chrome: &mut Chrome) -> io::Result<()> {
    if menu(chrome)? != "Paused" {
        press(chrome, "Escape")?;
    }
    // Discard is there only when something is staged.
    let staged = pause(chrome)?["actions"].as_array().is_some_and(|a| a.iter().any(|a| a["kind"] == "discard"));
    if staged {
        pause_action(chrome, "discard", "")?;
    }
    pause_resume(chrome)
}

pub fn pause_aircraft(chrome: &mut Chrome, id: &str) -> io::Result<()> {
    pause_action(chrome, "aircraft", id)?;
    chrome.wait_for(
        "!JSON.parse(document.body.dataset.pause).busy",
        chrome.patience(),
    )?;
    pause_resume(chrome)
}

pub fn pause_thumbnails(chrome: &mut Chrome) -> io::Result<()> {
    chrome.wait_for("(p=>Object.values(p.previews).length===p.entries.filter(e=>e.preview).length && Object.values(p.previews).every(Array.isArray))(JSON.parse(document.body.dataset.pause))",chrome.patience())?;
    present_ui(chrome)
}

/// Restarts from the pause menu's row, as on the Deck: the row acts at
/// once and the flight resumes.
pub fn restart(chrome: &mut Chrome, in_air: bool) -> io::Result<()> {
    if menu(chrome)?.is_empty() {
        press(chrome, "Escape")?;
    }
    if menu(chrome)? != "Paused" {
        press(chrome, "Escape")?;
    }
    pause_action(chrome, "row", if in_air { "Restart on final" } else { "Restart on runway" })?;
    chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;
    Ok(())
}

/// Wait for the previous GPU work, give the updated menu a frame, then
/// wait for that work too. State updates precede surface presentation.
pub fn present_ui(chrome: &mut Chrome) -> io::Result<()> {
    chrome.wait_for("!window.ezfsBusy()", chrome.patience())?;
    frames(chrome, 2)?;
    chrome.wait_for("!window.ezfsBusy()", chrome.patience())?;
    frames(chrome, 1)
}

/// The page's fatal message is wholly on the screen, in letters a phone
/// can be read at, there and on a phone upright and on its side: before
/// 2026-12-05 it was written below the canvas, off the screen, and a
/// phone showed a blank page.
#[allow(dead_code)]
pub fn fatal_in_view(chrome: &mut Chrome) -> io::Result<()> {
    fatal_on_screen(chrome)?;
    for (width, height) in [(390, 844), (844, 390)] {
        chrome.devtools(
            "Emulation.setDeviceMetricsOverride",
            serde_json::json!({"width": width, "height": height, "deviceScaleFactor": 3, "mobile": true}),
        )?;
        fatal_on_screen(chrome)?;
    }
    chrome.devtools("Emulation.clearDeviceMetricsOverride", serde_json::json!({}))?;
    Ok(())
}

fn fatal_on_screen(chrome: &mut Chrome) -> io::Result<()> {
    let seen = chrome.evaluate(
        "(() => { const s = document.querySelector('#status.fatal'); const r = s.getBoundingClientRect(); \
         return {left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: innerWidth, height: innerHeight, \
                 font: parseFloat(getComputedStyle(s).fontSize), visible: getComputedStyle(s).visibility}; })()",
    )?;
    let at = |key: &str| seen[key].as_f64().unwrap_or(f64::NAN);
    assert!(
        at("left") >= 0.0 && at("top") >= 0.0 && at("right") <= at("width") && at("bottom") <= at("height"),
        "the message is not wholly on the screen: {seen}"
    );
    assert!(at("right") - at("left") >= 0.5 * at("width").min(400.0), "the message is squeezed: {seen}");
    // The menus' one size, 11 CSS px (pause::text_size).
    assert!(at("font") >= 11.0, "the message's letters are small: {seen}");
    assert_eq!(seen["visible"], "visible", "{seen}");
    Ok(())
}
