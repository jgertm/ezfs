//! Pictures of the touch controls on the viewports real phones and
//! tablets give the page, for designing the touch layout: flying at rest,
//! with thumbs on the stick and the throttle, with the Aircraft Actions
//! list open, and in the pause menu; over a bright scene (into the
//! winter sun over the bay, its glitter under the controls), the
//! runway at Palo Alto by day, and the Bay Area at night. Beside each
//! picture, where every control is and how its label is set (`.json`),
//! and once a viewport and scene the picture alone, without the
//! controls or the instruments (`-under.png`), to measure the labels' contrast against what is
//! behind them.
//!
//! The viewports, in CSS pixels, and their safe areas: `DEVICES`, each
//! with where its numbers come from. Nothing is built from the pictures
//! and nothing is checked of them beyond each mode opening: the test is
//! `manual`. Four cases, a family of devices each, each in a Chrome of
//! its own, side by side; each loads the page once and sets every scene
//! in it (`window.ezfsScene`). The pictures are in each case's outputs,
//! a directory to a device
//! (`bazel-testlogs/app/touch_pictures_test/shard_*_of_4/test.outputs/`).

mod page;

use std::io;
use std::path::PathBuf;

use browser::Chrome;
use serde_json::{Value, json};

/// A viewport: CSS pixels, device pixels to a CSS pixel, the safe area
/// (left, top, right, bottom) and where the numbers come from.
#[derive(Clone, Copy)]
struct Device {
    name: &'static str,
    width: u32,
    height: u32,
    scale: f64,
    insets: (u32, u32, u32, u32),
    source: &'static str,
}

const fn d(name: &'static str, width: u32, height: u32, scale: f64, insets: (u32, u32, u32, u32), source: &'static str) -> Device {
    Device { name, width, height, scale, insets, source }
}

// Points and safe areas of iPhones: Apple's "Tech Specs" (pixels and
// scale) and useyourloaf.com's "iPhone 15 Screen Sizes" and "iPhone 16
// Screen Sizes" (safe-area insets: 47 or 59 or 62 at the top in
// portrait, 34 at the bottom; landscape the same at each side, 21 at the
// bottom). Safari's bars take 110 points of an iPhone's height in
// landscape and 145 in portrait, measured on the user's iPhone (844 by
// 280 and 390 by 699 of 844 by 390, 2026-12-05); the same bars are
// taken off the others. Device pixels at 2, not 3, for the size of the
// pictures: the layout is in CSS pixels and does not change.
const IOS: &[Device] = &[
    d("iphone-se-safari", 667, 325, 2.0, (0, 0, 0, 0), "iPhone SE (3rd gen.) 375x667 pt; Safari's bar as input::touch's reach test"),
    d("iphone-se-home", 667, 375, 2.0, (0, 0, 0, 0), "iPhone SE from the home screen: the whole screen, no insets"),
    d("iphone-se-portrait-safari", 375, 553, 2.0, (0, 20, 0, 0), "iPhone SE upright in Safari, as input::touch's reach test"),
    d("iphone-14-safari", 844, 280, 2.0, (47, 0, 47, 0), "measured on the user's iPhone, toolbar shown"),
    d("iphone-14-home", 844, 390, 2.0, (47, 0, 47, 21), "390x844 pt, insets 47 a side and 21 below in landscape"),
    d("iphone-14-portrait-safari", 390, 699, 2.0, (0, 47, 0, 0), "measured on the user's iPhone, upright, toolbar shown"),
    d("iphone-14-portrait-home", 390, 844, 2.0, (0, 47, 0, 34), "upright from the home screen"),
    d("iphone-17-safari", 874, 292, 2.0, (62, 0, 62, 0), "402x874 pt, Dynamic Island inset 62; Safari's 110 pt"),
    d("iphone-17-home", 874, 402, 2.0, (62, 0, 62, 21), "from the home screen"),
    d("iphone-17-portrait-safari", 402, 729, 2.0, (0, 62, 0, 0), "upright, Safari's 145 pt"),
    d("iphone-pro-max-safari", 956, 330, 2.0, (62, 0, 62, 0), "16/17 Pro Max 440x956 pt; Safari's 110 pt"),
    d("iphone-pro-max-home", 956, 440, 2.0, (62, 0, 62, 21), "from the home screen"),
    d("iphone-pro-max-portrait-safari", 440, 811, 2.0, (0, 62, 0, 0), "upright, Safari's 145 pt"),
];

