//! Pictures of every screen a player sees that is not the flight itself,
//! for designing the menus: the loading screen, the page without WebGPU
//! and a page that could not start, the pause menu and every screen
//! under it in its states (a row focused, a value edited, a long list
//! scrolled, a change staged), the Aircraft Actions list of both
//! aircraft, and the instruments' strip for context. At a desktop's
//! size, on two phones in landscape with the touch controls shown, and
//! on a tablet; by day, and the pause menu over a night scene too.
//!
//! Nothing is built from the pictures and nothing is checked of them
//! beyond each screen opening: the test is `manual`. Each size is a case
//! of its own, in a Chrome of its own, run side by side; each loads the
//! page once and sets every scene in it (`window.ezfsScene`), and only
//! the two pages that stop before the renderer is up are loaded apart.
//! The touch sizes' loading screen is the page's own element shown
//! again by hand, after the load. The pictures are in each case's
//! outputs, with each screen's menu state beside its picture
//! (`bazel-testlogs/app/menu_pictures_test/shard_*_of_4/test.outputs/`).

mod page;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use browser::Chrome;
use page::{pause, pause_action, present_ui, press};
use serde_json::json;

thread_local! {
    /// Where a case's time went: each kind of step's total and count.
    static LAPS: RefCell<BTreeMap<&'static str, (Duration, usize)>> = RefCell::new(BTreeMap::new());
}

/// Runs `f`, counting its time to `name`.
fn lap<T>(name: &'static str, f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    let start = Instant::now();
    let result = f();
    LAPS.with(|l| {
        let mut l = l.borrow_mut();
        let e = l.entry(name).or_default();
        e.0 += start.elapsed();
        e.1 += 1;
    });
    result
}

/// Says where the case's time went, in `<case>-laps.txt` among the
/// outputs (a passing test's standard error is not kept).
fn laps(shots: &Shots, case: &str, start: Instant) -> io::Result<()> {
    let total = start.elapsed();
    let mut counted = Duration::ZERO;
    let mut out = format!("{case}: {:.1} s, {} pictures\n", total.as_secs_f64(), shots.count);
    LAPS.with(|l| {
        for (name, (time, n)) in l.borrow().iter() {
            counted += *time;
            out += &format!("  {name:<20} {:>6.1} s  {n:>4} x {:>5.0} ms\n", time.as_secs_f64(), time.as_secs_f64() * 1000.0 / *n as f64);
        }
    });
    out += &format!("  {:<20} {:>6.1} s\n", "the rest (keys, taps)", total.saturating_sub(counted).as_secs_f64());
    eprint!("{out}");
    std::fs::write(shots.dir.join(format!("{case}-laps.txt")), out)
}

/// A size the pictures are taken at: CSS pixels, device pixels to a CSS
/// pixel, and whether the touch controls are shown.
#[derive(Clone, Copy)]
struct Size {
    name: &'static str,
    width: u32,
    height: u32,
    scale: f64,
    touch: bool,
}

const DESKTOP: Size = Size { name: "desktop", width: 1440, height: 900, scale: 1.0, touch: false };
/// The smallest phone the touch layout holds to (input::touch's reach
/// test), an iPhone SE in landscape, and a large one, an iPhone 15 Pro
/// Max; an 11-inch iPad Pro.
const TOUCH: [Size; 3] = [
    Size { name: "phone-se", width: 667, height: 375, scale: 2.0, touch: true },
    Size { name: "phone-max", width: 932, height: 430, scale: 2.0, touch: true },
    Size { name: "tablet", width: 1210, height: 834, scale: 2.0, touch: true },
];

/// In the air over Palo Alto, stepped by the test: the same picture
/// each time.
fn scene(aircraft: &str, when: &str) -> String {
    format!("stepped&aircraft={aircraft}&airport=KPAO&agl=150&speed=55&camera=chase&{}&{when}", page::SCALE)
}

fn emulate(chrome: &mut Chrome, size: Size) -> io::Result<()> {
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": size.width, "height": size.height, "deviceScaleFactor": size.scale,
            "mobile": size.touch, "screenWidth": size.width, "screenHeight": size.height,
            "screenOrientation": {"type": "landscapePrimary", "angle": if size.touch { 90 } else { 0 }},
        }),
    )?;
    Ok(())
}

