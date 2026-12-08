//! A lost GPU device (`app/src/recover.rs`): the page stops drawing
//! without a storm of errors, says what was lost to telemetry, and
//! starts again once with half the memory it held, the flight kept, and
//! draws; a device lost again within a minute ends the page with its
//! fatal message. The device is destroyed on purpose three frames into
//! the flight (`lose`), as a browser that takes it away would.

mod page;

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use browser::Chrome;
use serde_json::Value;
use telemetry::{Body, Record};

/// Opens the page with `query` on a server keeping its telemetry in
/// `dir`, counting the page's loads in the tab.
fn open(query: &str, dir: &Path) -> io::Result<(gallery::Server, Chrome)> {
    page::fixed(query);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &["--telemetry-dir", dir.to_str().expect("a path")])?;
    let mut chrome = Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    chrome.before_every_page("sessionStorage.setItem('loads', String(Number(sessionStorage.getItem('loads') ?? 0) + 1));")?;
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    Ok((server, chrome))
}

/// Waits for `expression` to be true in the page, which may be replaced
/// by its reload meanwhile: an evaluation that fails then is asked again.
fn until(chrome: &mut Chrome, expression: &str) -> io::Result<()> {
    let limit = Instant::now() + chrome.patience();
    while Instant::now() < limit {
        if matches!(chrome.evaluate(expression), Ok(Value::Bool(true))) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(io::Error::other(format!("never: {expression}")))
}

/// Every session's records in `dir`, each in the order sent, sessions in
/// the order they began.
fn sessions(dir: &Path) -> Vec<Vec<Record>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    files.sort();
    files
        .iter()
        .map(|file| {
            let mut records: Vec<Record> = std::fs::read_to_string(file).expect("a session").lines().map(|l| Record::from_json(l).expect("a record")).collect();
            records.sort_by_key(|r| r.n);
            records
        })
        .collect()
}

/// What a session said, as (level, text).
fn said(records: &[Record]) -> Vec<(String, String)> {
    records
        .iter()
        .filter_map(|r| match &r.body {
            Body::End(end) => Some(end.messages.iter().map(|m| (m.level.clone(), m.text.clone())).collect::<Vec<_>>()),
            Body::Second(second) => Some(second.messages.iter().map(|m| (m.level.clone(), m.text.clone())).collect()),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn a_lost_device_starts_again_with_half_the_memory_and_draws() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("once");
    let (_server, mut chrome) = open(&format!("telemetry&lose=once&{}&{}", page::COARSE, page::DAY), &dir)?;
    let chrome = &mut chrome;
    // Loaded again, and that page's picture complete.
    until(chrome, "sessionStorage.getItem('loads') === '2' && performance.getEntriesByName('ezfs:complete').length > 0")?;
    let memory: Value = serde_json::from_str(chrome.evaluate("document.body.dataset.memory")?.as_str().unwrap_or("null")).unwrap_or(Value::Null);
    println!("after: {memory}");
    assert_eq!(memory["recovering"], true, "{memory}");
    // Within half of what it held, or as little as it can be: one
    // sample at the least picture (what does not go with the picture,
    // about 115 MiB, is not made smaller).
    let (budget, accounted) = (memory["budget"].as_u64().expect("a budget"), memory["accounted"].as_u64().expect("accounted"));
    assert!(accounted <= budget || memory["samples"] == "1", "{memory}");
    assert!(accounted < 2 * budget, "{memory}");
    // Nothing fatal shown, and it draws.
    assert_eq!(chrome.evaluate("document.querySelector('#status.fatal') === null")?, true);
    page::frames(chrome, 3)?;
    let (_, pixels) = gallery::pixels(&chrome.screenshot_after_recovery()?).map_err(io::Error::other)?;
    let brightness = pixels.iter().flat_map(|p| p.iter().map(|&c| c as f64)).sum::<f64>() / (3 * pixels.len()) as f64;
    assert!(brightness > 10.0, "{brightness}");
    // A picture of it is refused where a picture is compared: it is not the scene's.
    let refused = chrome.screenshot().err().map(|e| e.to_string()).unwrap_or_default();
    assert!(refused.contains("lost its GPU device"), "{refused:?}");
    // The first session ended saying what was lost and that it starts
    // again; the second has no message of a loss and no panic.
    std::thread::sleep(Duration::from_millis(1500));
    let sessions = sessions(&dir);
    assert_eq!(sessions.len(), 2, "{} sessions", sessions.len());
    let first = said(&sessions[0]);
    println!("first: {first:?}");
    assert!(first.iter().any(|(level, text)| level == "lost" && text.contains("the GPU device was lost") && text.contains("starting again within")), "{first:?}");
    let second = said(&sessions[1]);
    assert!(second.iter().all(|(level, _)| level != "lost" && level != "panic"), "{second:?}");
    Ok(())
}

#[test]
fn a_device_lost_again_ends_in_the_message() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("always");
    let (_server, mut chrome) = open(&format!("telemetry&lose=device&{}&{}", page::COARSE, page::DAY), &dir)?;
    let chrome = &mut chrome;
    until(chrome, "sessionStorage.getItem('loads') === '2' && document.querySelector('#status.fatal') !== null")?;
    let shown = chrome.evaluate("document.querySelector('#status.fatal').textContent")?;
    assert!(shown.as_str().is_some_and(|s| s.starts_with("the GPU device was lost")), "{shown}");
    page::fatal_in_view(chrome)?;
    // The page still takes keys without a panic: nothing is left borrowed.
    page::press(chrome, "KeyP")?;
    std::thread::sleep(Duration::from_millis(1500));
    let sessions = sessions(&dir);
    assert_eq!(sessions.len(), 2, "{} sessions", sessions.len());
    let second = said(&sessions[1]);
    println!("second: {second:?}");
    assert!(second.iter().any(|(level, text)| level == "lost" && !text.contains("starting again")), "{second:?}");
    assert!(second.iter().all(|(level, _)| level != "panic" && level != "error"), "{second:?}");
    // And no third load.
    assert_eq!(chrome.evaluate("sessionStorage.getItem('loads')")?, "2");
    Ok(())
}
