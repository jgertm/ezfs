//! A browser without WebGPU, the one graphics API the simulator draws
//! with: the page says so, plainly and in the middle, and nothing else.
//! Chrome is made into such a browser by taking `navigator.gpu` away
//! before the page's own scripts run.

mod page;

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;

#[test]
fn a_browser_without_webgpu_is_told_so() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(640, 480)?;
    chrome.before_every_page("Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });")?;
    // Until the page has its status line, it has said nothing.
    chrome.open(&format!("http://localhost:{}/?still&{}", server.port, page::DAY))?;
    let said = chrome.wait_for("document.getElementById('status')?.textContent", Duration::from_secs(300))?;
    let said = said.as_str().unwrap_or("");
    assert!(said.starts_with("No WebGPU") && said.contains("This browser  no WebGPU"), "the page says {said:?}");
    let state = chrome.evaluate(
        "(() => { const s = document.getElementById('status'); const r = s.getBoundingClientRect(); \
         return [s.classList.contains('fatal'), getComputedStyle(s).display, r.width > 0 && r.height > 0, \
                 document.body.classList.contains('loading'), document.body.dataset.settled ?? null]; })()",
    )?;
    assert_eq!(
        state,
        serde_json::json!([true, "block", true, false, null]),
        "the message is shown as the page's one thing, the loading screen gone, and nothing drawn"
    );
    in_view(chrome)?;
    on_a_phone(chrome)?;
    // The text is longer in German.
    chrome.open(&format!("http://localhost:{}/?lang=de&still&{}", server.port, page::DAY))?;
    let said = chrome.wait_for("document.getElementById('status')?.textContent", Duration::from_secs(300))?;
    assert!(said.as_str().is_some_and(|said| said.contains("iPadOS 26")), "the page says {said:?}");
    on_a_phone(chrome)
}

/// The message in view on a phone, upright and on its side.
fn on_a_phone(chrome: &mut Chrome) -> io::Result<()> {
    for (width, height) in [(390, 844), (844, 390)] {
        chrome.devtools(
            "Emulation.setDeviceMetricsOverride",
            serde_json::json!({"width": width, "height": height, "deviceScaleFactor": 3, "mobile": true}),
        )?;
        in_view(chrome)?;
    }
    Ok(())
}

/// A stack that is full stops the app's code without a panic. The page says
/// that, and not what the app's next code finds still borrowed.
#[test]
fn a_full_stack_is_said() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(390, 844)?;
    chrome.before_every_page(
        "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => ({ requestAdapter() { throw new RangeError('Maximum call stack size exceeded.'); } }) });",
    )?;
    chrome.open(&format!("http://localhost:{}/?still&{}", server.port, page::DAY))?;
    let said = chrome.wait_for("document.querySelector('#status.fatal')?.textContent", Duration::from_secs(300))?;
    println!("the page says {said}");
    let said = said.as_str().unwrap_or("");
    assert!(said.starts_with("RangeError: Maximum call stack size exceeded.") && said.contains("requestAdapter"), "the page says {said:?}");
    in_view(chrome)
}

/// The message is wholly on the screen, in letters a phone can be read at.
fn in_view(chrome: &mut Chrome) -> io::Result<()> {
    let seen = chrome.evaluate(
        "(() => { const s = document.getElementById('status'); const r = s.getBoundingClientRect(); \
         return {left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: innerWidth, height: innerHeight, \
                 font: parseFloat(getComputedStyle(s).fontSize), scrolls: s.scrollHeight > s.clientHeight}; })()",
    )?;
    let at = |key: &str| seen[key].as_f64().unwrap_or(f64::NAN);
    assert!(
        at("left") >= 0.0 && at("top") >= 0.0 && at("right") <= at("width") && at("bottom") <= at("height"),
        "the message is not wholly on the screen: {seen}"
    );
    assert!(at("right") - at("left") >= 0.5 * at("width").min(400.0), "the message is squeezed: {seen}");
    // The menus' one size, 11 CSS px (pause::text_size).
    assert!(at("font") >= 11.0, "the message's letters are small: {seen}");
    assert_eq!(seen["scrolls"], false, "the message does not fit: {seen}");
    Ok(())
}

/// A page that could not start fails whatever waits for it, at once and
/// with what the page said: a wait that ran out its limit took
/// two minutes to say the same.
#[test]
fn a_page_that_could_not_start_fails_a_wait_at_once() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(640, 480)?;
    chrome.open(&format!("http://localhost:{}/?no-such-setting=1&{}&{}", server.port, page::SCALE, page::DAY))?;
    let start = std::time::Instant::now();
    let error = chrome
        .wait_for("document.body?.dataset.controls", Duration::from_secs(300))
        .expect_err("the page has no first frame");
    assert!(error.to_string().contains("not a known setting"), "the wait fails with {error}");
    assert!(start.elapsed() < Duration::from_secs(60), "the wait took {:?}", start.elapsed());
    Ok(())
}
