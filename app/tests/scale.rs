//! The render scale (`render::scale`, `Renderer::set_scale`): a picture
//! drawn at half the canvas's size and scaled up is the picture drawn
//! at its full size, softer. Over the bay with downtown San Francisco
//! across it, the mean of the picture's channels at 0.5 and 0.75 is the
//! full size's within `MEAN`, and no more than `PIXELS` of its pixels
//! are further than a few levels from it. And what is drawn is chosen
//! by the picture's pixels: at 0.5 the scene has at most `FEWER` of the
//! full size's triangles.

mod page;

use std::io;

use page::{DAY, brightness};

/// How far the mean may move, levels of 255, and the share of pixels
/// that may differ by more than `LEVELS`: edges, which scaling softens.
const MEAN: f64 = 0.5;
const LEVELS: u8 = 24;
const PIXELS: f64 = 0.03;
/// Detail comes in levels, each a quarter of the triangles of the one
/// below, and at the test's 640 x 480 much of the view is already at
/// its coarsest: 0.70 of them on the GPU worker, 2026-11-30, and the
/// full size's own detail would be 1.
const FEWER: f64 = 0.8;

#[test]
fn a_picture_drawn_smaller_is_the_picture_scaled_up() -> io::Result<()> {
    let place = "paused&bare&still&lat=37.8162&lon=-122.372&agl=6&heading=219&pitch=1&camera=cockpit&hide-aircraft";
    let (_server, chrome) = &mut page::open(&format!("{place}&{DAY}"))?;
    // Each picture, the full size's too, from a scene set in the page,
    // and kept with the test's outputs to look at.
    let mut picture = |chrome: &mut browser::Chrome, scale: &str| -> io::Result<(f64, Vec<[u8; 3]>, f64)> {
        chrome.evaluate(&format!("window.flightsimScene('?{place}&scale={scale}&{DAY}')"))?;
        chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
        let png = chrome.screenshot()?;
        if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            std::fs::write(std::path::Path::new(&out).join(format!("scale-{scale}.png")), &png)?;
        }
        let triangles = page::number(chrome, "Number(document.getElementById('triangles').textContent)")?;
        Ok((brightness(chrome)?, gallery::pixels(&png).map_err(io::Error::other)?.1, triangles))
    };
    let (full, reference, all) = picture(chrome, "off")?;
    for scale in ["0.75", "0.5"] {
        let (mean, pixels, triangles) = picture(chrome, scale)?;
        println!("scale {scale}: {triangles}k triangles against {all}k");
        if scale == "0.5" {
            assert!(triangles <= FEWER * all, "scale 0.5: {triangles}k triangles against the full size's {all}k");
        }
        let far = pixels.iter().zip(&reference).filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > LEVELS)).count() as f64 / pixels.len() as f64;
        println!("scale {scale}: mean {mean:.2} against {full:.2}; {:.2}% of pixels more than {LEVELS} levels off", far * 100.0);
        assert!((mean - full).abs() < MEAN, "scale {scale}: the mean {mean:.2} against {full:.2}");
        assert!(far < PIXELS, "scale {scale}: {:.2}% of pixels more than {LEVELS} levels off", far * 100.0);
    }
    Ok(())
}
