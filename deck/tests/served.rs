//! The Steam Deck bundle's server, started by its launcher out of the
//! bundle's own layout, serves a page that draws with WebGPU on the GPU
//! worker, and a gamepad as Steam presents the Deck's controls flies it.
//!
//! The layout is the bundle's without Chrome or its libraries
//! (`//deck:served_layout`): the gallery's headless Chrome draws here
//! instead, since the bundle's own needs a window. It is laid out in an
//! empty directory as the tar unpacks: the launcher and the server
//! copied there, so that each finds what is beside it, and every other
//! file a link to its runfile. The launcher is started with
//! `--no-browser`, without Bazel's runfiles in its environment, from
//! another directory.

use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use std::{env, fs, thread};

use browser::Chrome;
use serde_json::Value;

/// The date and time the page is opened at (app/tests/page.rs, `DAY`).
const DAY: &str = "date=2026-04-20&time=17:30";

/// The Deck's controls as Steam presents them to Chrome on Linux: a
/// virtual pad of Valve's, in the standard layout.
const DECK_PAD: &str = "
    window.fake = {
        id: 'Steam Virtual Gamepad (STANDARD GAMEPAD Vendor: 28de Product: 11ff)',
        index: 0, connected: true, mapping: 'standard', timestamp: 0,
        axes: [0, 0, 0, 0],
        buttons: Array.from({length: 17}, () => ({pressed: false, touched: false, value: 0})),
    };
    window.press = (button, value) => {
        fake.buttons[button] = {pressed: value > 0, touched: value > 0, value};
        fake.timestamp = performance.now();
    };
    window.push = (axis, value) => {
        fake.axes[axis] = value;
        fake.timestamp = performance.now();
    };
    navigator.getGamepads = () => [window.fake, null, null, null];
    true";

const PATIENCE: Duration = Duration::from_secs(30);

fn other(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

/// Lays the bundle out under `root` from the manifest: the programs
/// copied, the rest linked.
fn lay_out(manifest: &Path, root: &Path) -> io::Result<()> {
    let manifest: Value = serde_json::from_slice(&fs::read(manifest)?).map_err(io::Error::other)?;
    let top = Path::new("flightsim-deck");
    for file in manifest["files"].as_array().ok_or_else(|| other("no files"))? {
        let path = Path::new(file["path"].as_str().ok_or_else(|| other("no path"))?).strip_prefix(top).map_err(io::Error::other)?;
        // The test runs in its runfiles' _main, where a short path is
        // relative to it, an external repository's too (../<repo>/...).
        let source = Path::new(file["short"].as_str().ok_or_else(|| other("no short"))?).canonicalize()?;
        let target = root.join(path);
        fs::create_dir_all(target.parent().expect("in a directory"))?;
        if ["flightsim", "server/flightsim-server"].contains(&path.to_str().unwrap_or("")) {
            fs::copy(&source, &target)?;
        } else {
            std::os::unix::fs::symlink(&source, &target)?;
        }
    }
    Ok(())
}

/// The launcher, serving, and the address it gave.
struct Launched {
    child: Child,
    url: String,
}

impl Drop for Launched {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn launch(root: &Path, data: &Path) -> io::Result<Launched> {
    let mut command = Command::new(root.join("flightsim"));
    command
        .arg("--no-browser")
        .arg("--data-dir")
        .arg(data)
        .current_dir(data)
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    // Nothing of Bazel's to find the site by.
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().starts_with("RUNFILES") || key == "TEST_SRCDIR" {
            command.env_remove(key);
        }
    }
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().expect("piped");
    let (found, url) = mpsc::channel();
    thread::spawn(move || {
        let mut found = Some(found);
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            println!("launcher: {line}");
            if let (Some(url), Some(sender)) = (line.strip_prefix("flightsim at http://127.0.0.1:"), found.as_ref()) {
                let _ = sender.send(format!("http://127.0.0.1:{url}"));
                found = None;
            }
        }
    });
    let url = url.recv_timeout(Duration::from_secs(60)).map_err(|_| other("the launcher gave no address within 60 s"))?;
    Ok(Launched { child, url })
}

fn run(chrome: &mut Chrome, statements: &str) -> io::Result<()> {
    chrome.evaluate(&format!("{statements}; true")).map(|_| ())
}

/// Lets go of `button` and lets the page draw two frames, so that it
/// sees the button up before it is pressed again: a button acts as it
/// goes down.
fn release(chrome: &mut Chrome, button: u32) -> io::Result<()> {
    run(chrome, &format!("press({button}, 0)"))?;
    chrome
        .evaluate("new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))")
        .map(|_| ())
}

fn text(chrome: &mut Chrome, id: &str) -> io::Result<String> {
    Ok(chrome.evaluate(&format!("document.getElementById('{id}').textContent"))?.as_str().unwrap_or("").to_string())
}