// Android: dp from each phone's pixels over its density (samsung.com,
// store.google.com specifications; Android's default densities). Chrome
// with its bars: the status bar's 24 dp and the toolbar's 56 dp off the
// height in landscape and portrait, gesture navigation's 0 to 16 dp below
// (developer.android.com, "Window insets"; Chrome's toolbar height,
// chromium's toolbar_height_no_shadow). Full screen: the whole screen, the
// camera's cut-out an inset at one side.
const ANDROID: &[Device] = &[
    d("galaxy-s24-chrome", 780, 280, 2.0, (0, 0, 0, 0), "Galaxy S24 1080x2340 px at 3: 360x780 dp, less 80 dp of bars"),
    d("galaxy-s24-full", 780, 360, 2.0, (26, 0, 0, 0), "Galaxy S24 full screen, the cut-out at the left"),
    d("galaxy-s24-portrait-chrome", 360, 684, 2.0, (0, 0, 0, 16), "upright: 780 less 80 dp of bars and 16 of gesture bar"),
    d("galaxy-s24-ultra-chrome", 832, 304, 2.0, (0, 0, 0, 0), "Galaxy S24 Ultra 1440x3120 px at 3.75: 384x832 dp, less 80"),
    d("galaxy-s24-ultra-full", 832, 384, 2.0, (28, 0, 0, 0), "full screen"),
    d("fold-inner-chrome", 823, 627, 2.0, (0, 0, 0, 0), "Galaxy Z Fold 6 inner 2160x1856 px (gsmarena), at an assumed 2.625: 823x707 dp, less 80"),
    d("fold-inner-portrait-chrome", 707, 743, 2.0, (0, 0, 0, 0), "the same upright"),
    d("fold-inner-full", 823, 707, 2.0, (0, 0, 0, 0), "full screen"),
];

// iPads: points from Apple's "Tech Specs" (iPad mini (A17 Pro) 744x1133,
// iPad Pro 11-inch (M4) 834x1210, 13-inch 1032x1376); the home indicator's
// 20 below. Safari's status bar and its compact tab bar take 74 points;
// Split View halves the width, less the 10-point divider, and a third is
// 375 wide (Apple, "Multitasking on iPad"). FULL is Safari's own full
// screen on an iPad: the whole screen.
const IPAD: &[Device] = &[
    d("ipad-mini-safari", 1133, 670, 2.0, (0, 0, 0, 20), "iPad mini 744x1133 pt, less Safari's 74"),
    d("ipad-mini-full", 1133, 744, 2.0, (0, 0, 0, 20), "full screen"),
    d("ipad-mini-portrait-safari", 744, 1059, 2.0, (0, 0, 0, 20), "upright"),
    d("ipad-11-safari", 1210, 760, 2.0, (0, 0, 0, 20), "iPad Pro 11-inch 834x1210 pt, less Safari's 74"),
    d("ipad-11-full", 1210, 834, 2.0, (0, 0, 0, 20), "full screen"),
    d("ipad-11-portrait-safari", 834, 1136, 2.0, (0, 0, 0, 20), "upright"),
    d("ipad-11-split-half", 600, 760, 2.0, (0, 0, 0, 20), "Safari in half a Split View, landscape"),
    d("ipad-11-split-third", 375, 760, 2.0, (0, 0, 0, 20), "Safari in a third of a Split View"),
    d("ipad-13-safari", 1376, 958, 2.0, (0, 0, 0, 20), "iPad Pro 13-inch 1032x1376 pt, less Safari's 74"),
    d("ipad-13-full", 1376, 1032, 2.0, (0, 0, 0, 20), "full screen"),
    d("ipad-13-portrait-safari", 1032, 1302, 2.0, (0, 0, 0, 20), "upright"),
];

// The rest: an Android tablet and the Steam Deck's touch screen.
const OTHER: &[Device] = &[
    d("galaxy-tab-s9-chrome", 1280, 672, 2.0, (0, 0, 0, 48), "Galaxy Tab S9 2560x1600 px at 2: 1280x800 dp, less 80 of bars, 48 of the taskbar"),
    d("galaxy-tab-s9-full", 1280, 800, 2.0, (0, 0, 0, 0), "full screen"),
    d("galaxy-tab-s9-portrait-chrome", 800, 1200, 2.0, (0, 0, 0, 48), "upright"),
    d("steam-deck", 1280, 800, 1.0, (0, 0, 0, 0), "Steam Deck LCD and OLED 1280x800 px at 1 (valvesoftware.com specs), the browser full screen"),
];

