//! The page of a report: each way to look at a picture that changed.
//!
//! A browser test: only a browser lays the page out.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use browser::Chrome;
use serde_json::{Value, json};

const SIZE: (u32, u32) = (320, 180);

/// A picture with a white square where `at` says.
fn picture(path: &Path, at: (usize, usize)) {
    let pixels: Vec<u8> = (0..(SIZE.0 * SIZE.1) as usize)
        .flat_map(|n| {
            let (x, y) = (n % SIZE.0 as usize, n / SIZE.0 as usize);
            if (at.0..at.0 + 40).contains(&x) && (at.1..at.1 + 40).contains(&y) { [255; 3] } else { [40, 90, (y as u8).wrapping_add(60)] }
        })
        .collect();
    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), SIZE.0, SIZE.1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
}

/// The page of a report on two pictures that changed.
fn page() -> PathBuf {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").unwrap());
    let file = |name: &str| dir.join(name);
    picture(&file("before.png"), (40, 40));
    picture(&file("after.png"), (200, 100));
    let mut reporter = Command::new(std::env::var("REPORTER").unwrap());
    for name in ["a.png", "b.png"] {
        reporter.arg("--before").arg(format!("{name}={}", file("before.png").display()));
        reporter.arg("--after").arg(format!("{name}={}", file("after.png").display()));
    }
    assert!(reporter.arg("--out").arg(file("report.json")).status().unwrap().success());
    let report: Value = serde_json::from_slice(&std::fs::read(file("report.json")).unwrap()).unwrap();
    std::fs::write(file("page.html"), report["pages"][0].as_str().unwrap()).unwrap();
    file("page.html")
}

/// Selects a mode of the first picture, as a click on its name does.
fn select(c: &mut Chrome, mode: &str) -> io::Result<()> {
    c.evaluate(&format!("document.querySelector('[value={mode}]').parentNode.click()"))?;
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&dir).join(format!("{mode}.png")), c.screenshot()?)?;
    }
    Ok(())
}

#[test]
fn a_changed_picture_has_modes() -> io::Result<()> {
    let mut c = Chrome::launch(1000, 700)?;
    c.open(&format!("file://{}", page().display()))?;
    let limit = c.patience();
    c.wait_for("document.images.length === 4 && [...document.images].every(i => i.complete && i.naturalWidth)", limit)?;
    c.evaluate(
        "window.box = (n, of) => { const r = document.querySelectorAll('.diff')[n].querySelector(of).getBoundingClientRect(); return [r.left, r.top, r.width].map(Math.round) }",
    )?;

    // Slider: the pictures over each other, cut where the line is.
    select(&mut c, "slider")?;
    assert_eq!(c.evaluate("box(0, '.before img')")?, c.evaluate("box(0, '.after img')")?);
    c.evaluate("{ const line = document.querySelector('.line'); line.value = 25; line.dispatchEvent(new Event('input')) }")?;
    assert_eq!(c.evaluate("getComputedStyle(document.querySelector('.after')).clipPath")?, "inset(0px 0px 0px 25%)");

    // Side by side: at one height, one after the other, none cut.
    select(&mut c, "side")?;
    let [before, after] = [c.evaluate("box(0, '.before img')")?, c.evaluate("box(0, '.after img')")?];
    assert_eq!((&before[1], &before[2]), (&after[1], &after[2]));
    assert!(after[0].as_i64() >= Some(before[0].as_i64().unwrap() + before[2].as_i64().unwrap()), "{before} {after}");
    assert_eq!(c.evaluate("getComputedStyle(document.querySelector('.after')).clipPath")?, "none");
    assert_eq!(c.evaluate("getComputedStyle(document.querySelector('.line')).display")?, "none");
    // The page does not scroll sideways for it.
    assert_eq!(c.evaluate("document.documentElement.scrollWidth <= innerWidth")?, json!(true));

    // Highlight: blue where the white square was, orange where it is now,
    // and nothing else marked.
    select(&mut c, "highlight")?;
    c.wait_for("document.querySelector('canvas').dataset.drawn === ''", limit)?;
    c.evaluate("window.pixels = document.querySelector('canvas').getContext('2d').getImageData(0, 0, 320, 180).data")?;
    let marked = |c: &mut Chrome, what: &str, (x, y): (u32, u32)| {
        c.evaluate(&format!(
            "{{ const at = Array.from({{length: 320 * 180}}, (_, n) => n).filter(n => {{ const [r, g, b] = pixels.subarray(4 * n); return {what} }}); \
             [at.length, at.every(n => n % 320 >= {x} && n % 320 < {x} + 40 && Math.floor(n / 320) >= {y} && Math.floor(n / 320) < {y} + 40)] }}"
        ))
    };
    assert_eq!(marked(&mut c, "b > r + 50", (40, 40))?, json!([1600, true]));
    assert_eq!(marked(&mut c, "r > b + 50", (200, 100))?, json!([1600, true]));
    assert_eq!(c.evaluate("pixels.filter((_, i) => i % 4 === 0 && (pixels[i] !== pixels[i + 1] || pixels[i] !== pixels[i + 2])).length")?, 3200);
    assert_eq!(c.evaluate("getComputedStyle(document.querySelector('figure')).display")?, "none");

    // Blink: at one place, and at each time one of the two.
    select(&mut c, "blink")?;
    assert_eq!(c.evaluate("box(0, '.before img')")?, c.evaluate("box(0, '.after img')")?);
    let shown = |c: &mut Chrome, ms: u32| {
        c.evaluate(&format!(
            "{{ const all = document.querySelector('.pair').getAnimations({{subtree: true}}); all.forEach(a => {{ a.pause(); a.currentTime = {ms} }}); \
             ['.before', '.after'].filter(f => getComputedStyle(document.querySelector(f)).visibility === 'visible').join() }}"
        ))
    };
    assert_eq!([shown(&mut c, 100)?, shown(&mut c, 700)?, shown(&mut c, 1300)?], [".before", ".after", ".before"]);

    // Each picture has a mode of its own.
    assert_eq!(c.evaluate("document.querySelectorAll('.diff')[1].elements.mode.value")?, "slider");
    Ok(())
}
