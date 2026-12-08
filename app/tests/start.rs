//! A page of one build reloads rather than run with the files of
//! another: README, "One build at a time". After each reload the
//! aircraft stands at the start of Palo Alto's runway 31, its place
//! held to the runway's ends in the build's record.
//!
//! This case needs a browser: the page's build stamp, the server's
//! refusal and the reload are what it tests. It needs the shipped page:
//! the file a page left open fetches next is a menu's.
//! `tests/headless_start.rs` holds where a flight starts without one,
//! and `tests/kept.rs` the page of the next build.

mod page;
mod runway;

use std::io;
use std::path::Path;

use browser::Chrome;
use page::press;
use runway::{WINDOW, assert_at_the_start, builds, loaded};

/// A page of one build never runs with another's files (README, "One
/// build at a time"). A page stamped with a build the server does not
/// serve, as a page loaded during a rebuild is, is refused its code and
/// reloads. A page left open while the site is rebuilt reloads at the
/// next file it fetches. Either way it reloads into the build served,
/// on the runway.
#[test]
fn a_page_of_another_build_reloads_into_the_one_served() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let _server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(WINDOW.0, WINDOW.1, browser::Renderer::of_test()?)?;
    // Counts the page's loads in the tab, and has the first one think
    // itself of an old build.
    chrome.before_every_page(
        "sessionStorage.setItem('loads', String(Number(sessionStorage.getItem('loads') ?? 0) + 1));
         if (sessionStorage.getItem('loads') === '1') {
           new MutationObserver((_, observer) => {
             const meta = document.querySelector('meta[name=\"ezfs-build\"]');
             if (meta) { meta.content = 'old'; observer.disconnect(); }
           }).observe(document, { childList: true, subtree: true });
         }",
    )?;
    chrome.open(&format!("http://localhost:{}/?{}&{}", _server.port, page::COARSE, page::DAY))?;
    loaded(chrome, 2)?;
    let (page, served) = builds(chrome)?;
    assert!(page.as_str().is_some_and(|b| b.len() == 16), "the page has no build: {page}");
    assert_eq!(page, served);
    assert_at_the_start(chrome, "reloaded from an old page")?;

    // The server refuses another build's code, and says which it serves.
    let refused = chrome.evaluate("fetch('/app/app/app.js?build=old').then(r => [r.status, r.headers.get('x-ezfs-build')])")?;
    assert_eq!(refused, serde_json::json!([409, served]));

    // Left open while the site is rebuilt: the next file it fetches,
    // here the aircraft's previews as their menu opens (app/src/pause.rs),
    // is of a build not the page's, and the page reloads then and there.
    // Nothing more is asked of the menu: the page that had it is gone.
    chrome.evaluate(r#"document.querySelector('meta[name="ezfs-build"]').content = 'old'; true"#)?;
    press(chrome, "KeyL")?;
    loaded(chrome, 3)?;
    assert_eq!(builds(chrome)?, (served.clone(), served));
    assert_at_the_start(chrome, "reloaded from a page left open across a rebuild")?;
    Ok(())
}
