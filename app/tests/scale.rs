//! The render scale (`render::scale`, `Renderer::set_scale`): a picture
//! drawn at half the canvas's size and scaled up is the picture drawn
//! at its full size, softer. Over the bay with downtown San Francisco
//! across it, the mean of the picture's channels at 0.5 and 0.75 is the
//! full size's within `MEAN`, and no more than `PIXELS` of its pixels
//! are further than a few levels from it. And what is drawn is chosen
//! by the picture's pixels: at 0.5 the terrain and the buildings, which
//! are drawn as finely as the pixels show (`CHOSEN`), have at most
//! `FEWER` of the full size's triangles in the scene.

use crate::page;

use std::io;

use page::{DAY, brightness};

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
        chrome.evaluate(&format!("window.ezfsScene('?{place}&scale={scale}&{DAY}')"))?;
        chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
        let png = chrome.screenshot()?;
        if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            std::fs::write(std::path::Path::new(&out).join(format!("scale-{scale}.png")), &png)?;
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
    for scale in ["0.75", "0.5"] {
        let (mean, pixels, triangles) = picture(chrome, scale)?;
        println!("scale {scale}: {triangles:.0}k triangles of {CHOSEN:?} against {all:.0}k");
        if scale == "0.5" {
            assert!(triangles <= FEWER * all, "scale 0.5: {triangles:.0}k triangles of {CHOSEN:?} against the full size's {all:.0}k");
        }
        let far = pixels.iter().zip(&reference).filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > LEVELS)).count() as f64 / pixels.len() as f64;
        println!("scale {scale}: mean {mean:.2} against {full:.2}; {:.2}% of pixels more than {LEVELS} levels off", far * 100.0);
        assert!((mean - full).abs() < MEAN, "scale {scale}: the mean {mean:.2} against {full:.2}");
        assert!(far < PIXELS, "scale {scale}: {:.2}% of pixels more than {LEVELS} levels off", far * 100.0);
    }
    Ok(())
}

/// The page's wiring to its fidelity (app/src/fidelity.rs), with the
/// controller fed inputs the test chooses (`fidelity=fed`), on a clock
/// of its own: the level is drawn at, the HUD and the canvas stay where
/// they are, the level settled at is saved and read by the next flight,
/// and a page that holds a scale or is still has none. What the
/// controller does with its inputs is `render::scale`'s unit tests'.
mod fed {
    use std::io;
    use std::path::Path;

    use serde_json::{Value, json};

    use super::page::{self, DAY};

    /// Where it is: the bay with San Francisco across it, held still.
    const PLACE: &str = "paused&lat=37.8162&lon=-122.372&agl=6&heading=219&pitch=1&camera=cockpit&hide-aircraft";
    const WIDTH: u32 = 1280;
    const HEIGHT: u32 = 720;
    /// The display's tick, ms.
    const TICK: f64 = 1000.0 / 60.0;

    /// A device: its frame takes the page `cpu` ms and the GPU `fixed`
    /// plus `pixels` times the share of the canvas drawn.
    struct Device {
        cpu: f64,
        fixed: f64,
        pixels: f64,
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

    /// Feeds `seconds` of `device` from `*t`, a second at a time, each
    /// second's frames as long as the level the last left asks: ticks of
    /// a 60 Hz display, a frame each time the rate allows and the frame
    /// before is done. What the page says after.
    fn fly(chrome: &mut browser::Chrome, t: &mut f64, device: &Device, seconds: u32) -> io::Result<Value> {
        let mut said = fidelity(chrome)?;
        let mut last_done: Option<f64> = None;
        let mut given = f64::NEG_INFINITY;
        for _ in 0..seconds {
            let scale = said["scale"].as_f64().unwrap_or(1.0);
            let rate = said["rate"].as_f64().unwrap_or(60.0);
            let gpu = device.fixed + device.pixels * scale * scale;
            let mut inputs = Vec::new();
            let end = *t + 1000.0;
            while *t < end {
                inputs.push(json!({"tick": *t}));
                if *t - given >= 1000.0 / rate - TICK / 2.0 && last_done.is_none_or(|d| d <= *t) {
                    let done = *t + device.cpu.max(gpu);
                    let interval = last_done.map_or(0.0, |d| done - d);
                    inputs.push(json!({"frame": [done, interval, device.cpu, gpu]}));
                    given = *t;
                    last_done = Some(done);
                }
                *t += TICK;
            }
            let answer = chrome.evaluate(&format!("window.ezfsFidelityFeed({:?})", serde_json::to_string(&inputs)?))?;
            said = serde_json::from_str(answer.as_str().ok_or_else(|| io::Error::other(format!("fed nothing: {answer}")))?).map_err(io::Error::other)?;
        }
        Ok(said)
    }

    /// Waits for the picture the level asks to be drawn: its size.
    fn drawn_at(chrome: &mut browser::Chrome, scale: f64) -> io::Result<()> {
        let of = |side: u32| ((side as f64 * scale).round() as u32).clamp(1, side);
        let want = format!("{}x{}", of(WIDTH), of(HEIGHT));
        chrome.wait_for(&format!("document.body.dataset.picture === '{want}'"), chrome.patience())?;
        Ok(())
    }

