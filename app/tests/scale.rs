//! The render scale (`render::scale`, `Renderer::set_scale`): a picture
//! drawn at half the canvas's size and scaled up is the picture drawn
//! at its full size, softer. Over the bay with downtown San Francisco
//! across it, the mean of the picture's channels at 0.5 and 0.75 is the
//! full size's within `MEAN`, and no more than `PIXELS` of its pixels
//! are further than a few levels from it.

mod page;

use std::io;

use page::{DAY, brightness};

/// How far the mean may move, levels of 255, and the share of pixels
/// that may differ by more than `LEVELS`: edges, which scaling softens.
const MEAN: f64 = 0.5;
const LEVELS: u8 = 24;
const PIXELS: f64 = 0.03;

#[test]
fn a_picture_drawn_smaller_is_the_picture_scaled_up() -> io::Result<()> {
    let place = "paused&bare&still&lat=37.8162&lon=-122.372&agl=6&heading=219&pitch=1&camera=cockpit&hide-aircraft";
    let (_server, chrome) = &mut page::open(&format!("{place}&{DAY}"))?;
    // Each picture, the full size's too, from a scene set in the page,
    // and kept with the test's outputs to look at.
    let mut picture = |chrome: &mut browser::Chrome, scale: &str| -> io::Result<(f64, Vec<[u8; 3]>)> {
        chrome.evaluate(&format!("window.flightsimScene('?{place}&scale={scale}&{DAY}')"))?;
        chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
        let png = chrome.screenshot()?;
        if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            std::fs::write(std::path::Path::new(&out).join(format!("scale-{scale}.png")), &png)?;
        }
        Ok((brightness(chrome)?, gallery::pixels(&png).map_err(io::Error::other)?.1))
    };
    let (full, reference) = picture(chrome, "off")?;
    for scale in ["0.75", "0.5"] {
        let (mean, pixels) = picture(chrome, scale)?;
        let far = pixels.iter().zip(&reference).filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > LEVELS)).count() as f64 / pixels.len() as f64;
        println!("scale {scale}: mean {mean:.2} against {full:.2}; {:.2}% of pixels more than {LEVELS} levels off", far * 100.0);
        assert!((mean - full).abs() < MEAN, "scale {scale}: the mean {mean:.2} against {full:.2}");
        assert!(far < PIXELS, "scale {scale}: {:.2}% of pixels more than {LEVELS} levels off", far * 100.0);
    }
    Ok(())
}