fn flight(chrome: &mut Chrome) -> io::Result<Value> {
    let text = chrome.evaluate("document.body.dataset.flight ?? '{}'")?;
    serde_json::from_str(text.as_str().unwrap_or("{}")).map_err(io::Error::other)
}

#[test]
fn the_bundles_server_draws_and_a_deck_flies_it() -> io::Result<()> {
    let manifest = PathBuf::from(env::var("LAYOUT").expect("LAYOUT is set by the build"));
    let scratch = PathBuf::from(env::var_os("TEST_TMPDIR").expect("run by bazel"));
    let root = scratch.join("unpacked/flightsim-deck");
    lay_out(&manifest, &root)?;
    let data = scratch.join("data");
    fs::create_dir_all(&data)?;
    let launched = launch(&root, &data)?;
    assert!(launched.url.ends_with("/?opt"), "{}", launched.url);

    let (mut chrome, gpu) = gallery::launch(640, 400, browser::Renderer::of_test()?)?;
    println!("drawing on {} ({})", gpu.device, gpu.driver);
    let chrome = &mut chrome;
    // `still`: no frame is drawn until the picture is complete, which the
    // page then says.
    chrome.open(&format!("{}&still&{DAY}", launched.url))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    // The page as shipped, built with -c opt, drew it.
    let code = chrome.evaluate("performance.getEntriesByType('resource').some(e => e.name.includes('/app/opt/app_bg.wasm'))")?;
    assert_eq!(code, Value::Bool(true), "the page did not load /app/opt/");
    let terrain = chrome.evaluate("Number(document.getElementById('tiles').textContent)")?;
    assert!(terrain.as_f64().unwrap_or(0.0) > 0.0, "no terrain drawn: {terrain}");

    // The Deck: named on the HUD once it is there. Its first press is
    // when Chrome fires `gamepadconnected`, which the stand-in pad does
    // not, so it is fired here: the engine's sound starts with it, with
    // no key or touch before (web/sound.js).
    assert_eq!(chrome.evaluate("window.flightsimSound.state().context")?, Value::Null, "sound before any gesture");
    chrome.evaluate(DECK_PAD)?;
    run(chrome, "window.dispatchEvent(new Event('gamepadconnected'))")?;
    chrome.wait_for("document.getElementById('pad').textContent === 'Steam Virtual Gamepad'", PATIENCE)?;
    chrome.wait_for("window.flightsimSound.state().context !== null", PATIENCE)?;

    // Left stick back and left, right stick right, R2 held: pitch, roll,
    // rudder and throttle; L2 closes the throttle.
    run(chrome, "push(1, 1); push(0, -1); push(2, 1); press(7, 1)")?;
    chrome.wait_for(
        "(c => c.pitch === 1 && c.roll === -1 && c.yaw === 1 && c.throttle > 0.05)(JSON.parse(document.body.dataset.controls ?? '{}'))",
        PATIENCE,
    )?;
    run(chrome, "push(1, 0); push(0, 0); push(2, 0); press(7, 0); press(6, 1)")?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).throttle === 0", PATIENCE)?;
    release(chrome, 6)?;

    // R1 lowers the flaps a notch.
    run(chrome, "press(5, 1)")?;
    chrome.wait_for("JSON.parse(document.body.dataset.controls).flaps > 0", PATIENCE)?;
    release(chrome, 5)?;

    // A holds the brakes.
    run(chrome, "press(0, 1)")?;
    chrome.wait_for("document.getElementById('brake').textContent === 'BRAKES'", PATIENCE)?;
    release(chrome, 0)?;

    // X starts on final, in the air; ☰ (start) pauses and resumes.
    let on_runway = flight(chrome)?;
    run(chrome, "press(2, 1)")?;
    chrome.wait_for(&format!("JSON.parse(document.body.dataset.flight).lat !== {}", on_runway["lat"]), PATIENCE)?;
    release(chrome, 2)?;
    run(chrome, "press(9, 1)")?;
    chrome.wait_for("document.getElementById('warning').textContent === 'PAUSED'", PATIENCE)?;
    release(chrome, 9)?;
    run(chrome, "press(9, 1)")?;
    chrome.wait_for("document.getElementById('warning').textContent === ''", PATIENCE)?;
    release(chrome, 9)?;

    // ⧉ (select) starts afresh on the runway, on the parking brake,
    // which the throttle opened above had let off.
    assert_eq!(flight(chrome)?["parking_brake"], Value::Bool(false));
    run(chrome, "press(8, 1)")?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).parking_brake === true", PATIENCE)?;
    release(chrome, 8)?;
    let afresh = flight(chrome)?;
    let near = |a: &Value, b: &Value| (a.as_f64().unwrap_or(f64::NAN) - b.as_f64().unwrap_or(f64::NAN)).abs() < 1e-3;
    assert!(near(&afresh["lat"], &on_runway["lat"]) && near(&afresh["lon"], &on_runway["lon"]), "{afresh} is not where {on_runway} was");
    assert_eq!(text(chrome, "warning")?, "");
    Ok(())
}
