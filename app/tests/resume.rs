//! A reload of the page resumes the flight (`app/src/resume.rs`,
//! `session::snapshot`): flown off by the keyboard, in the air with the
//! flaps out, the camera in the cockpit and the weather changed in its
//! menu, the browser's own reload finds it where it was, to the
//! centimetre and the millisecond the page reports, with all of that;
//! an address with another airport is a new start there; and a reload
//! into another build of the site resumes it too. The flight moves only
//! when the test steps it (`stepped`), so what the page reports after
//! the reload is what it reported before, whatever the worker's load.

mod page;

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use page::{flight, press, step, text};
use serde_json::Value;

/// A laptop's window, CSS pixels.
const WINDOW: (u32, u32) = (1280, 800);

/// The page, its flight stepped by the test.
fn address(port: u16, query: &str) -> String {
    format!("http://localhost:{port}/?{query}stepped&{}&{}", page::SCALE, page::DAY)
}

/// Counts the page's loads in the tab.
fn count_loads(chrome: &mut Chrome) -> io::Result<()> {
    chrome.before_every_page("sessionStorage.setItem('loads', String(Number(sessionStorage.getItem('loads') ?? 0) + 1));")
}

/// Waits for the page to have been loaded `loads` times in the tab and
/// to have its world complete. While one page replaces another there may
/// be no page to ask: an evaluation that fails then is asked again.
fn loaded(chrome: &mut Chrome, loads: u32) -> io::Result<()> {
    let limit = std::time::Instant::now() + chrome.patience();
    let expression = format!("sessionStorage.getItem('loads') === '{loads}' && performance.getEntriesByName('flightsim:complete').length > 0");
    while std::time::Instant::now() < limit {
        if matches!(chrome.evaluate(&expression), Ok(Value::Bool(true))) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(io::Error::other(format!("the page was not loaded {loads} times")))
}

/// The browser's own reload, as F5 or Cmd-R is.
fn reload(chrome: &mut Chrome) -> io::Result<()> {
    chrome.devtools("Page.reload", serde_json::json!({}))?;
    Ok(())
}

/// The wind the weather menu shows: from, degrees, and speed, kt.
fn wind(chrome: &mut Chrome) -> io::Result<(String, String)> {
    press(chrome, "KeyO")?;
    let from = chrome.evaluate("JSON.parse(document.body.dataset.pause).fields['wind-from']")?;
    let speed = chrome.evaluate("JSON.parse(document.body.dataset.pause).fields['wind-speed']")?;
    page::pause_discard(chrome)?;
    let number=|v:&Value|v.as_str().unwrap_or_default().parse::<f64>().unwrap().to_string();
    Ok((number(&from),number(&speed)))
}

/// What the page says of the flight: everything it reports but the
/// height above the ground, which is of the ground loaded so far.
fn reported(chrome: &mut Chrome) -> io::Result<(Value, Value, String)> {
    let mut shown = flight(chrome)?;
    shown.as_object_mut().map(|f| f.remove("datum_height"));
    let controls = chrome.evaluate("JSON.parse(document.body.dataset.controls ?? '{}')")?;
    Ok((shown, controls, text(chrome, "camera")?))
}

/// Off the runway by the keyboard: on final (2), flaps down a notch
/// (X), the cockpit's view (C), the wind changed in the weather menu,
/// and a few seconds flown rolling left (A), the flaps on their way.
fn fly_off(chrome: &mut Chrome) -> io::Result<()> {
    page::restart(chrome,true)?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).datum_height > 100", chrome.patience())?;
    press(chrome, "KeyX")?;
    press(chrome, "KeyC")?;
    press(chrome, "KeyO")?;
    page::fill(chrome, "wind-from", "200")?;
    page::fill(chrome, "wind-speed", "17")?;
    page::pause_resume(chrome)?;
    chrome.key("KeyA", true)?;
    for _ in 0..15 {
        step(chrome)?;
    }
    chrome.key("KeyA", false)?;
    Ok(())
}

/// Holds the page, after a reload, to what it reported before: the same
/// place, attitude, speed, time and controls, the camera and the wind.
fn as_before(chrome: &mut Chrome, before: &(Value, Value, String), wind_before: &(String, String), when: &str) -> io::Result<()> {
    let after = reported(chrome)?;
    assert_eq!(after.0, before.0, "{when}: the flight");
    assert_eq!(after.1, before.1, "{when}: the controls");
    assert_eq!(after.2, "cockpit", "{when}: the camera");
    assert_eq!(&wind(chrome)?, wind_before, "{when}: the wind");
    let height = flight(chrome)?["datum_height"].as_f64().unwrap_or(f64::NAN);
    assert!(height > 100.0, "{when}: {height} m above the ground");
    // And it flies on.
    for _ in 0..5 {
        step(chrome)?;
    }
    let on = flight(chrome)?;
    assert!(on["utc"].as_f64() > before.0["utc"].as_f64(), "{when}: the flight did not go on: {on}");
    Ok(())
}