/// Waits for the page loaded to have the size emulated: a blank page
/// before the first load does not take a phone's.
fn sized(chrome: &mut Chrome, size: Size) -> io::Result<()> {
    chrome.wait_for(&format!("innerWidth === {} && innerHeight === {}", size.width, size.height), chrome.patience())?;
    Ok(())
}

struct Shots {
    dir: PathBuf,
    count: usize,
}

impl Shots {
    fn new() -> Shots {
        let dir = std::env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        Shots { dir, count: 0 }
    }

    /// The picture as it is now, and the menu's state beside it.
    fn take(&mut self, chrome: &mut Chrome, size: Size, name: &str) -> io::Result<()> {
        lap("present", || present_ui(chrome))?;
        self.raw(chrome, size, name)
    }

    /// Without waiting for the renderer: for the pages that have none.
    fn raw(&mut self, chrome: &mut Chrome, size: Size, name: &str) -> io::Result<()> {
        let dir = self.dir.join(size.name);
        std::fs::create_dir_all(&dir)?;
        self.count += 1;
        let file = format!("{:03}-{name}", self.count);
        let png = lap("screenshot", || screenshot(chrome))?;
        std::fs::write(dir.join(format!("{file}.png")), png)?;
        let state = lap("state", || chrome.evaluate(
            "({menu: document.body.dataset.menu ?? null, pause: JSON.parse(document.body.dataset.pause ?? 'null'), \
              touch: JSON.parse(document.body.dataset.touch ?? 'null'), status: document.getElementById('status')?.textContent ?? null})",
        ))?;
        let mut state = state;
        if let Some(p) = state["pause"].as_object_mut() {
            // What is the same on every screen, and long.
            for key in ["credits", "entries", "fields"] {
                p.remove(key);
            }
        }
        std::fs::write(dir.join(format!("{file}.json")), serde_json::to_string_pretty(&state)?)?;
        Ok(())
    }
}

/// The picture, as PNG with Chrome's faster compression: the same
/// pixels as `Chrome::screenshot`, in less than half the time on a
/// tablet's 2420 by 1668.
fn screenshot(chrome: &mut Chrome) -> io::Result<Vec<u8>> {
    use base64::Engine;
    let shot = chrome.devtools("Page.captureScreenshot", json!({"format": "png", "optimizeForSpeed": true}))?;
    base64::engine::general_purpose::STANDARD
        .decode(shot["data"].as_str().unwrap_or(""))
        .map_err(io::Error::other)
}

/// Moves the focus of the open screen to a row, without choosing it.
fn focus_on(chrome: &mut Chrome, kind: &str, value: &str) -> io::Result<()> {
    let state = pause(chrome)?;
    let actions = state["actions"].as_array().ok_or_else(|| io::Error::other("no pause menu"))?;
    let target = actions
        .iter()
        .position(|a| a["kind"] == kind && a["value"] == value)
        .ok_or_else(|| io::Error::other(format!("no {kind} {value} in {state}")))?;
    for _ in 0..=actions.len() {
        let focus = pause(chrome)?["focus"].as_u64().unwrap_or(0) as usize;
        if focus == target {
            return Ok(());
        }
        press(chrome, if target > focus { "ArrowDown" } else { "ArrowUp" })?;
    }
    Err(io::Error::other(format!("could not focus {kind} {value}")))
}

/// Focuses the first row whose label holds `label`.
fn focus_label(chrome: &mut Chrome, label: &str) -> io::Result<()> {
    let state = pause(chrome)?;
    let actions = state["actions"].as_array().ok_or_else(|| io::Error::other("no pause menu"))?;
    let a = actions
        .iter()
        .find(|a| a["label"].as_str().is_some_and(|l| l.contains(label)))
        .ok_or_else(|| io::Error::other(format!("no row {label} in {state}")))?;
    let (kind, value) = (a["kind"].as_str().unwrap().to_string(), a["value"].as_str().unwrap().to_string());
    focus_on(chrome, &kind, &value)
}

fn choose_label(chrome: &mut Chrome, label: &str) -> io::Result<()> {
    focus_label(chrome, label)?;
    press(chrome, "Enter")
}

