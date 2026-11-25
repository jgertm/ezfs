//! What the browser tests of the menus share: the page opened in the
//! pinned headless Chrome, and a pilot's hands on its keys and mouse.

// Each test uses some of these.
#![allow(dead_code)]

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use serde_json::Value;

/// Starts the server the build gave the test as `SERVER`, and opens the
/// page with `query`, its picture complete.
pub fn open(query: &str) -> io::Result<(gallery::Server, Chrome)> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let mut chrome = Chrome::launch(640, 480, browser::Graphics::WebGpu, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", Duration::from_secs(900))?;
    Ok((server, chrome))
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
    Ok(chrome.evaluate("document.body.dataset.menu ?? ''")?.as_str().unwrap_or("").to_string())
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
    let (x, y) = (at[0].as_f64().unwrap_or(f64::NAN), at[1].as_f64().unwrap_or(f64::NAN));
    assert!(x.is_finite() && y.is_finite(), "nothing to click at {selector}");
    chrome.click(x, y)
}

/// Clicks into a field of the open menu and types `text` over what is
/// in it.
pub fn fill(chrome: &mut Chrome, id: &str, text: &str) -> io::Result<()> {
    click(chrome, &format!("#{id}"))?;
    chrome.evaluate(&format!("document.getElementById({id:?}).value = ''"))?;
    chrome.insert_text(text)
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
    Ok(pixels.iter().flat_map(|p| p.iter().map(|&c| c as f64)).sum::<f64>() / (3 * pixels.len()) as f64)
}
