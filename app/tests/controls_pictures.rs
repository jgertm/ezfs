//! Pictures of what a player sees of the controls today, for designing
//! the controls page: the pause menu's "Controls" screen and its
//! pages, the gamepad setup, the Aircraft Actions list and the `?pad`
//! readout, on each family of input: keyboard at a desktop's size, a
//! Steam Deck's pad and a joystick at 1280 × 800, a phone in landscape and upright, and
//! a tablet, with the touch controls shown.
//!
//! Nothing is built from the pictures and nothing is checked of them
//! beyond each screen opening: the test is `manual`. Each size is a case
//! of its own, in a Chrome of its own; each loads the page once
//! (`bazel-testlogs/app/controls_pictures_test/shard_*/test.outputs/`).

mod page;

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use browser::Chrome;
use page::{pause, present_ui, press};
use serde_json::json;

#[derive(Clone, Copy)]
struct Size {
    name: &'static str,
    width: u32,
    height: u32,
    scale: f64,
    touch: bool,
    upright: bool,
}

const DESKTOP: Size = Size { name: "desktop", width: 1440, height: 900, scale: 1.0, touch: false, upright: false };
const DECK: Size = Size { name: "deck", width: 1280, height: 800, scale: 1.0, touch: false, upright: false };
const PHONE: Size = Size { name: "phone-landscape", width: 844, height: 390, scale: 3.0, touch: true, upright: false };
const UPRIGHT: Size = Size { name: "phone-portrait", width: 390, height: 844, scale: 3.0, touch: true, upright: true };
const TABLET: Size = Size { name: "tablet", width: 1210, height: 834, scale: 2.0, touch: true, upright: false };

fn scene(extra: &str) -> String {
    format!("stepped&aircraft=c172sp&airport=KPAO&agl=150&speed=55&camera=chase&{}&{}{extra}", page::SCALE, page::DAY)
}

fn emulate(chrome: &mut Chrome, size: Size) -> io::Result<()> {
    let orientation = match (size.touch, size.upright) {
        (_, true) => json!({"type": "portraitPrimary", "angle": 0}),
        (true, false) => json!({"type": "landscapePrimary", "angle": 90}),
        _ => json!({"type": "landscapePrimary", "angle": 0}),
    };
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": size.width, "height": size.height, "deviceScaleFactor": size.scale,
            "mobile": size.touch, "screenWidth": size.width, "screenHeight": size.height,
            "screenOrientation": orientation,
        }),
    )?;
    if size.touch {
        chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    }
    Ok(())
}

struct Shots {
    dir: PathBuf,
    count: usize,
}

impl Shots {
    fn new(name: &str) -> io::Result<Shots> {
        let dir = std::env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let dir = dir.join(name);
        std::fs::create_dir_all(&dir)?;
        Ok(Shots { dir, count: 0 })
    }

    fn take(&mut self, chrome: &mut Chrome, name: &str) -> io::Result<()> {
        present_ui(chrome)?;
        self.count += 1;
        let file = format!("{:03}-{name}", self.count);
        std::fs::write(self.dir.join(format!("{file}.png")), chrome.screenshot()?)?;
        let state = chrome.evaluate(
            "({menu: document.body.dataset.menu ?? null, pause: JSON.parse(document.body.dataset.pause ?? 'null'), \
              touch: JSON.parse(document.body.dataset.touch ?? 'null')})",
        )?;
        std::fs::write(self.dir.join(format!("{file}.json")), serde_json::to_string_pretty(&state)?)?;
        Ok(())
    }
}

fn wait_menu(chrome: &mut Chrome, title: &str) -> io::Result<()> {
    chrome.wait_for(&format!("document.body.dataset.menu === {title:?}"), chrome.patience()).map(|_| ())
}

/// Focuses the first row whose label holds `label`, and chooses it.
fn choose(chrome: &mut Chrome, label: &str) -> io::Result<()> {
    let state = pause(chrome)?;
    let actions = state["actions"].as_array().ok_or_else(|| io::Error::other("no pause menu"))?;
    let target = actions
        .iter()
        .position(|a| a["label"].as_str().is_some_and(|l| l.contains(label)))
        .ok_or_else(|| io::Error::other(format!("no row {label} in {state}")))?;
    for _ in 0..=actions.len() {
        let focus = pause(chrome)?["focus"].as_u64().unwrap_or(0) as usize;
        if focus == target {
            return press(chrome, "Enter");
        }
        press(chrome, if target > focus { "ArrowDown" } else { "ArrowUp" })?;
    }
    Err(io::Error::other(format!("could not focus {label}")))
}