    #[test]
    fn the_page_draws_at_the_level_it_is_fed_and_remembers_it() -> io::Result<()> {
        let query = format!("{PLACE}&{DAY}&fidelity=fed");
        page::dated(&query);
        let server = std::env::var("SERVER").expect("SERVER is set by the build");
        let server = gallery::serve(Path::new(&server), &[])?;
        let mut chrome = browser::Chrome::launch(WIDTH, HEIGHT, browser::Renderer::of_test()?)?;
        let patience = chrome.patience();
        // Not waited for: the picture, which is not what is tested.
        chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
        chrome.wait_for("document.body?.dataset.fidelity !== undefined && document.body?.dataset.picture !== undefined", patience)?;
        let start = fidelity(&mut chrome)?;
        println!("at the start: {start}");
        assert_eq!(start["first"]["saved"], false, "a fresh profile has nothing saved: {start}");
        assert_eq!((start["least"].as_f64(), start["most"].as_f64()), (Some(0.5), Some(1.0)), "{start}");
        drawn_at(&mut chrome, start["scale"].as_f64().unwrap())?;
        let before = layout(&mut chrome)?;

        // A GPU that takes 49 ms at the full size, the pixels its cost:
        // 30 frames a second at a smaller picture, held, and saved.
        let mut t = 1.0e9;
        let heavy = Device { cpu: 4.0, fixed: 4.0, pixels: 45.0 };
        let down = fly(&mut chrome, &mut t, &heavy, 15)?;
        println!("heavy: {down}");
        let scale = down["scale"].as_f64().unwrap();
        assert_eq!(down["rate"].as_f64(), Some(30.0), "{down}");
        assert!(scale < 1.0 && scale >= 0.5, "{down}");
        assert_eq!(down["settled"], true, "{down}");
        assert_eq!(down["saved"]["scale"].as_f64(), Some(scale), "the level held is saved: {down}");
        // The line the native program writes to its log at each change
        // says the same level, and the times it was chosen from. The page
        // writes it with its next frame, after the feed's answer.
        chrome.wait_for(&format!("document.body.dataset.level?.startsWith('scale {scale:.4} of ')"), patience)?;
        let line = chrome.evaluate("document.body.dataset.level")?;
        let line = line.as_str().unwrap_or_default();
        assert!(line.starts_with(&format!("scale {scale:.4} of ")) && line.contains(", detail ") && line.contains(", 30 frames/s of 60 Hz, cpu ") && line.contains(" ms, gpu "), "{line}");
        drawn_at(&mut chrome, scale)?;
        assert_eq!(layout(&mut chrome)?, before, "the HUD or the canvas moved with the picture's scale");
        let stored = chrome.evaluate("localStorage.getItem('ezfs.fidelity.v2')")?;
        let stored: Value = serde_json::from_str(stored.as_str().unwrap_or("null")).map_err(io::Error::other)?;
        println!("stored: {stored}");
        assert_eq!(stored["scale"].as_f64(), Some(scale), "{stored}");

        // The next flight on this adapter and canvas starts there.
        chrome.evaluate(&format!("window.ezfsScene('?{query}')"))?;
        chrome.wait_for("(f => f && f.first && f.first.saved)(JSON.parse(document.body.dataset.fidelity ?? 'null'))", patience)?;
        let again = fidelity(&mut chrome)?;
        println!("the next flight: {again}");
        for field in ["scale", "rung", "rate"] {
            assert_eq!(again["first"][field].as_f64(), stored[field].as_f64(), "{field}: {again} against {stored}");
        }
        drawn_at(&mut chrome, scale)?;

        // A light frame: back to 60 and the full size.
        let light = Device { cpu: 3.0, fixed: 1.0, pixels: 7.0 };
        let up = fly(&mut chrome, &mut t, &light, 20)?;
        println!("light: {up}");
        assert_eq!((up["scale"].as_f64(), up["rung"].as_f64(), up["rate"].as_f64()), (Some(1.0), Some(0.0), Some(60.0)), "{up}");
        // With room to spare, and the GPU's time measured, the buildings
        // reach out past full detail (`render::scale`, "Reach").
        if up["most_reach"].as_u64().is_some_and(|most| most > 0) {
            assert!(up["reach"].as_u64().is_some_and(|reach| reach > 0), "room to spare and the reach not taken: {up}");
        }
        drawn_at(&mut chrome, 1.0)?;
        assert_eq!(layout(&mut chrome)?, before, "the HUD or the canvas moved with the picture's scale");

        // A scale held by the address, and a still picture: no fidelity,
        // whatever is saved, and the picture at what they say.
        chrome.evaluate(&format!("window.ezfsScene('?{PLACE}&{DAY}&scale=0.75')"))?;
        drawn_at(&mut chrome, 0.75)?;
        assert_eq!(fidelity(&mut chrome)?, Value::Null, "a page whose address holds its scale chose a fidelity");
        chrome.evaluate(&format!("window.ezfsScene('?{PLACE}&{DAY}&still')"))?;
        drawn_at(&mut chrome, 1.0)?;
        assert_eq!(fidelity(&mut chrome)?, Value::Null, "a still page chose a fidelity");
        Ok(())
    }
}
