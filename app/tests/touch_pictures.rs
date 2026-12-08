//! Pictures of the touch controls on the viewports real phones and
//! tablets give the page, for designing the touch layout: flying, both
//! thumbs down, with the Aircraft Actions list open and in the pause menu, by day and by
//! night on the runway at Palo Alto; and the same picture alone (`bare`:
//! no controls, no instruments), to draw other layouts over and to
//! measure the labels' contrast against. Beside each picture, where every
//! control is and how its label is set (`.json`).
//!
//! The viewports, in CSS pixels, and their safe areas: `DEVICES`, each
//! with where its numbers come from, each with Safari's toolbar shown and
//! hidden. Nothing is built from the pictures and nothing is checked of
//! them beyond each mode opening: the test is `manual`.
//!
//! Fast by the house rules: four cases (day, night, and each bare), each
//! a page loaded once and its first complete picture waited for once; then every
//! viewport is set in that page. The flight is held (`stepped`) but drawn
//! each frame, so a new size is drawn at once, without setting the scene
//! again and without waiting for anything to settle. The pictures are in
//! each case's outputs, a directory to a viewport
//! (`bazel-testlogs/app/touch_pictures_test/shard_*_of_4/test.outputs/`).

mod page;

use std::io;
use std::path::PathBuf;

use browser::Chrome;
use serde_json::json;

/// A viewport: CSS pixels, the safe area (left, top, right, bottom),
/// the whole screen's CSS pixels and its device pixels to a CSS pixel,
/// and where the numbers come from.
#[derive(Clone, Copy)]
struct Device {
    name: &'static str,
    width: u32,
    height: u32,
    insets: (u32, u32, u32, u32),
    screen: (u32, u32, f64),
    source: &'static str,
}

const fn d(name: &'static str, width: u32, height: u32, insets: (u32, u32, u32, u32), screen: (u32, u32, f64), source: &'static str) -> Device {
    Device { name, width, height, insets, screen, source }
}

const SE: (u32, u32, f64) = (667, 375, 2.0);
const IPHONE_14: (u32, u32, f64) = (844, 390, 3.0);
const IPHONE_15_PRO_MAX: (u32, u32, f64) = (932, 430, 3.0);
const IPAD_PRO_11: (u32, u32, f64) = (1210, 834, 2.0);

/// Points and safe areas: Apple's "Tech Specs" (pixels and scale) and
/// useyourloaf.com's "iPhone 15 Screen Sizes" (insets: 47 or 59 at the
/// top upright, 34 below; in landscape the same at each side, 21 below).
/// Safari's bars take 110 points of an iPhone's height in landscape and
/// 145 upright, measured on the user's iPhone (844 by 280 and 390 by 699,
/// 2026-12-05); the same are taken off the others. An iPad's status bar
/// and Safari's compact tab bar take 74 points.
const DEVICES: &[Device] = &[
    d("se", 667, 375, (0, 0, 0, 0), SE, "iPhone SE 375x667 pt, from the home screen"),
    d("se-safari", 667, 325, (0, 0, 0, 0), SE, "iPhone SE in Safari, the toolbar shown (input::touch's reach test)"),
    d("844", 844, 390, (47, 0, 47, 21), IPHONE_14, "iPhone 14 390x844 pt from the home screen, notch insets 47, home indicator 21"),
    d("844-safari", 844, 280, (47, 0, 47, 0), IPHONE_14, "iPhone 14 in Safari, the toolbar shown: measured on the user's iPhone"),
    d("932", 932, 430, (59, 0, 59, 21), IPHONE_15_PRO_MAX, "iPhone 15 Pro Max 430x932 pt from the home screen, Dynamic Island insets 59"),
    d("932-safari", 932, 320, (59, 0, 59, 0), IPHONE_15_PRO_MAX, "iPhone 15 Pro Max in Safari, the toolbar shown"),
    d("upright", 390, 844, (0, 47, 0, 34), IPHONE_14, "iPhone 14 upright from the home screen"),
    d("upright-safari", 390, 699, (0, 47, 0, 0), IPHONE_14, "iPhone 14 upright in Safari: measured on the user's iPhone"),
    d("tablet", 1210, 834, (0, 0, 0, 20), IPAD_PRO_11, "iPad Pro 11-inch 834x1210 pt, full screen, home indicator 20"),
    d("tablet-safari", 1210, 760, (0, 0, 0, 20), IPAD_PRO_11, "iPad Pro 11-inch in Safari, its bars shown"),
];