/// The scenes behind the controls: (name, query). Bright: into the
/// winter sun over the Dumbarton Bridge, the glitter on the water under
/// the controls (the gallery's `dumbarton-winter-noon`). Mid: the runway
/// at Palo Alto by day from the chase camera, where every flight
/// starts. Dark: the Bay Area at midnight after a new moon
/// (`bay-area-night`).
fn scenes() -> [(&'static str, String); 3] {
    let common = format!("still&stepped&{}", page::SCALE);
    [
        ("bright", format!("{common}&camera=cockpit&lat=37.515&lon=-122.1185&agl=150&heading=180&pitch=-10&date=2026-12-21&time=20:10")),
        ("mid", format!("{common}&camera=chase&airport=KPAO&agl=120&speed=50&{}", page::DAY)),
        ("dark", format!("{common}&camera=cockpit&lat=37.3&lon=-121.88&agl=6000&heading=320&pitch=-12&{}", page::NIGHT)),
    ]
}

fn emulate(chrome: &mut Chrome, device: Device) -> io::Result<()> {
    let landscape = device.width > device.height;
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": device.width, "height": device.height, "deviceScaleFactor": device.scale, "mobile": true,
            "screenWidth": device.width, "screenHeight": device.height,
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

/// Waits for the page to have the size emulated: a blank page before
/// the first load does not take it.
fn sized(chrome: &mut Chrome, device: Device) -> io::Result<()> {
    chrome.wait_for(&format!("innerWidth === {} && innerHeight === {}", device.width, device.height), chrome.patience())?;
    Ok(())
}

/// Every control shown, where it is and how its label is set; the
/// touch state (its millimetre, mode, and what is drawn where).
const STATE: &str = "(() => ({
    touch: JSON.parse(document.body.dataset.touch ?? 'null'),
    menu: document.body.dataset.menu ?? null,
    controls: [...document.querySelectorAll('#touch .tc, #touch .tpad, #touch .tknob')]
      .filter(e => !e.hidden && getComputedStyle(e).display !== 'none' && !e.hasAttribute('data-unplaced'))
      .map(e => { const r = e.getBoundingClientRect(), s = getComputedStyle(e), l = e.querySelector('span');
        const ls = l ? getComputedStyle(l) : s;
        return {side: e.dataset.side ?? null, control: e.dataset.control ?? e.className, label: (l ?? e).textContent.trim(),
          classes: e.className, rect: [r.left, r.top, r.right, r.bottom], opacity: Number(s.opacity),
          border: s.borderTopColor, background: s.backgroundColor, color: ls.color,
          font_px: parseFloat(ls.fontSize), font: ls.fontFamily}; }),
  }))()";

struct Shots {
    dir: PathBuf,
}

impl Shots {
    fn take(&self, chrome: &mut Chrome, device: Device, name: &str) -> io::Result<()> {
        let dir = self.dir.join(device.name);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(format!("{name}.png")), chrome.screenshot()?)?;
        let mut state = chrome.evaluate(STATE)?;
        state["device"] = json!({"name": device.name, "width": device.width, "height": device.height,
            "scale": device.scale, "insets": [device.insets.0, device.insets.1, device.insets.2, device.insets.3], "source": device.source});
        std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(&state)?)?;
        Ok(())
    }
}

fn centre(chrome: &mut Chrome, selector: &str) -> io::Result<(f64, f64)> {
    let r = chrome.evaluate(&format!(
        "(() => {{ const e = document.querySelector({selector:?}); if (!e || e.hidden) return null; \
         const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }})()"
    ))?;
    match (r[0].as_f64(), r[1].as_f64()) {
        (Some(x), Some(y)) => Ok((x, y)),
        _ => Err(io::Error::other(format!("{selector} is not shown"))),
    }
}

fn control(chrome: &mut Chrome, side: &str, name: &str) -> io::Result<(f64, f64)> {
    centre(chrome, &format!("#touch .tc[data-side={side}][data-control={name}]"))
}

fn touches(chrome: &mut Chrome, kind: &str, points: &[(u32, (f64, f64))]) -> io::Result<()> {
    let points: Vec<Value> = points.iter().map(|&(id, (x, y))| json!({"id": id, "x": x, "y": y})).collect();
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": kind, "touchPoints": points}))?;
    Ok(())
}

fn tap(chrome: &mut Chrome, at: (f64, f64)) -> io::Result<()> {
    touches(chrome, "touchStart", &[(3, at)])?;
    touches(chrome, "touchEnd", &[])?;
    page::frames(chrome, 3)
}

