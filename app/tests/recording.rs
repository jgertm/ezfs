//! A recorded flight opened in the page: the file input of the browser,
//! which the pause menu's row opens, and the file kept in the tab for the
//! page that flies it. A link opens one that the page fetches. Only a
//! browser has these; how it flies is
//! `headless_recording.rs`'s.

// Each browser test uses some of the page's helpers.
#[allow(dead_code)]
mod page;

use std::io;

use page::{flight, press};
use serde_json::{Value, json};

/// Little to draw: no test here looks at the picture.
const PLAIN: &str = "pixels=320x200&samples=1&terrain=flat&water=flat&landmarks=off&buildings=none&roads=off&lamps=off&shadows=off&casters=off&pavement=off";

/// 2026-06-21 17:00 UTC.
const BEGINS: f64 = 1_782_061_200.0;

/// A Skyhawk's flight straight north over the Bay at 50 m/s, 900 m up.
fn trace() -> String {
    let reports: Vec<Value> = (0..200).map(|n| json!([4 * n, 37.5 + 0.0018 * n as f64, -122.2, 3000, 97.2, 0.0, 0, 0, null, "adsb_icao", 2950])).collect();
    json!({"icao": "abcdef", "t": "C172", "timestamp": BEGINS, "trace": reports}).to_string()
}

#[test]
fn a_recording_is_opened_from_the_menu_and_by_default_none_is_fetched() -> io::Result<()> {
    let program = std::env::var("SERVER").expect("SERVER is set by the build");
    // A server that fetches has the trace of a link too, so it asks no other.
    let traces = std::path::PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("traces");
    std::fs::create_dir_all(&traces)?;
    let mut packed = flate2::write::GzEncoder::new(std::fs::File::create(traces.join("abcdef-20625.json.gz"))?, flate2::Compression::fast());
    std::io::Write::write_all(&mut packed, trace().as_bytes())?;
    packed.finish()?;
    let server = gallery::serve(std::path::Path::new(&program), &["--fetch-recordings", "--traces-dir", traces.to_str().expect("a path"), "--traces-from", "http://127.0.0.1:1"])?;
    let chrome = &mut browser::Chrome::launch(640, 480)?;
    // By a link, in weather that the address says.
    let link = "https%3A%2F%2Fglobe.example.org%2F%3Ficao%3Dabcdef%26showTrace%3D2026-06-21%26timestamp%3D1782061500";
    chrome.open(&format!("http://localhost:{}/?stepped&sound=off&{PLAIN}&{}&wind=300,12&adsb={link}", server.port, page::COARSE))?;
    chrome.wait_for("location.search.includes('trace=abcdef-1782061500') && !!document.body?.dataset.flight", chrome.patience())?;
    let now = flight(chrome)?;
    assert_eq!(now["autopilot"], true, "{now}");
    assert_eq!(chrome.evaluate("location.search.includes('adsb=')")?, Value::Bool(false));

    // By a file, from the menu of a server as it is by default.
    let server = gallery::serve(std::path::Path::new(&program), &[])?;
    chrome.before_every_page("performance.setResourceTimingBufferSize(100000)")?;
    chrome.open(&format!("http://localhost:{}/?stepped&sound=off&{PLAIN}&{}&{}", server.port, page::COARSE, page::DAY))?;
    chrome.wait_for("!!document.body?.dataset.flight", chrome.patience())?;
    // The browser shows its dialog only for something the player did.
    chrome.evaluate("HTMLInputElement.prototype.click = function() { window.asked = this; window.active = navigator.userActivation.isActive }; true")?;
    press(chrome, "Escape")?;
    chrome.wait_for("document.body.dataset.menu === 'Paused'", chrome.patience())?;
    assert_eq!(chrome.evaluate("document.body.innerText.toLowerCase().includes('ads-b')")?, Value::Bool(false));
    page::focus_row(chrome, "Open recorded flight")?;
    press(chrome, "Enter")?;
    chrome.wait_for("window.asked?.type === 'file' && window.active", chrome.patience())?;
    let file = serde_json::to_string(&trace())?;
    chrome.evaluate(&format!(
        "(() => {{ const files = new DataTransfer(); files.items.add(new File([{file}], 'trace_full_abcdef.json')); asked.files = files.files; asked.dispatchEvent(new Event('change')); return true }})()"
    ))?;

    let flies = "location.search.includes('trace=abcdef-1782061200') && !window.asked && !!document.body?.dataset.flight";
    // While one page takes the place of another there is none to ask.
    let limit = std::time::Instant::now() + chrome.patience();
    while !matches!(chrome.evaluate(flies), Ok(Value::Bool(true))) {
        assert!(std::time::Instant::now() < limit, "the recording is not flown: {:?}", chrome.evaluate("document.body.innerText"));
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let now = flight(chrome)?;
    assert_eq!(now["autopilot"], true, "{now}");
    assert!((now["lon"].as_f64().unwrap() + 122.2).abs() < 1e-4 && now["utc"].as_f64().unwrap() - BEGINS < 60.0, "{now}");
    // Nothing but the site's own files was asked for.
    let elsewhere = "performance.getEntriesByType('resource').map(e => e.name).filter(url => !url.startsWith(location.origin + '/') && !url.startsWith('blob:') && !url.startsWith('data:') || url.includes('/adsb'))";
    assert_eq!(chrome.evaluate(elsewhere)?, json!([]));
    assert!(chrome.evaluate("performance.getEntriesByType('resource').length")?.as_u64() > Some(10));
    assert!(chrome.evaluate("location.search.includes('sound=off') && location.search.includes('date=2026-06-21')")?.as_bool() == Some(true));
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");

    // The address of a flight that was fetched, on a device without it.
    chrome.open(&format!("http://localhost:{}/?{PLAIN}&trace=71be20-1720081992&date=2024-07-04&time=08:33:12", server.port))?;
    chrome.wait_for("document.body?.innerText.includes('This device does not have the recording')", chrome.patience())?;
    Ok(())
}
