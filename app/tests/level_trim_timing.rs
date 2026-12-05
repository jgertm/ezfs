//! How long one press of trim for level flight (L3) takes in the page as
//! it ships (`//server:opt`, `?opt`), in the worker's Chrome: the page
//! driven a frame at a time (`driven`), a made-up pad's L3 pressed for
//! one frame, and the time of each frame (in `flightsimFrame`) from then
//! until the trim is set, the solve spread over them
//! (`session::level_trim::Solve`), beside the frames before. A number to
//! read: `manual`.
//!
//!     bazelisk test //app:level_trim_timing_test --test_output=all

use std::path::Path;
use std::{env, io};

use browser::Chrome;

mod page;

const FAKE_PAD: &str = "
    window.fake = {
        id: 'Fake Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)',
        index: 0, connected: true, mapping: 'standard', timestamp: 0,
        axes: [0, 0, 0, 0],
        buttons: Array.from({length: 17}, () => ({pressed: false, touched: false, value: 0})),
    };
    window.press = (button, value) => {
        fake.buttons[button] = {pressed: value > 0, touched: value > 0, value};
        fake.timestamp = performance.now();
    };
    navigator.getGamepads = () => [window.fake, null, null, null];
    window.frame = async () => {
        const turn = () => new Promise(done => {
            const channel = new MessageChannel();
            channel.port1.onmessage = () => done();
            channel.port2.postMessage(0);
        });
        const start = performance.now();
        window.flightsimFrame();
        const ms = performance.now() - start;
        const lap = window.flightsimCpuLaps()['flight: tick'] ?? NaN;
        do { await turn(); } while (window.flightsimBusy());
        return [ms, lap, JSON.parse(document.body.dataset.controls ?? '{}').trim ?? NaN];
    };
    true";

/// One frame: its time in `flightsimFrame`, ms, its input lap, ms, and
/// the pitch trim after it.
fn frame(chrome: &mut Chrome) -> io::Result<(f64, f64, f64)> {
    let v = chrome.evaluate("window.frame()")?;
    let n = |i: usize| v[i].as_f64().unwrap_or(f64::NAN);
    Ok((n(0), n(1), n(2)))
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

#[test]
fn a_press_of_level_trim_takes() -> io::Result<()> {
    let server = env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    for (aircraft, speed) in [("c172sp", 46.0), ("pc21", 60.0), ("pc21", 110.0)] {
        let chrome = &mut Chrome::launch(480, 270, browser::Renderer::of_test()?)?;
        let query = format!("opt&driven&aircraft={aircraft}&agl=1500&speed={speed}&heading=300&{}", page::DAY);
        page::fixed(&query);
        chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
        chrome.wait_for("typeof window.flightsimFrame === 'function'", chrome.patience())?;
        chrome.evaluate(FAKE_PAD)?;
        // The pad woken, and the page past its first frames.
        for _ in 0..120 {
            frame(chrome)?;
        }
        let mut solving: Vec<Vec<(f64, f64, f64)>> = Vec::new();
        let mut around = Vec::new();
        for _ in 0..5 {
            for _ in 0..20 {
                around.push(frame(chrome)?);
            }
            let before = around.last().map_or(f64::NAN, |x| x.2);
            chrome.evaluate("press(10, 1)")?;
            let mut these = vec![frame(chrome)?];
            chrome.evaluate("press(10, 0)")?;
            // Until the trim is set, and a frame after: the last of the
            // solve is in the frame that sets it.
            while these.len() < 60 && these.last().unwrap().2 == before {
                these.push(frame(chrome)?);
            }
            solving.push(these);
        }
        let most = |v: &[(f64, f64, f64)], i: usize| v.iter().map(|x| if i == 0 { x.0 } else { x.1 }).fold(0.0, f64::max);
        println!(
            "{aircraft} at {speed} m/s: each press, frames to the trim set {:?}, the longest frame ms {:?}, the longest tick lap ms {:?}; other frames, median frame {:.1} ms, tick lap {:.2} ms; trims {:?}",
            solving.iter().map(|v| v.len()).collect::<Vec<_>>(),
            solving.iter().map(|v| most(v, 0).round()).collect::<Vec<_>>(),
            solving.iter().map(|v| (most(v, 1) * 10.0).round() / 10.0).collect::<Vec<_>>(),
            median(around.iter().map(|x| x.0).collect()),
            median(around.iter().map(|x| x.1).collect()),
            solving.iter().map(|v| v.last().unwrap().2).collect::<Vec<_>>(),
        );
    }
    Ok(())
}
