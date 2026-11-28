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
    let chrome = &mut Chrome::launch(640, 480, browser::Renderer::of_test()?)?;
    chrome.before_every_page("Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });")?;
    // Until the page has its status line, it has said nothing.
    chrome.open(&format!("http://localhost:{}/?still&{}", server.port, page::DAY))?;
    let said = chrome.wait_for("document.getElementById('status')?.textContent", Duration::from_secs(300))?;
    let said = said.as_str().unwrap_or("");
    assert!(said.contains("does not offer WebGPU"), "the page says {said:?}");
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
    Ok(())
}
