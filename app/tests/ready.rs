//! A start on a slow tile server: the flight is ready to begin, and the
//! loading screen gone, in seconds, long before the picture is complete;
//! what is farther streams in under the flight. And the page's
//! watchdog: a loop that stops drawing is said, and unsaid when it
//! draws again.

mod page;

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;

/// A Bay Area start's tiles from a server this far away, ms each.
const LATENCY: &str = "100";

const MARK: &str = "(name => performance.getEntriesByName('ezfs:' + name)[0]?.startTime / 1000)";

#[test]
fn the_flight_is_ready_before_its_picture_is_complete_and_a_stopped_loop_is_said() -> io::Result<()> {
    page::fixed(&format!("{}&{}", page::SCALE, page::DAY));
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &["--latency-ms", LATENCY])?;
    let chrome = &mut Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    // The heartbeat the watchdog hears, held still on demand.
    chrome.before_every_page(
        "let beat; window.__still = false; Object.defineProperty(window, 'ezfsBeat', { configurable: true, get: () => beat, set: v => { if (!window.__still) beat = v; } });",
    )?;
    chrome.open(&format!("http://localhost:{}/?{}&{}", server.port, page::SCALE, page::DAY))?;
    // What held it back, each second, until it was ready.
    let start = std::time::Instant::now();
    while chrome.evaluate("performance.getEntriesByName('ezfs:ready').length")? == 0 {
        assert!(start.elapsed() < chrome.patience(), "never ready");
        println!("{:4.0} s: {}", start.elapsed().as_secs_f64(), chrome.evaluate("document.body.dataset.unready ?? null")?);
        std::thread::sleep(Duration::from_secs(1));
    }
    let at = |chrome: &mut Chrome, name: &str| -> io::Result<f64> { Ok(chrome.evaluate(&format!("{MARK}('{name}')"))?.as_f64().unwrap_or(f64::NAN)) };
    let (renderer, ready) = (at(chrome, "renderer")?, at(chrome, "ready")?);
    // The loading screen is gone, the bar full, and the flight drawn.
    chrome.wait_for("!document.body.classList.contains('loading')", Duration::from_secs(2))?;
    assert_eq!(chrome.evaluate("document.getElementById('loading').dataset.progress")?, "1.0000");
    assert_eq!(chrome.evaluate("performance.getEntriesByName('ezfs:complete').length")?, 0, "the picture was complete as soon as ready: the server was not slow enough to tell");
    chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0", chrome.patience())?;
    let complete = at(chrome, "complete")?;
    println!("renderer at {renderer:.1} s, ready at {ready:.1} s, complete at {complete:.1} s");
    assert!(ready - renderer < 15.0, "ready {:.1} s after the shaders", ready - renderer);
    assert!(complete - ready > 2.0, "ready at {ready:.1} s and complete at {complete:.1} s");

    // The loop stops: within 15 s and a little, said, in view.
    chrome.evaluate("window.__still = true")?;
    let said = chrome.wait_for("document.querySelector('#status.fatal')?.textContent", Duration::from_secs(25))?;
    assert!(said.as_str().is_some_and(|s| s.contains("stopped drawing")), "{said}");
    page::fatal_in_view(chrome)?;
    // It draws again: unsaid.
    chrome.evaluate("window.__still = false")?;
    chrome.wait_for("document.querySelector('#status.fatal') === null", Duration::from_secs(5))?;
    Ok(())
}
