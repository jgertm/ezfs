//! The watchdog (web/watchdog.js, `beacon::watch`): a page whose thread
//! is held for seconds (`freeze`, once its picture is complete) is said
//! by the watchdog's worker to have stopped, a stage `hung` begun, and
//! to go on again, the stage ended; and not before.

mod page;

use std::io;
use std::path::{Path, PathBuf};

use browser::Chrome;
use telemetry::{Body, Phase, Record};

#[test]
fn a_held_page_is_said_to_have_stopped() -> io::Result<()> {
    let dir = PathBuf::from(std::env::var("TEST_TMPDIR").expect("run by bazel")).join("telemetry");
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let served = gallery::serve(Path::new(&server), &["--telemetry-dir", dir.to_str().expect("a path")])?;
    let chrome = &mut Chrome::launch(1280, 720, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/?telemetry&freeze=7&{}&{}", served.port, page::COARSE, page::DAY))?;
    chrome.wait_for("performance.getEntriesByName('ezfs:complete').length > 0", chrome.patience())?;
    // Held 7 s from complete; the worker speaks after 5 s, then again
    // once the beats come back.
    chrome.evaluate("new Promise(done => setTimeout(() => done(true), 3000))")?;
    let file = std::fs::read_dir(&dir)?.flatten().map(|e| e.path()).next().expect("a session");
    let records: Vec<Record> = std::fs::read_to_string(&file)?.lines().map(|l| Record::from_json(l).expect("a record")).collect();
    let hung: Vec<(Phase, String)> = records
        .iter()
        .filter_map(|r| match &r.body {
            Body::Stage(s) if s.name == "hung" => Some((s.phase, s.detail.clone())),
            _ => None,
        })
        .collect();
    println!("{hung:?}");
    assert_eq!(hung.iter().map(|h| h.0).collect::<Vec<_>>(), [Phase::Began, Phase::Ended], "{hung:?}");
    assert!(records.iter().any(|r| matches!(&r.body, Body::Stage(s) if s.name == "watchdog")), "the watchdog said it listens");
    assert!(hung[0].1.contains("complete"), "what it was doing: {}", hung[0].1);
    Ok(())
}
