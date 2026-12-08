//! The panel is GPU pixels on the canvas; there is no hint line, and
//! no frame rate without `?telemetry`.
use crate::page;
use std::{io, path::Path};

#[test]
fn camera_round_trip() -> io::Result<()> {
    let server = gallery::serve(Path::new(&std::env::var("SERVER").unwrap()), &[])?;
    let mut chrome = browser::Chrome::launch(1280, 800, browser::Renderer::of_test()?)?;
    for (aircraft, pitch) in [("c172sp", 12), ("pc21", -8)] {
        chrome.open(&format!("http://localhost:{}/?paused&camera=cockpit&aircraft={aircraft}&agl=450&pitch={pitch}&scale=0.6&meter=off&{}", server.port, page::DAY))?;
        // The loading screen covers the picture until its first complete
        // frame (web/page.html, `body.loading`): since 2026-12-05 this
        // waited only for the app's code and photographed the loading
        // screen.
        chrome.wait_for(
            "typeof window.ezfsBusy === 'function' && !document.body.classList.contains('loading')",
            chrome.patience(),
        )?;
        for (n, camera) in ["cockpit", "observer", "chase", "cockpit"].into_iter().enumerate() {
            if n != 0 {
                page::press(&mut chrome, "KeyC")?;
            }
            chrome.wait_for(
                &format!("document.getElementById('camera').textContent === '{camera}'"),
                chrome.patience(),
            )?;
            page::present_ui(&mut chrome)?;
            let picture = chrome.screenshot()?;
            if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
                std::fs::write(
                    Path::new(&dir).join(format!("{aircraft}-{n}-{camera}.png")),
                    &picture,
                )?;
            }
            let (width, pixels) = gallery::pixels(&picture).map_err(io::Error::other)?;
            let count = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>, color: [u8; 3]| {
                ys.flat_map(|y| pixels[y * width + xs.start..y * width + xs.end].iter())
                    .filter(|p| p.iter().zip(color).all(|(&a, b)| a.abs_diff(b) <= 1))
                    .count()
            };
            // No frame rate without `?telemetry`, and no hint line.
            assert_eq!(count(1180..1280, 15..40, [232, 240, 247]), 0, "{aircraft} {camera} FPS");
            assert_eq!(count(16..200, 16..40, [148, 171, 191]), 0, "flight hint");
            assert_eq!(
                count(
                    350..950,
                    490..790,
                    if aircraft == "c172sp" {
                        [23, 71, 92]
                    } else {
                        [31, 107, 179]
                    }
                ) > 250,
                camera == "cockpit",
                "attitude sky"
            );
        }
    }
    // A deterministic moving pass, through the public observer query, with
    // before/closest/after/cut pictures kept as visual evidence.
    chrome.evaluate(&format!("window.ezfsScene('?stepped&carried&camera=observer&aircraft=pc21&lat=37.5&lon=-122.2&agl=150&heading=318&speed=90&scale=0.6&meter=off&{}')", page::DAY))?;
    chrome.wait_for("document.getElementById('camera').textContent === 'observer'", chrome.patience())?;
    let start = page::flight(&mut chrome)?;
    for n in 0..71 {
        page::step(&mut chrome)?;
        if [0, 25, 35, 59, 70].contains(&n) {
            let picture = chrome.screenshot()?;
            if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
                std::fs::write(Path::new(&dir).join(format!("observer-pass-{n:02}.png")), picture)?;
            }
        }
    }
    let end = page::flight(&mut chrome)?;
    assert_ne!(start["lat"], end["lat"], "the observer pass must move");
    Ok(())
}
