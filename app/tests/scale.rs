//! The render scale (`render::scale`, `Renderer::set_scale`): a picture
//! drawn at half the canvas's size and scaled up is the picture drawn
//! at its full size, softer. Over the bay with downtown San Francisco
//! across it, the mean of the picture's channels at 0.5 and 0.75 is the
//! full size's within `MEAN`, and no more than `PIXELS` of its pixels
//! are further than a few levels from it. And what is drawn is chosen
//! by the picture's pixels: at 0.5 the terrain and the buildings, which
//! are drawn as finely as the pixels show (`CHOSEN`), have at most
//! `FEWER` of the full size's triangles in the scene.
//!
//! And a flight chooses its own (`render::scale`, app/src/fidelity.rs):
//! told its GPU is many times slower than it is (`fidelity=slow:K`), the
//! page steps down, its HUD and canvas as they were; told it is not, it
//! comes back; and the level it settled at is where it starts when
//! loaded again.

mod page;

use std::io;

use std::path::Path;

use page::{DAY, brightness};
use serde_json::Value;

/// How far the mean may move, levels of 255, and the share of pixels
/// that may differ by more than `LEVELS`: edges, which scaling softens.
const MEAN: f64 = 0.5;
const LEVELS: u8 = 24;
const PIXELS: f64 = 0.03;
/// Detail comes in levels, each a quarter of the triangles of the one
/// below, and at the test's 640 x 480 much of the view is already at
/// its coarsest: 0.60 of them on the GPU worker, 2026-11-30 (the
/// terrain 0.73, the buildings 0.49), and the full size's own detail
/// would be 1. The rest of the frame's triangles, the shadows', the
/// bridges', the stars', are not chosen by the picture's pixels: with
/// them, which the terrain is now a small part of, it was 0.88.
const FEWER: f64 = 0.8;
/// The scene's draws whose detail the picture's pixels choose.
const CHOSEN: [&str; 2] = ["terrain", "buildings"];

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
            std::fs::write(std::path::Path::new(&out).join(format!("scale-{}.png", scale.replace("&upscale=", "-"))), &png)?;
        }
        let triangles = page::number(
            chrome,
            &format!(
                "JSON.parse(document.body.dataset.stats).draws.filter(d => d.pass === 'scene' && {:?}.includes(d.name)).reduce((sum, d) => sum + d.triangles, 0) / 1000",
                CHOSEN
            ),
        )?;
        Ok((brightness(chrome)?, gallery::pixels(&png).map_err(io::Error::other)?.1, triangles))
    };
    let (full, reference, all) = picture(chrome, "off")?;
    // The mean difference from the full size, levels: what the upscale
    // loses, by the spline and bilinearly.
    let mut lost = Vec::new();
    for scale in ["0.75", "0.5", "0.5&upscale=spline"] {
        let (mean, pixels, triangles) = picture(chrome, scale)?;
        println!("scale {scale}: {triangles:.0}k triangles of {CHOSEN:?} against {all:.0}k");
        if scale == "0.5" {
            assert!(triangles <= FEWER * all, "scale 0.5: {triangles:.0}k triangles of {CHOSEN:?} against the full size's {all:.0}k");
        }
        let far = pixels.iter().zip(&reference).filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > LEVELS)).count() as f64 / pixels.len() as f64;
        let off = pixels.iter().zip(&reference).flat_map(|(a, b)| a.iter().zip(b.iter()).map(|(x, y)| x.abs_diff(*y) as f64)).sum::<f64>() / (3 * pixels.len()) as f64;
        println!("scale {scale}: {off:.3} levels from the full size on the mean");
        lost.push(off);
        println!("scale {scale}: mean {mean:.2} against {full:.2}; {:.2}% of pixels more than {LEVELS} levels off", far * 100.0);
        assert!((mean - full).abs() < MEAN, "scale {scale}: the mean {mean:.2} against {full:.2}");
        assert!(far < PIXELS, "scale {scale}: {:.2}% of pixels more than {LEVELS} levels off", far * 100.0);
    }
    // The spline (`upscale=spline`) is nearer the full size than the
    // bilinear mix.
    assert!(lost[2] < lost[1], "at 0.5 the spline is {:.3} levels from the full size on the mean, bilinearly {:.3}", lost[2], lost[1]);
    Ok(())
}