fn mode(chrome: &mut Chrome, wanted: &str) -> io::Result<()> {
    chrome.wait_for(&format!("JSON.parse(document.body.dataset.touch ?? '{{}}').mode === {wanted:?}"), chrome.patience())?;
    page::present_ui(chrome)
}

/// One device: each scene, and in it each mode.
fn device(chrome: &mut Chrome, shots: &Shots, device: Device) -> io::Result<()> {
    emulate(chrome, device)?;
    sized(chrome, device)?;
    let (left, right) = ("left", "right");
    for (scene, query) in scenes() {
        // What is behind the controls, for the contrast of their labels
        // and to draw other layouts over: the picture alone (`bare`, no
        // instruments), the controls hidden.
        chrome.evaluate("document.getElementById('touch').style.visibility = 'hidden'")?;
        chrome.evaluate(&format!("ezfsScene({:?})", format!("{query}&bare")))?;
        chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
        page::present_ui(chrome)?;
        shots.take(chrome, device, &format!("{scene}-under"))?;
        chrome.evaluate("document.getElementById('touch').style.visibility = ''")?;
        chrome.evaluate(&format!("ezfsScene({query:?})"))?;
        chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
        page::present_ui(chrome)?;
        page::frames(chrome, 40)?;
        shots.take(chrome, device, &format!("{scene}-rest"))?;
        // A thumb on the stick, pushed up and right, and one on the
        // other side's throttle, dragged up: the controls lit.
        let mm = chrome.evaluate("JSON.parse(document.body.dataset.touch).mm")?.as_f64().unwrap_or(6.3);
        let stick = centre(chrome, &format!("#touch .tpad[data-side={left}]"))?;
        let strip = control(chrome, right, "throttle")?;
        touches(chrome, "touchStart", &[(1, stick)])?;
        touches(chrome, "touchMove", &[(1, (stick.0 + 4.0 * mm, stick.1 - 5.0 * mm))])?;
        touches(chrome, "touchStart", &[(1, (stick.0 + 4.0 * mm, stick.1 - 5.0 * mm)), (2, strip)])?;
        touches(chrome, "touchMove", &[(1, (stick.0 + 4.0 * mm, stick.1 - 5.0 * mm)), (2, (strip.0, strip.1 - 8.0 * mm))])?;
        page::frames(chrome, 10)?;
        shots.take(chrome, device, &format!("{scene}-thumbs"))?;
        touches(chrome, "touchEnd", &[])?;
        page::frames(chrome, 40)?;
        // The Aircraft Actions list.
        let act = control(chrome, right, "actions")?;
        tap(chrome, act)?;
        mode(chrome, "actions")?;
        shots.take(chrome, device, &format!("{scene}-actions"))?;
        let act = control(chrome, right, "actions")?;
        tap(chrome, act)?;
        mode(chrome, "flight")?;
        // The pause menu.
        let pause = control(chrome, left, "pause")?;
        tap(chrome, pause)?;
        chrome.wait_for("document.body.dataset.menu === 'Paused'", chrome.patience())?;
        mode(chrome, "menu")?;
        shots.take(chrome, device, &format!("{scene}-menu"))?;
        let pause = control(chrome, left, "pause")?;
        tap(chrome, pause)?;
        chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;
        mode(chrome, "flight")?;
    }
    Ok(())
}

/// The page loaded once on the first device, the controls brought up by
/// a touch on the sky, then every device of the family in it.
fn family(devices: &[Device]) -> io::Result<()> {
    let first = devices[0];
    let (_, query) = &scenes()[1];
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(std::path::Path::new(&server), &[])?;
    let mut chrome = Chrome::launch(first.width, first.height, browser::Renderer::of_test()?)?;
    let chrome = &mut chrome;
    emulate(chrome, first)?;
    chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    page::fixed(query);
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    sized(chrome, first)?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    tap(chrome, (first.width as f64 / 2.0, first.height as f64 / 3.0))?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    let shots = Shots { dir: std::env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir) };
    for &d in devices {
        device(chrome, &shots, d).map_err(|e| io::Error::other(format!("{}: {e}", d.name)))?;
    }
    Ok(())
}

#[test]
fn ios() -> io::Result<()> {
    family(IOS)
}

#[test]
fn android() -> io::Result<()> {
    family(ANDROID)
}

#[test]
fn ipad() -> io::Result<()> {
    family(IPAD)
}

#[test]
fn other() -> io::Result<()> {
    family(OTHER)
}