/// On the runway at Palo Alto, where every flight starts, from the chase
/// camera; by day or by night.
fn scene(when: &str, bare: bool) -> String {
    format!("stepped&{}&camera=chase&airport=KPAO&agl=120&speed=50&{when}{}", page::SCALE, if bare { "&bare" } else { "" })
}

fn emulate(chrome: &mut Chrome, device: Device) -> io::Result<()> {
    let landscape = device.width > device.height;
    let (long, short) = (device.screen.0, device.screen.1);
    let screen = if landscape { (long, short) } else { (short, long) };
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": device.width, "height": device.height, "deviceScaleFactor": device.screen.2, "mobile": true,
            "screenWidth": screen.0, "screenHeight": screen.1,
            "screenOrientation": if landscape {
                json!({"type": "landscapePrimary", "angle": 90})
            } else {
                json!({"type": "portraitPrimary", "angle": 0})
            },
        }),
    )?;
    let (l, t, r, b) = device.insets;
    chrome.devtools("Emulation.setSafeAreaInsetsOverride", json!({"insets": {"left": l, "top": t, "right": r, "bottom": b}}))?;
    Ok(())
}

/// Waits for the page to have the size emulated (a blank page before
/// the first load does not take it), and for a frame drawn at it.
fn sized(chrome: &mut Chrome, device: Device) -> io::Result<()> {
    chrome.wait_for(&format!("innerWidth === {} && innerHeight === {}", device.width, device.height), chrome.patience())?;
    page::present_ui(chrome)
}

/// Every control shown, where it is and how its label is set; the touch
/// state (its millimetre, mode, and what is drawn where).
const STATE: &str = "(() => ({
    touch: JSON.parse(document.body.dataset.touch ?? 'null'),
    menu: document.body.dataset.menu ?? null,
    controls: [...document.querySelectorAll('#touch .tc, #touch .tpad, #touch .tknob')]
      .filter(e => !e.hidden && getComputedStyle(e).display !== 'none' && !e.hasAttribute('data-unplaced'))
      .map(e => { const r = e.getBoundingClientRect(), s = getComputedStyle(e), l = e.querySelector('span');
        const ls = l ? getComputedStyle(l) : s;
        return {side: e.dataset.side ?? null, control: e.dataset.control ?? e.className, label: (l ?? e).textContent.trim(),
          classes: e.className, rect: [r.left, r.top, r.right, r.bottom], opacity: Number(s.opacity),
          border: s.borderTopColor, color: ls.color, font_px: parseFloat(ls.fontSize)}; }),
  }))()";

fn take(chrome: &mut Chrome, device: Device, name: &str) -> io::Result<()> {
    let dir = std::env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(device.name);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(format!("{name}.png")), chrome.screenshot()?)?;
    let mut state = chrome.evaluate(STATE)?;
    state["device"] = json!({"name": device.name, "width": device.width, "height": device.height,
        "insets": [device.insets.0, device.insets.1, device.insets.2, device.insets.3], "source": device.source});
    std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(&state)?)?;
    Ok(())
}

fn tap_control(chrome: &mut Chrome, side: &str, name: &str) -> io::Result<()> {
    let selector = format!("#touch .tc[data-side={side}][data-control={name}]");
    chrome.wait_for(&format!("(e => e && !e.hidden)(document.querySelector({selector:?}))"), chrome.patience())?;
    let r = chrome.evaluate(&format!("(r => [r.x + r.width / 2, r.y + r.height / 2])(document.querySelector({selector:?}).getBoundingClientRect())"))?;
    let at = (r[0].as_f64().unwrap_or(f64::NAN), r[1].as_f64().unwrap_or(f64::NAN));
    tap(chrome, at)
}

