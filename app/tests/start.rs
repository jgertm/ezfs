//! A page of one build reloads rather than run with the files of
//! another: README, "One build at a time". After each reload the
//! aircraft stands at the start of Palo Alto's runway 31, its place
//! held to the runway's ends in the build's record.
//!
//! These cases need a browser: the page's build stamp, the server's
//! refusal, the browser's cache and the reload are what they test.
//! `tests/headless_start.rs` holds where a flight starts without one.

mod page;

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use page::{flight, press};
use serde_json::Value;
use session::airport::Airport;

/// A MacBook's window, CSS pixels.
const WINDOW: (u32, u32) = (2000, 1143);

/// WGS 84's semi-major axis, m, and first eccentricity squared (NIMA
/// TR8350.2, table 3.1 and 3.3).
const A: f64 = 6_378_137.0;
const E2: f64 = 6.694_379_990_14e-3;

/// How far the flight starts down the runway from its end, m.
const DOWN_THE_RUNWAY: f64 = 30.0;

/// Palo Alto as the build has it: what the page fetches.
fn record() -> Airport {
    let path = "assets/airports/kpao.runways.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Airport::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// North and east of `from` to `(lat, lon)`, m, degrees in: on the plane
/// that touches the ellipsoid there, by its radii of curvature, which
/// over a runway's length is right to well under a centimetre.
fn north_east(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let phi = from.0.to_radians();
    let w = (1.0 - E2 * phi.sin().powi(2)).sqrt();
    let meridian = A * (1.0 - E2) / w.powi(3);
    let normal = A / w;
    ((to.0 - from.0).to_radians() * meridian, (to.1 - from.1).to_radians() * normal * phi.cos())
}

/// Where the page says the aircraft is: down runway 31 from its end and
/// to the right of its centreline, m, and its heading off the runway's,
/// degrees.
fn on_runway_31(chrome: &mut Chrome) -> io::Result<(f64, f64, f64)> {
    let airport = record();
    let runway = &airport.runways[0];
    let [end_13, end_31] = [&runway.ends[0], &runway.ends[1]];
    assert_eq!((end_13.id.as_str(), end_31.id.as_str()), ("13", "31"));
    let start = (end_31.lat, end_31.lon);
    let (n, e) = north_east(start, (end_13.lat, end_13.lon));
    let length = n.hypot(e);
    let (along_n, along_e) = (n / length, e / length);
    let shown = flight(chrome)?;
    let at = (shown["lat"].as_f64().unwrap_or(f64::NAN), shown["lon"].as_f64().unwrap_or(f64::NAN));
    let (n, e) = north_east(start, at);
    let down = n * along_n + e * along_e;
    let right = e * along_n - n * along_e;
    let heading = along_e.atan2(along_n).to_degrees();
    let off = (shown["heading"].as_f64().unwrap_or(f64::NAN) - heading + 540.0).rem_euclid(360.0) - 180.0;
    Ok((down, right, off))
}

/// Holds the aircraft to the start: on the centreline within a metre,
/// and so on the runway's pavement, 30 m from the end, pointing down it,
/// standing, the parking brake set and shown.
fn assert_at_the_start(chrome: &mut Chrome, when: &str) -> io::Result<()> {
    let (down, right, off) = on_runway_31(chrome)?;
    let shown = flight(chrome)?;
    let width = record().runways[0].width;
    assert!(right.abs() < 1.0, "{when}: {right:.2} m right of the centreline ({shown})");
    assert!(right.abs() < width / 2.0, "{when}: off the pavement");
    assert!((down - DOWN_THE_RUNWAY).abs() < 1.0, "{when}: {down:.2} m down the runway ({shown})");
    assert!(off.abs() < 0.5, "{when}: pointing {off:.2}° off the runway ({shown})");
    assert!(shown["ground_speed"].as_f64().unwrap_or(f64::NAN) < 0.1, "{when}: moving ({shown})");
    assert_eq!(shown["parking_brake"], Value::Bool(true), "{when}: the parking brake is off");
    let brakes = chrome.evaluate("document.getElementById('brake').textContent")?;
    // The value is drawn by the shared GPU HUD. Check its amber B glyph
    // in the rendered canvas, replacing the former DOM visibility check.
    let (width,pixels)=gallery::pixels(&chrome.screenshot()?).map_err(io::Error::other)?;
    let height=pixels.len()/width;
    let scale=(height as f64/800.0).clamp(0.65,1.5);
    let (x,y)=((24.0*scale+0.7*scale) as usize,(height as f64-117.0*scale+0.7*scale) as usize);
    let lit = (y..y + (12.0*scale) as usize).any(|row|
        pixels[row*width+x..row*width+x+(8.0*scale) as usize].iter()
            .any(|p| p[0]>240 && (160..210).contains(&p[1]) && (60..110).contains(&p[2])));
    assert!(lit, "{when}: GPU brake glyph missing at {x},{y}");
    assert_eq!(brakes, "BRAKES", "{when}: the brakes are not shown");
    Ok(())
}

/// Waits for the page to have been loaded `loads` times in the tab, as
/// the script `count_loads` counts them, and to have drawn its picture.
fn loaded(chrome: &mut Chrome, loads: u32) -> io::Result<()> {
    let limit = std::time::Instant::now() + chrome.patience();
    let expression = format!("sessionStorage.getItem('loads') === '{loads}' && performance.getEntriesByName('ezfs:complete').length > 0");
    while std::time::Instant::now() < limit {
        if matches!(chrome.evaluate(&expression), Ok(Value::Bool(true))) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(io::Error::other(format!("the page was not loaded {loads} times")))
}

/// The build the page is, and the build the server serves.
fn builds(chrome: &mut Chrome) -> io::Result<(Value, Value)> {
    let page = chrome.evaluate(r#"document.querySelector('meta[name="ezfs-build"]').content"#)?;
    let served = chrome.evaluate("fetch('/', {method: 'HEAD', cache: 'no-store'}).then(r => r.headers.get('x-ezfs-build'))")?;
    Ok((page, served))
}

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

/// The site as another build of it: a tree of links to the server's
/// own files in `dir`, with the page and the build's id rewritten to
/// `id`. What a rebuild leaves when only the code changed: the tiles
/// and their digests are the same.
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
        assert_at_the_start(chrome, "the next build, with the browser's kept tiles")
    })();
    let _ = second.kill();
    let _ = second.wait();
    flown
}
