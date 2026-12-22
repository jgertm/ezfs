//! The page of a report: each way to look at a picture or a model that
//! changed, and to hear a sound that did.
//!
//! A browser test: only a browser lays the page out and plays it.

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

/// The page of a report on files that changed: name, before, after.
fn page(name: &str, files: &[(&str, &Path, &Path)]) -> PathBuf {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").unwrap()).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str| dir.join(name);
    let mut reporter = Command::new(std::env::var("REPORTER").unwrap());
    for (name, before, after) in files {
        reporter.arg("--before").arg(format!("{name}={}", before.display()));
        reporter.arg("--after").arg(format!("{name}={}", after.display()));
    }
    assert!(reporter.arg("--out").arg(file("report.json")).status().unwrap().success());
    let report: Value = serde_json::from_slice(&std::fs::read(file("report.json")).unwrap()).unwrap();
    std::fs::write(file("page.html"), report["pages"][0].as_str().unwrap()).unwrap();
    file("page.html")
}

/// Two pictures that changed.
fn pictures() -> PathBuf {
    let [before, after] = ["before.png", "after.png"].map(|name| PathBuf::from(std::env::var("TEST_TMPDIR").unwrap()).join(name));
    picture(&before, (40, 40));
    picture(&after, (200, 100));
    page("pictures", &[("a.png", &before, &after), ("b.png", &before, &after)])
}

/// Selects a mode of the first picture or model, as a click on its name does.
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
    c.open(&format!("file://{}", pictures().display()))?;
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

/// Two aircraft stand for a model that changed very much.
#[test]
fn a_changed_model_keeps_its_view() -> io::Result<()> {
    let [before, after] = ["BEFORE", "AFTER"].map(|name| PathBuf::from(std::env::var(name).unwrap()));
    let mut c = Chrome::launch(1000, 700)?;
    c.open(&format!("file://{}", page("models", &[("a.glb", &before, &after)]).display()))?;
    let limit = c.patience();
    let shows = |c: &mut Chrome, what: &str| c.wait_for(&format!("document.querySelector('.models')?.dataset.shown === '{what}'"), limit);
    shows(&mut c, "0,1")?;
    c.evaluate("window.camera = () => document.querySelector('.models').dataset.camera")?;
    // The colours of the two halves, which show two aircraft.
    c.evaluate(
        "window.halves = async () => { \
             const from = document.querySelector('canvas'); from.dispatchEvent(new WheelEvent('wheel', {deltaY: 0, cancelable: true})); \
             document.querySelector('.models').dispatchEvent(new Event('change')); \
             const to = new OffscreenCanvas(from.width, from.height).getContext('2d'); to.drawImage(from, 0, 0); \
             const half = x => [...to.getImageData(x, 0, from.width / 2, from.height).data]; \
             const [a, b] = [half(0), half(from.width / 2)]; \
             return [new Set(a).size > 50, new Set(b).size > 50, a.some((v, i) => v !== b[i])] }",
    )?;
    assert_eq!(c.evaluate("halves()")?, json!([true, true, true]));
    select(&mut c, "side")?;

    // Turn and zoom as a hand does. Both follow.
    let start = c.evaluate("camera()")?;
    for (kind, x) in [("mousePressed", 300), ("mouseMoved", 380), ("mouseReleased", 380)] {
        c.devtools("Input.dispatchMouseEvent", json!({"type": kind, "x": x, "y": 300, "button": "left", "buttons": 1, "clickCount": 1}))?;
    }
    c.devtools("Input.dispatchMouseEvent", json!({"type": "mouseWheel", "x": 300, "y": 300, "deltaX": 0, "deltaY": -200}))?;
    c.wait_for(&format!("camera() !== {start}"), limit)?;
    c.evaluate("new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))")?;
    let turned = c.evaluate("camera()")?;

    // Blink: the two in turn, from where the reader left the camera.
    select(&mut c, "blink")?;
    for what in ["1", "0", "1"] {
        shows(&mut c, what)?;
        assert_eq!(c.evaluate("camera()")?, turned);
        assert_eq!(c.evaluate("[...document.querySelectorAll('figcaption')].filter(n => !n.hidden).map(n => n.textContent).join()")?, ["main", "This change"][what.parse::<usize>().unwrap()]);
    }
    Ok(())
}

/// An aircraft's sound of one case: a tone, at a level, dB(A).
fn sound(name: &str, dba: f64) -> PathBuf {
    const RATE: u32 = 16_000;
    let clip = page::Clip::new(RATE, &(0..5 * RATE).map(|i| 0.1 * (i as f32 * 0.2).sin()).collect::<Vec<_>>());
    let look = json!({"spectrogram": "", "seconds": 5.0, "bands": vec![0.0; page::BANDS]});
    let case = json!({"power": "idle", "place": "chase", "rpm": 500.0, "dba": dba, "clip": clip, "look": look, "recorded": null, "round": null});
    let path = PathBuf::from(std::env::var("TEST_TMPDIR").unwrap()).join(name);
    std::fs::write(&path, json!({"cases": [case]}).to_string()).unwrap();
    path
}

#[test]
fn a_changed_sound_plays_in_turn_with_main() -> io::Result<()> {
    let (before, after) = (sound("before.sound.json", 80.0), sound("after.sound.json", 86.0));
    let mut c = Chrome::launch(1000, 700)?;
    c.open(&format!("file://{}", page("sounds", &[("a.sound.json", &before, &after)]).display()))?;
    let limit = c.patience();
    c.wait_for("document.readyState === 'complete'", limit)?;

    // Two seconds each at the page's own rate. Each goes on where it was.
    assert_eq!(
        c.evaluate(
            "{ const ramp = (from) => Float32Array.from({length: 5000}, (_, i) => from + i); \
               const [out, turn] = switched(ramp(0), ramp(10000), 1000); \
               [out.length, turn, ...[1000, 3000, 5000, 7000].map(i => out[i])] }"
        )?,
        json!([8000, 2000, 1000, 11000, 3000, 13000])
    );

    // A click plays them, and the page says which is heard. Another stops it.
    let at = c.evaluate("{ const r = document.querySelector('.sound button').getBoundingClientRect(); [r.left + r.width / 2, r.top + r.height / 2] }")?;
    let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
    let told = |what: &str| format!("document.querySelector('output').textContent === '{what}'");
    c.click(x, y)?;
    for what in ["main", "This change", "main"] {
        c.wait_for(&told(what), limit)?;
    }
    c.click(x, y)?;
    assert_eq!(c.evaluate(&told(""))?, json!(true));
    Ok(())
}