#[test]
fn a_reload_resumes_the_flight_and_another_address_starts_afresh() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(WINDOW.0, WINDOW.1, browser::Renderer::of_test()?)?;
    count_loads(chrome)?;
    chrome.open(&address(server.port, ""))?;
    loaded(chrome, 1)?;
    fly_off(chrome)?;
    let before = reported(chrome)?;
    let wind_before = wind(chrome)?;
    assert_eq!(wind_before, ("200".into(), "17".into()));
    assert!(before.1["flaps"].as_f64() > Some(0.0), "the flaps' lever: {}", before.1);
    reload(chrome)?;
    loaded(chrome, 2)?;
    as_before(chrome, &before, &wind_before, "reloaded")?;

    // Another airport in the address: a new start there, on its runway.
    chrome.open(&address(server.port, "airport=KSQL&"))?;
    loaded(chrome, 3)?;
    let at = flight(chrome)?;
    assert_eq!(at["airport"], "KSQL", "{at}");
    assert_eq!(at["parking_brake"], Value::Bool(true), "{at}");
    assert_eq!(at["ground_speed"].as_f64(), Some(0.0), "{at}");
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}

/// The site as another build of it, as `start.rs`'s test makes one: a
/// tree of links to the server's own files in `dir`, the page and the
/// build's id rewritten to `id`.
fn rebuilt(site: &Path, dir: &Path, id: &str) -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let was = std::fs::read_to_string(site.join("web/build.txt"))?.trim().to_string();
    for entry in std::fs::read_dir(site)? {
        let entry = entry?;
        if entry.file_name() != "web" {
            symlink(entry.path().canonicalize()?, dir.join(entry.file_name()))?;
        }
    }
    std::fs::create_dir(dir.join("web"))?;
    for entry in std::fs::read_dir(site.join("web"))? {
        let entry = entry?;
        let to = dir.join("web").join(entry.file_name());
        match entry.file_name().to_str() {
            Some("build.txt") => std::fs::write(to, format!("{id}\n"))?,
            Some("index.html") => std::fs::write(to, std::fs::read_to_string(entry.path())?.replace(&was, id))?,
            _ => symlink(entry.path().canonicalize()?, to)?,
        }
    }
    Ok(())
}

/// The point of a reload is often that the game's files changed: a
/// reload into another build of the site resumes the flight.
#[test]
fn a_reload_into_another_build_resumes_the_flight() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let first = gallery::serve(Path::new(&server), &[])?;
    let port = first.port;
    let chrome = &mut Chrome::launch(WINDOW.0, WINDOW.1, browser::Renderer::of_test()?)?;
    count_loads(chrome)?;
    chrome.open(&address(port, ""))?;
    loaded(chrome, 1)?;
    let was = chrome.evaluate("document.querySelector('meta[name=\"flightsim-build\"]').content")?;
    fly_off(chrome)?;
    let before = reported(chrome)?;
    let wind_before = wind(chrome)?;

    // The same site as another build, at the same address.
    drop(first);
    let executable = Path::new(&server).canonicalize()?;
    let mut site = executable.clone().into_os_string();
    site.push(".runfiles/_main");
    let site = if Path::new(&site).is_dir() { std::path::PathBuf::from(site) } else { std::env::current_dir()? };
    let dir = Path::new(&std::env::var("TEST_TMPDIR").expect("TEST_TMPDIR is set by Bazel")).join("rebuilt");
    std::fs::create_dir(&dir)?;
    let next = "0123456789abcdef";
    rebuilt(&site, &dir, next)?;
    let mut second = std::process::Command::new(&executable).arg(port.to_string()).args(["--address", "127.0.0.1"]).current_dir(&dir).spawn()?;
    let limit = std::time::Instant::now() + Duration::from_secs(30);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(second.try_wait()?.is_none(), "the second server stopped");
        assert!(std::time::Instant::now() < limit, "the second server does not listen on {port}");
        std::thread::sleep(Duration::from_millis(100));
    }
    let resumed = (|| -> io::Result<()> {
        reload(chrome)?;
        loaded(chrome, 2)?;
        let now = chrome.evaluate("document.querySelector('meta[name=\"flightsim-build\"]').content")?;
        assert_eq!(now, next, "the page was of build {was}");
        as_before(chrome, &before, &wind_before, "reloaded into another build")
    })();
    let _ = second.kill();
    let _ = second.wait();
    resumed
}