fn tap(chrome: &mut Chrome, (x, y): (f64, f64)) -> io::Result<()> {
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchStart", "touchPoints": [{"id": 3, "x": x, "y": y}]}))?;
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchEnd", "touchPoints": []}))?;
    page::frames(chrome, 2)
}

/// Both thumbs down: the stick pushed up and right, the right thumb on
/// POWER dragged up; the picture taken with them held, then let go.
fn thumbs(chrome: &mut Chrome, device: Device, prefix: &str) -> io::Result<()> {
    let centre = |chrome: &mut Chrome, selector: &str| -> io::Result<(f64, f64)> {
        let r = chrome.evaluate(&format!("(r => [r.x + r.width / 2, r.y + r.height / 2])(document.querySelector({selector:?}).getBoundingClientRect())"))?;
        Ok((r[0].as_f64().unwrap_or(f64::NAN), r[1].as_f64().unwrap_or(f64::NAN)))
    };
    let mm = chrome.evaluate("JSON.parse(document.body.dataset.touch).mm")?.as_f64().unwrap_or(6.3);
    let stick = centre(chrome, "#touch .tpad[data-side=left]")?;
    let power = centre(chrome, "#touch .tc[data-side=right][data-control=throttle]")?;
    let point = |id: u32, (x, y): (f64, f64)| json!({"id": id, "x": x, "y": y});
    let moved = (stick.0 + 5.0 * mm, stick.1 - 5.0 * mm);
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchStart", "touchPoints": [point(1, stick)]}))?;
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchMove", "touchPoints": [point(1, moved)]}))?;
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchStart", "touchPoints": [point(1, moved), point(2, power)]}))?;
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchMove", "touchPoints": [point(1, moved), point(2, (power.0, power.1 - 6.0 * mm))]}))?;
    page::present_ui(chrome)?;
    take(chrome, device, &format!("{prefix}-thumbs"))?;
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchEnd", "touchPoints": []}))?;
    page::frames(chrome, 2)
}

fn mode(chrome: &mut Chrome, wanted: &str) -> io::Result<()> {
    chrome.wait_for(&format!("JSON.parse(document.body.dataset.touch ?? '{{}}').mode === {wanted:?}"), chrome.patience())?;
    page::present_ui(chrome)
}

/// The page loaded once at the first size, its first picture waited for,
/// then every viewport set in it: flying, the list, the pause menu; or,
/// bare, the picture alone.
fn case(when: &str, prefix: &str, bare: bool) -> io::Result<()> {
    let first = DEVICES[0];
    let query = scene(when, bare);
    page::fixed(&query);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(std::path::Path::new(&server), &[])?;
    let mut chrome = Chrome::launch(first.width, first.height, browser::Renderer::of_test()?)?;
    let chrome = &mut chrome;
    emulate(chrome, first)?;
    chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    chrome.wait_for(&format!("innerWidth === {}", first.width), chrome.patience())?;
    // The first complete picture, not a settled one: a flight drawn each
    // frame meters its exposure on, and by night never settles.
    chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0", chrome.patience())?;
    if !bare {
        tap(chrome, (first.width as f64 / 2.0, first.height as f64 / 3.0))?;
        chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    }
    for &device in DEVICES {
        let at = || format!("{}", device.name);
        (|| -> io::Result<()> {
            emulate(chrome, device)?;
            sized(chrome, device)?;
            if bare {
                return take(chrome, device, &format!("{prefix}-under"));
            }
            take(chrome, device, &format!("{prefix}-rest"))?;
            thumbs(chrome, device, prefix)?;
            tap_control(chrome, "right", "actions")?;
            mode(chrome, "actions")?;
            take(chrome, device, &format!("{prefix}-actions"))?;
            tap_control(chrome, "right", "actions")?;
            mode(chrome, "flight")?;
            tap_control(chrome, "right", "pause")?;
            chrome.wait_for("document.body.dataset.menu === 'Paused'", chrome.patience())?;
            mode(chrome, "menu")?;
            take(chrome, device, &format!("{prefix}-menu"))?;
            tap_control(chrome, "right", "pause")?;
            chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;
            mode(chrome, "flight")
        })()
        .map_err(|e| io::Error::other(format!("{}: {e}", at())))?;
    }
    Ok(())
}