/// The page's fidelity, as `data-fidelity` says it.
fn fidelity(chrome: &mut browser::Chrome) -> io::Result<Value> {
    let text = chrome.evaluate("document.body.dataset.fidelity ?? 'null'")?;
    serde_json::from_str(text.as_str().unwrap_or("null")).map_err(io::Error::other)
}

/// Where the HUD's panels and the canvas are, CSS pixels.
fn layout(chrome: &mut browser::Chrome) -> io::Result<Value> {
    chrome.evaluate(
        "JSON.stringify(['view', 'flags', 'instruments'].map(id => { const r = document.getElementById(id).getBoundingClientRect(); return [id, r.x, r.y, r.width, r.height]; }))",
    )
}

#[test]
fn a_flight_steps_down_comes_back_and_remembers() -> io::Result<()> {
    // A flight, held still so that the scene is the same throughout; at
    // 1280 by 720, whose least scale is a half.
    let place = "paused&lat=37.8162&lon=-122.372&agl=6&heading=219&pitch=1&camera=cockpit&hide-aircraft";
    let query = format!("{place}&{DAY}");
    page::dated(&query);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let mut chrome = browser::Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    let patience = chrome.patience();
    let url = |extra: &str| format!("http://localhost:{}/?{query}{extra}", server.port);
    // What it went through, kept with the test's outputs.
    let began = std::time::Instant::now();
    let mut trace = Vec::new();
    let mut note = |what: &str, f: &Value| {
        println!("{what}: {f}");
        trace.push(serde_json::json!({"at": began.elapsed().as_secs_f64(), "what": what, "fidelity": f}));
    };
    // Nothing saved from before: a fresh profile.
    chrome.open(&url("&fidelity=slow:40"))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", patience)?;
    let before = layout(&mut chrome)?;
    let f = fidelity(&mut chrome)?;
    note("at the start", &f);
    assert_eq!(f["first"]["saved"], false, "{f}");
    // Forty times slower: down to the least scale.
    chrome.wait_for("(f => f && f.scale <= f.least && f.rate <= 30)(JSON.parse(document.body.dataset.fidelity ?? 'null'))", patience)?;
    let down = fidelity(&mut chrome)?;
    note("stepped down", &down);
    assert_eq!(layout(&mut chrome)?, before, "the HUD or the canvas moved as the scale changed");
    // As it is: back up, to the full detail and a larger picture.
    chrome.evaluate("window.flightsimFidelity(1)")?;
    chrome.wait_for("(f => f && f.rung === 0 && f.scale > f.least && f.settled && f.saved && f.saved.scale === f.scale)(JSON.parse(document.body.dataset.fidelity ?? 'null'))", patience)?;
    let up = fidelity(&mut chrome)?;
    note("came back", &up);
    assert_eq!(layout(&mut chrome)?, before, "the HUD or the canvas moved as the scale changed");
    // Loaded again, the page starts where it settled.
    let stored = chrome.evaluate("localStorage.getItem('flightsim.fidelity.v1')")?;
    let stored: Value = serde_json::from_str(stored.as_str().unwrap_or("null")).map_err(io::Error::other)?;
    note("saved", &stored);
    chrome.open(&url(""))?;
    chrome.wait_for("document.body?.dataset.fidelity !== undefined", patience)?;
    let again = fidelity(&mut chrome)?;
    note("loaded again", &again);
    assert_eq!(again["first"]["saved"], true, "{again}");
    if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&out).join("fidelity.json"), serde_json::to_string_pretty(&trace)?)?;
    }
    for field in ["scale", "rung", "rate"] {
        assert_eq!(again["first"][field].as_f64(), stored[field].as_f64(), "{field}: {again} against {stored}");
    }
    Ok(())
}