fn wait_menu(chrome: &mut Chrome, title: &str) -> io::Result<()> {
    chrome.wait_for(&format!("document.body.dataset.menu === {title:?}"), chrome.patience()).map(|_| ())
}

fn not_busy(chrome: &mut Chrome) -> io::Result<()> {
    chrome.wait_for("!JSON.parse(document.body.dataset.pause ?? '{}').busy", chrome.patience()).map(|_| ())
}

/// Replaces the value being edited with `text`, keeping the editor open.
fn retype(chrome: &mut Chrome, text: &str) -> io::Result<()> {
    let state = pause(chrome)?;
    for _ in state["editing"]["value"].as_str().unwrap_or("").chars() {
        press(chrome, "Backspace")?;
    }
    for c in text.chars() {
        chrome.type_key("Unidentified", &c.to_string(), false)?;
    }
    Ok(())
}

/// Taps a touch control's middle, as a thumb.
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

fn touch_at(chrome: &mut Chrome, x: f64, y: f64) -> io::Result<()> {
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchStart", "touchPoints": [{"id": 9, "x": x, "y": y}]}))?;
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": "touchEnd", "touchPoints": []}))?;
    page::frames(chrome, 2)
}

/// A gamepad of the standard layout, which the page sees once a button
/// on it is pressed (app/tests/gamepad.rs).
const FAKE_PAD: &str = "
    window.fake = {
        id: 'Pad (STANDARD GAMEPAD Vendor: 045e Product: 0b13)',
        index: 0, connected: true, mapping: 'standard', timestamp: 0,
        axes: [0, 0, 0, 0],
        buttons: Array.from({length: 17}, () => ({pressed: false, touched: false, value: 0})),
    };
    navigator.getGamepads = () => [window.fake, null, null, null];
    true";

fn pad_button(chrome: &mut Chrome, button: usize) -> io::Result<()> {
    for value in [1, 0] {
        chrome.evaluate(&format!(
            "fake.buttons[{button}] = {{pressed: {value} > 0, touched: {value} > 0, value: {value}}}; fake.timestamp = performance.now(); true"
        ))?;
        page::frames(chrome, 3)?;
    }
    Ok(())
}

fn set_scene(chrome: &mut Chrome, query: &str) -> io::Result<()> {
    page::fixed(query);
    // The promise is the scene set and its ground loaded. Its picture is
    // not waited for to settle: these are pictures of the menus over it,
    // and a night's exposure goes on adapting for minutes.
    lap("scene", || chrome.evaluate(&format!("ezfsScene({query:?})")))?;
    // A few steps, for the flight to have moved and the instruments to read.
    lap("steps", || {
        for _ in 0..3 {
            page::step(chrome)?;
        }
        Ok(())
    })
}

fn open_pause(chrome: &mut Chrome, size: Size) -> io::Result<()> {
    if size.touch {
        tap(chrome, "right", "pause")?;
    } else {
        press(chrome, "Escape")?;
    }
    wait_menu(chrome, "Paused")
}

fn close_pause(chrome: &mut Chrome) -> io::Result<()> {
    page::pause_resume(chrome)
}

fn open_actions(chrome: &mut Chrome, size: Size) -> io::Result<()> {
    if size.touch {
        tap(chrome, "right", "actions")?;
        chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'actions'", chrome.patience())?;
    } else {
        pad_button(chrome, 2)?;
    }
    Ok(())
}

fn actions_down(chrome: &mut Chrome, size: Size, times: usize) -> io::Result<()> {
    for _ in 0..times {
        if size.touch {
            tap(chrome, "right", "down")?;
        } else {
            pad_button(chrome, 13)?;
        }
    }
    Ok(())
}

/// The Aircraft Actions list, as it opens and with a row further down.
fn actions(chrome: &mut Chrome, shots: &mut Shots, size: Size, aircraft: &str) -> io::Result<()> {
    open_actions(chrome, size)?;
    shots.take(chrome, size, &format!("actions-{aircraft}"))?;
    actions_down(chrome, size, 5)?;
    shots.take(chrome, size, &format!("actions-{aircraft}-row-6"))?;
    // Closed the way it was opened.
    open_actions_close(chrome, size)
}