fn touch_at(chrome: &mut Chrome, x: f64, y: f64) -> io::Result<()> {
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchStart", "touchPoints": [{"id": 9, "x": x, "y": y}]}))?;
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchEnd", "touchPoints": []}))?;
    page::frames(chrome, 2)
}

fn tap(chrome: &mut Chrome, side: &str, control: &str) -> io::Result<()> {
    let selector = format!("#touch .tc[data-side={side}][data-control={control}]");
    let r = chrome.evaluate(&format!(
        "(() => {{ const e = document.querySelector({selector:?}); if (!e || e.hidden) return null; \
         const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }})()"
    ))?;
    let (Some(x), Some(y)) = (r[0].as_f64(), r[1].as_f64()) else {
        return Err(io::Error::other(format!("{selector} is not shown")));
    };
    touch_at(chrome, x, y)
}

/// A Steam Deck's controls as Steam presents them to Chrome: a pad in
/// the standard layout, Valve's vendor id.
const DECK_PAD: &str = "
    window.fake = {
        id: 'Microsoft X-Box 360 pad 0 (STANDARD GAMEPAD Vendor: 28de Product: 11ff)',
        index: 0, connected: true, mapping: 'standard', timestamp: 0,
        axes: [0, 0, 0, 0],
        buttons: Array.from({length: 17}, () => ({pressed: false, touched: false, value: 0})),
    };
    navigator.getGamepads = () => [window.fake, null, null, null];
    true";

/// A VKB Gladiator EVO R as Chrome on Linux gives it.
const STICK: &str = "
    window.fake = {
        id: 'VKBsim Gladiator EVO R (Vendor: 231d Product: 0200)',
        index: 0, connected: true, mapping: '', timestamp: 0,
        axes: [0, 0, -1, 0, 0, 0, 0, 0, 0, 0],
        buttons: Array.from({length: 32}, () => ({pressed: false, touched: false, value: 0})),
    };
    navigator.getGamepads = () => [window.fake, null, null, null];
    true";

/// A pad: the script that makes it, and its buttons that open the
/// Actions list and go back.
struct Fake {
    script: &'static str,
    actions: usize,
    back: usize,
}

fn pad_button(chrome: &mut Chrome, button: usize) -> io::Result<()> {
    for value in [1, 0] {
        chrome.evaluate(&format!(
            "fake.buttons[{button}] = {{pressed: {value} > 0, touched: {value} > 0, value: {value}}}; fake.timestamp = performance.now(); true"
        ))?;
        page::frames(chrome, 3)?;
    }
    Ok(())
}

fn settle(chrome: &mut Chrome) -> io::Result<()> {
    if chrome.wait_for("document.body?.dataset.settled === 'true'", Duration::from_secs(30)).is_err() {
        eprintln!("not settled after 30 s; taken as it is");
    }
    for _ in 0..3 {
        page::step(chrome)?;
    }
    Ok(())
}

fn open_pause(chrome: &mut Chrome, size: Size) -> io::Result<()> {
    if size.touch {
        tap(chrome, "right", "pause")?;
    } else {
        press(chrome, "Escape")?;
    }
    wait_menu(chrome, "Paused")
}

