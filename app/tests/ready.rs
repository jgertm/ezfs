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

const SLOWEST: &str = "performance.getEntriesByType('resource').sort((a, b) => b.duration - a.duration).slice(0, 8).map(e => `${e.name.split('/').slice(-2).join('/')} at ${(e.startTime / 1000).toFixed(1)}: ${((e.responseStart - e.startTime) / 1000).toFixed(1)} + ${((e.responseEnd - e.responseStart) / 1000).toFixed(1)}`).join('; ')";

const MARK: &str = "(name => performance.getEntriesByName('ezfs:' + name)[0]?.startTime / 1000)";

#[test]
fn the_flight_is_ready_before_its_picture_is_complete_and_a_stopped_loop_is_said() -> io::Result<()> {
    page::fixed(&format!("{}&{}", page::SCALE, page::DAY));
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &["--latency-ms", LATENCY])?;
    let chrome = &mut Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    // The heartbeat the watchdog hears, held still on demand.
    chrome.before_every_page(
        "let beat; window.__still = false; window.__frames = 0; Object.defineProperty(window, 'ezfsBeat', { configurable: true, get: () => beat, set: v => { window.__frames += 1; if (!window.__still) beat = v; } });",
    )?;
    chrome.open(&format!("http://localhost:{}/?{}&{}", server.port, page::SCALE, page::DAY))?;
    // What held it back, each second, until it was ready. `open` only
    // starts the page: at first it has no body.
    let start = std::time::Instant::now();
    while chrome.evaluate("performance.getEntriesByName('ezfs:ready').length")? == 0 {
        assert!(start.elapsed() < chrome.patience(), "never ready");
        println!(
            "{:4.0} s: {}, {} frames drawn, {} files fetched",
            start.elapsed().as_secs_f64(),
            chrome.evaluate("document.body?.dataset.unready ?? null")?,
            chrome.evaluate("window.__frames ?? 0")?,
            chrome.evaluate("performance.getEntriesByType('resource').length")?,
        );
        std::thread::sleep(Duration::from_secs(1));
    }
    // What a slow start waited for: the files that took longest, with
    // when each was asked for and how long the server took to begin its
    // answer and to end it, s.
    println!("the slowest files: {}", chrome.evaluate(SLOWEST)?);
    let at = |chrome: &mut Chrome, name: &str| -> io::Result<f64> { Ok(chrome.evaluate(&format!("{MARK}('{name}')"))?.as_f64().unwrap_or(f64::NAN)) };
    let (renderer, ready) = (at(chrome, "renderer")?, at(chrome, "ready")?);
    // The loading screen is gone, the bar full, and the flight drawn.
    chrome.wait_for("!document.body.classList.contains('loading')", Duration::from_secs(2))?;
    assert_eq!(chrome.evaluate("document.getElementById('loading').dataset.progress")?, "1.0000");
    assert_eq!(chrome.evaluate("performance.getEntriesByName('ezfs:complete').length")?, 0, "the picture was complete as soon as ready: the server was not slow enough to tell");
    println!("renderer at {renderer:.1} s, ready at {ready:.1} s");
    assert!(ready - renderer < 15.0, "ready {:.1} s after the shaders", ready - renderer);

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