fn open_actions_close(chrome: &mut Chrome, size: Size) -> io::Result<()> {
    if size.touch {
        tap(chrome, "right", "actions")?;
        chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'flight'", chrome.patience())?;
    } else {
        pad_button(chrome, 1)?;
    }
    Ok(())
}

/// Every pause screen, in its states, for the 172.
fn menus(chrome: &mut Chrome, shots: &mut Shots, size: Size) -> io::Result<()> {
    open_pause(chrome, size)?;
    shots.take(chrome, size, "pause")?;
    focus_label(chrome, "Weather")?;
    shots.take(chrome, size, "pause-focus-weather")?;

    // The aircraft and their pictures.
    choose_label(chrome, "Aircraft")?;
    wait_menu(chrome, "Aircraft")?;
    page::pause_thumbnails(chrome)?;
    shots.take(chrome, size, "aircraft")?;
    focus_on(chrome, "aircraft", "pc21")?;
    shots.take(chrome, size, "aircraft-focus-pc21")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Paused")?;

    // The airport, a code typed, another airport staged and a runway.
    choose_label(chrome, "Airport / runway")?;
    wait_menu(chrome, "Airport / runway")?;
    chrome.wait_for("JSON.parse(document.body.dataset.pause).airports_ready", chrome.patience())?;
    shots.take(chrome, size, "airport")?;
    pause_action(chrome, "field", "airport-code")?;
    shots.take(chrome, size, "airport-code-editing")?;
    retype(chrome, "KSQ")?;
    shots.take(chrome, size, "airport-code-typing")?;
    chrome.type_key("Unidentified", "L", false)?;
    press(chrome, "Enter")?;
    chrome.wait_for("JSON.parse(document.body.dataset.pause).airport?.code === 'KSQL'", chrome.patience())?;
    shots.take(chrome, size, "airport-ksql-staged")?;
    let ends = pause(chrome)?["airport"]["ends"].clone();
    if let Some(end) = ends.as_array().and_then(|e| e.first()).and_then(|e| e.as_str()) {
        pause_action(chrome, "runway", end)?;
        shots.take(chrome, size, "airport-runway-staged")?;
    }
    pause_action(chrome, "field", "airport-code")?;
    retype(chrome, "KXYZ")?;
    press(chrome, "Enter")?;
    shots.take(chrome, size, "airport-unknown-code")?;

    // Nearby airports, from the top and scrolled.
    choose_label(chrome, "Nearby Airports")?;
    wait_menu(chrome, "Nearby Airports")?;
    chrome.wait_for(
        "JSON.parse(document.body.dataset.pause).actions.some(a => a.kind === 'nearby-airport')",
        chrome.patience(),
    )?;
    shots.take(chrome, size, "nearby")?;
    for _ in 0..18 {
        press(chrome, "ArrowDown")?;
    }
    shots.take(chrome, size, "nearby-scrolled")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Airport / runway")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Paused")?;

    // The weather: a value stepped, the clouds edited, a preset.
    choose_label(chrome, "Weather")?;
    wait_menu(chrome, "Weather")?;
    shots.take(chrome, size, "weather")?;
    focus_on(chrome, "field", "wind-speed")?;
    for _ in 0..3 {
        press(chrome, "ArrowRight")?;
    }
    shots.take(chrome, size, "weather-wind-stepped")?;
    pause_action(chrome, "field", "clouds")?;
    retype(chrome, "SCT035CU BKN080SC/095")?;
    shots.take(chrome, size, "weather-clouds-editing")?;
    press(chrome, "Escape")?;
    page::pick(chrome, "weather-preset", "Coastal marine layer")?;
    shots.take(chrome, size, "weather-preset-staged")?;
    choose_label(chrome, "Haze")?;
    wait_menu(chrome, "Haze")?;
    shots.take(chrome, size, "weather-haze")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Weather")?;
    // The last row.
    focus_on(chrome, "field", "weather-preset")?;
    shots.take(chrome, size, "weather-bottom")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Paused")?;

    choose_label(chrome, "Time of day")?;
    wait_menu(chrome, "Time of day")?;
    shots.take(chrome, size, "time")?;
    pause_action(chrome, "preset", "dusk")?;
    shots.take(chrome, size, "time-dusk-staged")?;
    pause_action(chrome, "field", "time")?;
    press(chrome, "ArrowUp")?;
    shots.take(chrome, size, "time-editing")?;
    press(chrome, "Escape")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Paused")?;

    // Weight and balance, and a loading out of its limits.
    choose_label(chrome, "Weight & balance")?;
    wait_menu(chrome, "Weight & balance")?;
    shots.take(chrome, size, "loading")?;
    let stations = pause(chrome)?["loading"]["stations"].as_array().map_or(0, |s| s.len());
    if stations > 2 {
        pause_action(chrome, "field", "load-1")?;
        retype(chrome, "420")?;
        press(chrome, "Enter")?;
        shots.take(chrome, size, "loading-out-of-limits")?;
    }
    press(chrome, "Escape")?;
    wait_menu(chrome, "Paused")?;

    // Controls: its three rows, the keys' table from the top and
    // scrolled, and a gamepad's setup asked for with none.
    choose_label(chrome, "Controls")?;
    wait_menu(chrome, "Controls")?;
    shots.take(chrome, size, "help")?;
    choose_label(chrome, "Keys")?;
    wait_menu(chrome, "Keys")?;
    shots.take(chrome, size, "keys")?;
    // The last row: up from the first, round to it.
    press(chrome, "ArrowUp")?;
    shots.take(chrome, size, "keys-scrolled")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Controls")?;
    choose_label(chrome, "Gamepad")?;
    wait_menu(chrome, "Gamepad")?;
    shots.take(chrome, size, "gamepad-no-pad")?;
    choose_label(chrome, "Set up gamepad")?;
    shots.take(chrome, size, "help-setup-no-pad")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Controls")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Paused")?;

    // Credits: the sources, scrolled, one source's, and the crates.
    choose_label(chrome, "Credits")?;
    wait_menu(chrome, "Credits")?;
    shots.take(chrome, size, "credits")?;
    choose_label(chrome, "OpenStreetMap")?;
    wait_menu(chrome, "Source")?;
    shots.take(chrome, size, "credits-source")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Credits")?;
    shots.take(chrome, size, "credits-scrolled")?;
    choose_label(chrome, "Rust crates")?;
    wait_menu(chrome, "Rust crates")?;
    shots.take(chrome, size, "credits-crates")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Credits")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Paused")?;

    // The restarts act at once, with what is staged: focused, not chosen.
    focus_label(chrome, "Restart on runway")?;
    shots.take(chrome, size, "restart")?;

    // Back at the top with changes staged on four screens, then
    // discarded.
    shots.take(chrome, size, "pause-staged")?;
    focus_label(chrome, "Full screen")
        .and_then(|_| shots.take(chrome, size, "pause-focus-full-screen"))
        .ok();
    pause_action(chrome, "discard", "")?;
    shots.take(chrome, size, "pause-discarded")?;
    close_pause(chrome)
}