/// The controls screen, its keys, and the setup.
fn controls(chrome: &mut Chrome, shots: &mut Shots, size: Size, pad: bool) -> io::Result<()> {
    open_pause(chrome, size)?;
    shots.take(chrome, "pause")?;
    choose(chrome, "Controls")?;
    wait_menu(chrome, "Controls")?;
    shots.take(chrome, "controls")?;
    choose(chrome, "Keys")?;
    wait_menu(chrome, "Keys")?;
    shots.take(chrome, "keys")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Controls")?;
    // The Gamepad screen: the pad's live readout beside its rows, at rest
    // and with the left stick back and right, R2 half in and A held.
    choose(chrome, "Gamepad")?;
    if page::menu(chrome)? == "Gamepad" {
        shots.take(chrome, "gamepad")?;
        if pad {
            chrome.evaluate("fake.axes = [0.35, 0.6, -0.3, 0.08]; fake.buttons[7] = {pressed: true, touched: true, value: 0.5}; \
                             fake.buttons[3] = {pressed: true, touched: true, value: 1}; fake.timestamp = performance.now(); true")?;
            page::frames(chrome, 3)?;
            shots.take(chrome, "gamepad-live")?;
            // On CURVE: the stick's response, the stick's dot on it.
            page::focus_row(chrome, "Curve")?;
            shots.take(chrome, "gamepad-curve")?;
            chrome.evaluate("fake.axes = [0, 0, 0, 0]; fake.buttons[7] = {pressed: false, touched: false, value: 0}; \
                             fake.buttons[3] = {pressed: false, touched: false, value: 0}; fake.timestamp = performance.now(); true")?;
            page::frames(chrome, 3)?;
        }
    } else {
        shots.take(chrome, "setup")?;
    }
    for _ in 0..3 {
        if page::menu(chrome)? == "Paused" {
            break;
        }
        press(chrome, "Escape")?;
        page::frames(chrome, 2)?;
    }
    wait_menu(chrome, "Paused")?;
    page::pause_resume(chrome)
}

fn serve() -> io::Result<(gallery::Server, String)> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let base = format!("http://localhost:{}/", server.port);
    Ok((server, base))
}

fn run(size: Size, name: &'static str, pad: Option<Fake>) -> io::Result<()> {
    let (_server, base) = serve()?;
    let shots = &mut Shots::new(name)?;
    let chrome = &mut Chrome::launch(size.width, size.height)?;
    emulate(chrome, size)?;
    let first = scene(if pad.is_some() { "&pad" } else { "" });
    page::fixed(&first);
    chrome.open(&format!("{base}?{first}"))?;
    chrome.wait_for(&format!("innerWidth === {} && innerHeight === {}", size.width, size.height), chrome.patience())?;
    settle(chrome)?;
    if size.touch {
        touch_at(chrome, size.width as f64 / 2.0, 40.0)?;
        chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    }
    if let Some(pad) = &pad {
        chrome.evaluate(pad.script)?;
        pad_button(chrome, 0)?;
        // The left stick pulled back and right, the right trigger half in:
        // what the `?pad` readout shows of a pad in use.
        chrome.evaluate("fake.axes = [0.35, 0.6, 0, 0]; fake.buttons[7] = {pressed: true, touched: true, value: 0.5}; fake.timestamp = performance.now(); true")?;
        page::frames(chrome, 3)?;
    }
    shots.take(chrome, "flight")?;
    if let Some(pad) = &pad {
        chrome.evaluate("fake.axes = [0, 0, 0, 0]; fake.buttons[7] = {pressed: false, touched: false, value: 0}; fake.timestamp = performance.now(); true")?;
        pad_button(chrome, pad.actions)?;
        shots.take(chrome, "actions")?;
        pad_button(chrome, pad.back)?;
    } else if size.touch {
        tap(chrome, "right", "actions")?;
        shots.take(chrome, "actions")?;
        tap(chrome, "right", "actions")?;
    }
    controls(chrome, shots, size, pad.is_some())?;
    eprintln!("{} pictures in {}", shots.count, shots.dir.display());
    Ok(())
}

#[test]
fn desktop() -> io::Result<()> {
    run(DESKTOP, DESKTOP.name, None)
}

#[test]
fn deck() -> io::Result<()> {
    run(DECK, DECK.name, Some(Fake { script: DECK_PAD, actions: 2, back: 1 }))
}

#[test]
fn stick() -> io::Result<()> {
    run(DECK, "stick", Some(Fake { script: STICK, actions: 4, back: 2 }))
}

#[test]
fn phone_landscape() -> io::Result<()> {
    run(PHONE, PHONE.name, None)
}

#[test]
fn phone_portrait() -> io::Result<()> {
    run(UPRIGHT, UPRIGHT.name, None)
}

#[test]
fn tablet() -> io::Result<()> {
    run(TABLET, TABLET.name, None)
}
