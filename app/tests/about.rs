//! The About page names the build served, the repository's issues
//! (about/defs.bzl), the Deck's page and the Credits.
//!
//! A browser test: the page is a document its own script fills in. The
//! pause menu's About row is checked without one
//! (`headless_pause.rs`).

use std::io;
use std::time::Duration;

use browser::Chrome;

#[test]
fn the_about_page_names_the_build_and_its_links() -> io::Result<()> {
    let server = gallery::serve(std::path::Path::new(&std::env::var("SERVER").unwrap()), &[])?;
    let mut c = Chrome::launch(640, 480, browser::Renderer::of_test()?)?;
    c.open(&format!("http://localhost:{}/about/", server.port))?;
    // Asked while the page is still loading too: until it has a body
    // every part may be missing, which must read as not yet, not throw
    // (a wait whose expression throws fails at once).
    c.wait_for("document.body?.dataset.credits > 0 && (document.getElementById('build')?.textContent ?? '…') !== '…'", Duration::from_secs(30))?;
    let build = c.evaluate("fetch('/web/build.txt').then(r=>r.text()).then(t=>t.trim())")?;
    assert_eq!(c.evaluate("document.getElementById('build').textContent")?, build);
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(std::path::Path::new(&dir).join("about.png"), c.screenshot()?)?;
    }
    let repository = std::env::var("REPOSITORY").unwrap();
    assert_eq!(c.evaluate("document.getElementById('issues').href")?, format!("{repository}/issues"));
    assert_eq!(c.evaluate("new URL(document.getElementById('deck').href).pathname")?, "/deck/");
    assert_eq!(c.evaluate("document.querySelector('#sources a')?.textContent")?, "Departure Mono / Helena Zhang / SIL OFL 1.1");
    Ok(())
}