/// Without touch: the Steam Deck's screen at one device pixel a CSS
/// pixel, and a desktop's retina window at two, for the instruments'
/// overlay where the touch controls are not shown.
#[test]
fn desktop() -> io::Result<()> {
    let query = scene(page::DAY, false);
    page::fixed(&query);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(std::path::Path::new(&server), &[])?;
    let mut chrome = Chrome::launch(1280, 800, browser::Renderer::of_test()?)?;
    let chrome = &mut chrome;
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0", chrome.patience())?;
    for (name, width, height, scale) in [("deck", 1280, 800, 1), ("desktop-retina", 1440, 900, 2)] {
        chrome.devtools(
            "Emulation.setDeviceMetricsOverride",
            json!({"width": width, "height": height, "deviceScaleFactor": scale, "mobile": false}),
        )?;
        let device = Device { name, width, height, insets: (0, 0, 0, 0), screen: (width, height, scale as f64), source: "no touch" };
        sized(chrome, device)?;
        take(chrome, device, "day-rest")?;
    }
    Ok(())
}

/// Each view on approach and in cruise, for placing the instruments
/// where the picture matters least: chase, cockpit and the ground
/// observer, 5 km out on final for Palo Alto's 31 at 1,000 ft, and at
/// 3,000 ft up the bay. On an iPhone in Safari with the touch controls,
/// and on the Deck without; each with where the strip is drawn
/// (`.json`).
fn views(touch: bool) -> io::Result<()> {
    let device = if touch { DEVICES[3] } else { d("deck", 1280, 800, (0, 0, 0, 0), (1280, 800, 1.0), "Steam Deck, no touch") };
    let place = |camera: &str, at: &str| format!("stepped&{}&camera={camera}&{at}&{}", page::SCALE, page::DAY);
    let approach = "lat=37.4268&lon=-122.0762&agl=300&heading=318&speed=40";
    let cruise = "lat=37.5&lon=-122.12&agl=900&heading=320&speed=55";
    let first = place("chase", approach);
    page::fixed(&first);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(std::path::Path::new(&server), &[])?;
    let mut chrome = Chrome::launch(device.width, device.height, browser::Renderer::of_test()?)?;
    let chrome = &mut chrome;
    if touch {
        emulate(chrome, device)?;
        chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    }
    chrome.open(&format!("http://localhost:{}/?{first}", server.port))?;
    chrome.wait_for(&format!("innerWidth === {}", device.width), chrome.patience())?;
    chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0", chrome.patience())?;
    if touch {
        tap(chrome, (device.width as f64 / 2.0, device.height as f64 / 3.0))?;
        chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    }
    for (name, at) in [("approach", approach), ("cruise", cruise)] {
        for camera in ["chase", "cockpit", "observer"] {
            let query = place(camera, at);
            page::fixed(&query);
            chrome.evaluate(&format!("ezfsScene({query:?})"))?;
            chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0 && document.body.dataset.settled !== undefined", chrome.patience())?;
            page::present_ui(chrome)?;
            page::frames(chrome, 20)?;
            take(chrome, device, &format!("{name}-{camera}"))?;
        }
    }
    Ok(())
}

#[test]
fn views_touch() -> io::Result<()> {
    views(true)
}

#[test]
fn views_deck() -> io::Result<()> {
    views(false)
}

#[test]
fn day() -> io::Result<()> {
    case(page::DAY, "day", false)
}

#[test]
fn night() -> io::Result<()> {
    case(page::NIGHT, "night", false)
}

#[test]
fn day_bare() -> io::Result<()> {
    case(page::DAY, "day", true)
}

#[test]
fn night_bare() -> io::Result<()> {
    case(page::NIGHT, "night", true)
}