/// The pause menu and one screen under it over a night scene.
fn night(chrome: &mut Chrome, shots: &mut Shots, size: Size, aircraft: &str) -> io::Result<()> {
    set_scene(chrome, &scene(aircraft, page::NIGHT))?;
    shots.take(chrome, size, "night-flight")?;
    open_pause(chrome, size)?;
    shots.take(chrome, size, "night-pause")?;
    choose_label(chrome, "Weather")?;
    wait_menu(chrome, "Weather")?;
    shots.take(chrome, size, "night-weather")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Paused")?;
    close_pause(chrome)
}

/// The loading screen's lines, each as the page shows it while it starts.
fn loading(chrome: &mut Chrome, shots: &mut Shots, size: Size, url: &str) -> io::Result<()> {
    chrome.open(url)?;
    let mut seen = Vec::new();
    let start = Instant::now();
    while start.elapsed() < chrome.patience() {
        let v = chrome.evaluate(
            "[document.body?.classList.contains('loading') ?? true, document.getElementById('loading-stage')?.textContent ?? '', \
              document.getElementById('loading-bar')?.style.width ?? '', document.body?.dataset.settled === 'true']",
        )?;
        let (still, line) = (v[0].as_bool() == Some(true), v[1].as_str().unwrap_or("").to_string());
        if !still || v[3].as_bool() == Some(true) {
            break;
        }
        if !line.is_empty() && !seen.contains(&line) {
            shots.raw(chrome, size, &format!("loading-{}", seen.len()))?;
            seen.push(line);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    eprintln!("loading lines seen: {seen:?}");
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    Ok(())
}

/// The loading screen at a size the page did not load at: the page's own
/// element shown again over an empty canvas, with each of the lines.
fn loading_again(chrome: &mut Chrome, shots: &mut Shots, size: Size) -> io::Result<()> {
    for (i, line) in ["Downloading", "Starting", "compiling shaders, 12 of 31", "loading the ground"].iter().enumerate() {
        chrome.evaluate(&format!(
            "document.body.classList.add('loading'); document.getElementById('view').style.visibility = 'hidden'; \
             document.getElementById('loading-stage').textContent = {line:?}; \
             document.getElementById('loading-bar').style.width = '{}%'; true",
            [40, 100, 100, 100][i]
        ))?;
        page::frames(chrome, 2)?;
        shots.raw(chrome, size, &format!("loading-shown-{i}"))?;
    }
    chrome.evaluate(
        "document.body.classList.remove('loading'); document.getElementById('view').style.visibility = ''; true",
    )?;
    Ok(())
}

/// The server, and the page's address.
fn serve() -> io::Result<(gallery::Server, String)> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let base = format!("http://localhost:{}/", server.port);
    Ok((server, base))
}

/// The pages that stop before the renderer: one that could not start,
/// and a browser without WebGPU. Last, since the second takes WebGPU
/// away from every page after it.
fn before_the_renderer(chrome: &mut Chrome, shots: &mut Shots, size: Size, base: &str) -> io::Result<()> {
    chrome.open(&format!("{base}?no-such-setting=1&{}&{}", page::SCALE, page::DAY))?;
    chrome.wait_for("document.getElementById('status')?.classList.contains('fatal')", chrome.patience())?;
    page::frames(chrome, 2)?;
    shots.raw(chrome, size, "error")?;
    chrome.before_every_page("Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined }); true")?;
    chrome.open(&format!("{base}?still&{}", page::DAY))?;
    chrome.wait_for("document.querySelector('#status.fatal')?.textContent.includes('WebGPU')", chrome.patience())?;
    page::frames(chrome, 2)?;
    shots.raw(chrome, size, "no-webgpu")
}

/// Chooses an aircraft in the menu, which loads it, and flies on.
fn choose_aircraft(chrome: &mut Chrome, size: Size, id: &str) -> io::Result<()> {
    open_pause(chrome, size)?;
    choose_label(chrome, "Aircraft")?;
    wait_menu(chrome, "Aircraft")?;
    pause_action(chrome, "aircraft", id)?;
    not_busy(chrome)?;
    close_pause(chrome)
}

/// Each size is a case of its own, in a Chrome of its own, run apart
/// (`apart` in app/BUILD.bazel): one page load each, side by side.
#[test]
fn desktop() -> io::Result<()> {
    let (_server, base) = serve()?;
    let shots = &mut Shots::new();
    let start = Instant::now();
    let chrome = &mut lap("launch", || Chrome::launch(DESKTOP.width, DESKTOP.height, browser::Renderer::of_test()?))?;
    emulate(chrome, DESKTOP)?;

    // The one load: its loading screen, line by line.
    let first = scene("c172sp", page::DAY);
    page::fixed(&first);
    lap("load", || loading(chrome, shots, DESKTOP, &format!("{base}?{first}")))?;
    sized(chrome, DESKTOP)?;
    set_scene(chrome, &first)?;
    shots.take(chrome, DESKTOP, "flight")?;
    menus(chrome, shots, DESKTOP)?;
    night(chrome, shots, DESKTOP, "c172sp")?;
    set_scene(chrome, &first)?;
    loading_again(chrome, shots, DESKTOP)?;

    // With a gamepad: the Actions list, the HUD's line for a pad, the
    // help's bindings for it, and its setup.
    chrome.evaluate(FAKE_PAD)?;
    page::frames(chrome, 3)?;
    shots.take(chrome, DESKTOP, "flight-with-pad")?;
    actions(chrome, shots, DESKTOP, "c172sp")?;
    open_pause(chrome, DESKTOP)?;
    choose_label(chrome, "Controls")?;
    wait_menu(chrome, "Controls")?;
    shots.take(chrome, DESKTOP, "help-with-pad")?;
    choose_label(chrome, "Keys")?;
    wait_menu(chrome, "Keys")?;
    shots.take(chrome, DESKTOP, "keys-with-pad")?;
    press(chrome, "Escape")?;
    wait_menu(chrome, "Controls")?;
    choose_label(chrome, "Gamepad")?;
    wait_menu(chrome, "Gamepad")?;
    shots.take(chrome, DESKTOP, "gamepad")?;
    choose_label(chrome, "Set up gamepad")?;
    shots.take(chrome, DESKTOP, "gamepad-setup")?;
    // Esc abandons the setup, and then goes back, twice.
    press(chrome, "Escape")?;
    page::frames(chrome, 2)?;
    for _ in 0..2 {
        if page::menu(chrome)? != "Paused" {
            press(chrome, "Escape")?;
            page::frames(chrome, 2)?;
        }
    }
    wait_menu(chrome, "Paused")?;

    // The PC-21: chosen in the menu, then its list.
    choose_label(chrome, "Aircraft")?;
    wait_menu(chrome, "Aircraft")?;
    pause_action(chrome, "aircraft", "pc21")?;
    not_busy(chrome)?;
    shots.take(chrome, DESKTOP, "aircraft-pc21-staged")?;
    lap("aircraft change", || close_pause(chrome))?;
    set_scene(chrome, &scene("pc21", page::DAY))?;
    shots.take(chrome, DESKTOP, "flight-pc21")?;
    actions(chrome, shots, DESKTOP, "pc21")?;

    lap("no renderer pages", || before_the_renderer(chrome, shots, DESKTOP, &base))?;
    eprintln!("{} pictures in {}", shots.count, shots.dir.display());
    laps(shots, "desktop", start)?;
    Ok(())
}

/// A phone or a tablet, touch on and a thumb on the screen.
fn touch(size: Size) -> io::Result<()> {
    let (_server, base) = serve()?;
    let shots = &mut Shots::new();
    let start = Instant::now();
    let chrome = &mut lap("launch", || Chrome::launch(size.width, size.height, browser::Renderer::of_test()?))?;
    emulate(chrome, size)?;
    chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    let first = scene("c172sp", page::DAY);
    page::fixed(&first);
    lap("load", || {
        chrome.open(&format!("{base}?{first}"))?;
        chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())
    })?;
    sized(chrome, size)?;
    let thumb = |chrome: &mut Chrome| -> io::Result<()> {
        touch_at(chrome, size.width as f64 / 2.0, 40.0)?;
        chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
        Ok(())
    };
    set_scene(chrome, &first)?;
    thumb(chrome)?;
    shots.take(chrome, size, "flight")?;
    actions(chrome, shots, size, "c172sp")?;
    menus(chrome, shots, size)?;
    night(chrome, shots, size, "c172sp")?;
    set_scene(chrome, &first)?;
    loading_again(chrome, shots, size)?;

    // The PC-21's list: gear and airbrake rows.
    thumb(chrome)?;
    lap("aircraft change", || choose_aircraft(chrome, size, "pc21"))?;
    set_scene(chrome, &scene("pc21", page::DAY))?;
    thumb(chrome)?;
    shots.take(chrome, size, "flight-pc21")?;
    actions(chrome, shots, size, "pc21")?;

    chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": false}))?;
    lap("no renderer pages", || before_the_renderer(chrome, shots, size, &base))?;
    eprintln!("{} pictures in {}", shots.count, shots.dir.display());
    laps(shots, size.name, start)?;
    Ok(())
}

#[test]
fn phone_se() -> io::Result<()> {
    touch(TOUCH[0])
}

#[test]
fn phone_max() -> io::Result<()> {
    touch(TOUCH[1])
}

#[test]
fn tablet() -> io::Result<()> {
    touch(TOUCH[2])
}
