//! A page of the next build flies with the tiles the browser kept from
//! the last: README, "One build at a time". It needs a browser: the
//! browser's cache is what it tests. It reads no menu, so it starts the
//! lifecycle page (`app/src/stage/README.md`).

mod page;
mod runway;

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use runway::{WINDOW, assert_on_the_runway, builds, loaded};

/// Where the lifecycle page and its build's id are in the site
/// (`//server:lifecycle`).
const PAGE: &str = "web/lifecycle";

/// The site as another build of it: a tree of links to the server's
/// own files in `dir`, with the page and the build's id rewritten to
/// `id`. What a rebuild leaves when only the code changed: the tiles
/// and their digests are the same.
fn rebuilt(site: &Path, dir: &Path, id: &str) -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let was = std::fs::read_to_string(site.join(PAGE).join("build.txt"))?.trim().to_string();
    // Links at each level down to the page's directory.
    let mut level = std::path::PathBuf::new();
    for part in Path::new(PAGE).components() {
        for entry in std::fs::read_dir(site.join(&level))? {
            let entry = entry?;
            if entry.file_name() != part.as_os_str() {
                symlink(entry.path().canonicalize()?, dir.join(&level).join(entry.file_name()))?;
            }
        }
        level.push(part);
        std::fs::create_dir(dir.join(&level))?;
    }
    for entry in std::fs::read_dir(site.join(PAGE))? {
        let entry = entry?;
        let to = dir.join(PAGE).join(entry.file_name());
        match entry.file_name().to_str() {
            Some("build.txt") => std::fs::write(to, format!("{id}\n"))?,
            Some("index.html") => {
                let page = std::fs::read_to_string(entry.path())?;
                assert!(page.contains(&was), "the page is not stamped with its build, {was}");
                std::fs::write(to, page.replace(&was, id))?
            }
            _ => symlink(entry.path().canonicalize()?, to)?,
        }
    }
    Ok(())
}

/// A browser that flew the last build flies the next. The tiles it
/// kept come from its cache with the header of the build that first
/// served them; the page of the new build takes them, being asked for
/// by their digests, and does not take itself for a page left open
/// across a rebuild. It did: every kept tile reloaded the page, which
/// found the same tile again, and the page of a new build loaded over
/// and over (2026-11-29, the dev server in a browser used the day
/// before).
#[test]
fn a_page_of_the_next_build_flies_with_the_tiles_the_browser_kept() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let first = gallery::serve(Path::new(&server), &[])?;
    let port = first.port;
    let chrome = &mut Chrome::launch(WINDOW.0, WINDOW.1, browser::Renderer::of_test()?)?;
    chrome.before_every_page("sessionStorage.setItem('loads', String(Number(sessionStorage.getItem('loads') ?? 0) + 1));")?;
    let address = format!("http://localhost:{port}/?{}&{}", page::COARSE, page::DAY);
    chrome.open(&address)?;
    loaded(chrome, 1)?;
    let (was, _) = builds(chrome)?;

    // The same site as another build, at the same address.
    drop(first);
    let executable = Path::new(&server).canonicalize()?;
    // The site is the server's own runfiles where it has them, as
    // `gallery::serve` finds it, and this test's otherwise.
    let mut site = executable.clone().into_os_string();
    site.push(".runfiles/_main");
    let site = if Path::new(&site).is_dir() { std::path::PathBuf::from(site) } else { std::env::current_dir()? };
    let dir = Path::new(&std::env::var("TEST_TMPDIR").expect("TEST_TMPDIR is set by Bazel")).join("rebuilt");
    std::fs::create_dir(&dir)?;
    let next = "0123456789abcdef";
    rebuilt(&site, &dir, next)?;
    let mut second = std::process::Command::new(&executable)
        .arg(port.to_string())
        .args(["--address", "127.0.0.1"])
        .current_dir(&dir)
        .spawn()?;
    let limit = std::time::Instant::now() + Duration::from_secs(30);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(second.try_wait()?.is_none(), "the second server stopped");
        assert!(std::time::Instant::now() < limit, "the second server does not listen on {port}");
        std::thread::sleep(Duration::from_millis(100));
    }

    let flown = (|| -> io::Result<()> {
        chrome.open(&address)?;
        loaded(chrome, 2)?;
        assert_eq!(builds(chrome)?, (serde_json::json!(next), serde_json::json!(next)), "the page was of build {was}");
        // The browser did keep tiles, and gave them back with the old
        // build's header: otherwise this tests nothing.
        let kept = chrome.evaluate(
            "Promise.all(performance.getEntriesByType('resource')
               .filter(e => e.name.includes('?v=') && e.transferSize === 0).slice(0, 8)
               .map(e => fetch(e.name).then(r => r.headers.get('x-ezfs-build'))))",
        )?;
        let kept: Vec<String> = serde_json::from_value(kept).map_err(io::Error::other)?;
        assert!(!kept.is_empty(), "no tile came from the browser's cache");
        assert!(kept.iter().all(|build| Some(build.as_str()) == was.as_str()), "the kept tiles say builds {kept:?}, not {was}");
        // And it stays: no reload follows as more tiles come.
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(chrome.evaluate("sessionStorage.getItem('loads')")?, serde_json::json!("2"), "the page loaded again");
        assert_on_the_runway(chrome, "the next build, with the browser's kept tiles")
    })();
    let _ = second.kill();
    let _ = second.wait();
    flown
}
