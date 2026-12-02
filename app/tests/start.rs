//! Where the page starts a flight, opened as a pilot opens it: the dev
//! server's page (`//server`, with hot reload, as `tools/ibazel run
//! //server` serves it), no settings in its address, a laptop's window.
//!
//! The aircraft stands on the centreline of Palo Alto's runway 31, 30 m
//! from its end, pointing down it, its parking brake set: when the page
//! has loaded, a few seconds later, after the 1 key, and after another
//! aircraft is chosen. Its place is held to the runway's ends in the
//! build's record, worked out here on the ellipsoid, not by the page's
//! own `session::airport::Site`.
//!
//! And a flight carried across a reload from a build whose runway was
//! elsewhere is not carried onto this one. A pilot's tab, open while the
//! dev server rebuilt, started 35 m off the centreline on the grass,
//! with no parking brake, pointing 318: the start of the runway as
//! OurAirports had it, which the page had carried from reload to reload
//! since (`session::snapshot`).
//!
//! And a page of one build reloads rather than run with the files of
//! another: README, "One build at a time".

mod page;

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use page::{flight, press};
use serde_json::Value;
use session::airport::{Airport, End, Runway};
use session::flight::Flight;
use sim::{Aircraft, Earth};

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

/// The simulation's clock, s.
fn utc(chrome: &mut Chrome) -> io::Result<f64> {
    Ok(flight(chrome)?["utc"].as_f64().unwrap_or(f64::NAN))
}

/// Lets the flight run `seconds` of its own time.
fn run_for(chrome: &mut Chrome, seconds: f64) -> io::Result<()> {
    let until = utc(chrome)? + seconds;
    chrome.wait_for(&format!("JSON.parse(document.body.dataset.flight).utc > {until}"), Duration::from_secs(300))?;
    Ok(())
}

/// Waits for a page just opened or reloaded to have its world complete
/// (the page's `complete` mark): the ground is in, and the flight under
/// way. Not for its exposure to have settled too, which says nothing of
/// where the aircraft is and, opened at night, takes the eye's time.
fn settled(chrome: &mut Chrome) -> io::Result<()> {
    chrome.wait_for("performance.getEntriesByName('flightsim:complete').length > 0", chrome.patience())?;
    Ok(())
}

/// The ground about Palo Alto's runway as heights above the ellipsoid:
/// a few metres above mean sea level, which EGM2008 puts 32 m below it.
fn about_palo_alto(_lat: f64, _lon: f64) -> f64 {
    -30.0
}

/// A flight started at the start of runway 31 of `airport`, by this
/// build's rule.
fn c172() -> Aircraft {
    let path = "assets/aircraft/c172sp/flight.json";
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    Aircraft::from_json(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn started_at(airport: &Airport) -> Flight {
    let ac = c172();
    let earth = Earth { ground: &about_palo_alto, sea_level: &about_palo_alto, ..Earth::SMOOTH };
    Flight::on_runway(&ac, &earth, &airport.site("31").expect("runway 31"))
}

/// Palo Alto as the page had it before the FAA's record: runway 31's
/// end as OurAirports put it, some 40 m east.
fn ourairports() -> Airport {
    let end = |id: &str, lat, lon| End { id: id.into(), lat, lon, displaced: 0.0 };
    Airport {
        runways: vec![Runway {
            width: 21.0,
            ends: [end("13", 37.463_798_52, -122.117_996_2), end("31", 37.458_499_91, -122.111_999_5)],
        }],
        ..record()
    }
}

/// Reloads the page at its bare address, as the dev server's reload
/// does, with `json` in the tab's session storage under `key`: put
/// there as the page goes, after the page has written its own flight
/// there (`resume`), its listener being the later.
fn reload_with(chrome: &mut Chrome, key: &str, json: &str) -> io::Result<()> {
    chrome.evaluate(&format!(
        "window.before_reload = true; history.replaceState(null, '', '/'); \
         addEventListener('pagehide', () => sessionStorage.setItem({key:?}, {json:?})); \
         setTimeout(() => location.reload(), 0); true"
    ))?;
    // The old page says it is complete until the new one replaces it; and
    // while one replaces the other there may be no page to ask.
    let limit = std::time::Instant::now() + chrome.patience();
    while std::time::Instant::now() < limit {
        let new = chrome.evaluate("window.before_reload === undefined && performance.getEntriesByName('flightsim:complete').length > 0");
        if matches!(new, Ok(Value::Bool(true))) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(io::Error::other("the page did not load again"))
}

#[test]
fn the_page_starts_on_the_centreline_of_runway_31() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let _server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(WINDOW.0, WINDOW.1, browser::Renderer::of_test()?)?;
    // As a pilot opens it, but at a time of its own (`page::NIGHT`):
    // at night, the aircraft's lights on as a start has them (both
    // switches, app/src/start.rs), their beacon and strobes
    // flashing, the live picture settles, its exposure caught up with
    // it; and by day, set in the same page.
    chrome.open(&format!("http://localhost:{}/?{}&{}", _server.port, page::SCALE, page::NIGHT))?;
    settled(chrome)?;
    assert_eq!(chrome.evaluate("location.search")?, format!("?{}&{}", page::SCALE, page::NIGHT));
    chrome.wait_for("document.body.dataset.settled === 'true'", chrome.patience())?;
    chrome.evaluate(&format!("window.flightsimScene('?{}&{}')", page::SCALE, page::DAY))?;
    chrome.wait_for("document.body.dataset.settled === 'true'", chrome.patience())?;
    assert_eq!(chrome.evaluate("document.getElementById('camera').textContent")?, "chase");
    assert_at_the_start(chrome, "loaded")?;
    run_for(chrome, 5.0)?;
    assert_at_the_start(chrome, "five seconds on")?;

    // Off on final, and back.
    page::restart(chrome,true)?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).datum_height > 100", Duration::from_secs(300))?;
    page::restart(chrome,false)?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).datum_height < 5", Duration::from_secs(300))?;
    run_for(chrome, 3.0)?;
    assert_at_the_start(chrome, "after 1")?;

    // Another aircraft starts where the first did.
    press(chrome, "KeyL")?;
    // The menu as a pilot sees it, with its pictures, kept with the
    // test's outputs (bazel-testlogs/app/start_test/test.outputs) to look at.
    page::pause_thumbnails(chrome)?;
    if let Ok(dir) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&dir).join("aircraft_menu.png"), chrome.screenshot()?)?;
    }
    page::pause_aircraft(chrome,"pc21")?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight).aircraft === 'Pilatus PC-21'", Duration::from_secs(300))?;
    run_for(chrome, 3.0)?;
    assert_at_the_start(chrome, "in the PC-21")?;

    // A tab that has carried its flight across reloads since the runway
    // was OurAirports': as the page saved it then, the flight alone, and
    // as it saves it now, with the airport it was flown at.
    let old = started_at(&ourairports());
    reload_with(chrome, "flightsim.flight.v6", &serde_json::to_string(&old)?)?;
    assert_at_the_start(chrome, "reloaded with a snapshot of the old start")?;
    // A snapshot of the page at its bare address, as the reload has it,
    // of the same aircraft: of the same flight but for the runway.
    let (ac, before) = (c172(), ourairports());
    let page = session::snapshot::Page { settings: "", aircraft: "c172sp", strips: ac.strips.len(), contacts: ac.contacts.len(), airport: &before };
    let saved = session::snapshot::save(&old, &page).expect("a snapshot");
    reload_with(chrome, session::snapshot::KEY, &saved)?;
    assert_at_the_start(chrome, "reloaded with a snapshot at the old runway")?;

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}

/// Waits for the page to have been loaded `loads` times in the tab, as
/// the script `count_loads` counts them, and to have drawn its picture.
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

/// The build the page is, and the build the server serves.
fn builds(chrome: &mut Chrome) -> io::Result<(Value, Value)> {
    let page = chrome.evaluate(r#"document.querySelector('meta[name="flightsim-build"]').content"#)?;
    let served = chrome.evaluate("fetch('/', {method: 'HEAD', cache: 'no-store'}).then(r => r.headers.get('x-flightsim-build'))")?;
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
             const meta = document.querySelector('meta[name=\"flightsim-build\"]');
             if (meta) { meta.content = 'old'; observer.disconnect(); }
           }).observe(document, { childList: true, subtree: true });
         }",
    )?;
    chrome.open(&format!("http://localhost:{}/?{}&{}", _server.port, page::SCALE, page::DAY))?;
    loaded(chrome, 2)?;
    let (page, served) = builds(chrome)?;
    assert!(page.as_str().is_some_and(|b| b.len() == 16), "the page has no build: {page}");
    assert_eq!(page, served);
    assert_at_the_start(chrome, "reloaded from an old page")?;

    // The server refuses another build's code, and says which it serves.
    let refused = chrome.evaluate("fetch('/app/app/app.js?build=old').then(r => [r.status, r.headers.get('x-flightsim-build')])")?;
    assert_eq!(refused, serde_json::json!([409, served]));

    // Left open while the site is rebuilt: the next file it fetches,
    // here the PC-21's flight model, is of a build not the page's.
    chrome.evaluate(r#"document.querySelector('meta[name="flightsim-build"]').content = 'old'; true"#)?;
    press(chrome, "KeyL")?;
    page::pause_action(chrome,"aircraft","pc21")?;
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
    let address = format!("http://localhost:{port}/?{}&{}", page::SCALE, page::DAY);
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
               .map(e => fetch(e.name).then(r => r.headers.get('x-flightsim-build'))))",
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

/// Every file the page has asked for since its record was cleared, with
/// what the server answered, that was not answered with success.
fn failed_requests(chrome: &mut Chrome) -> io::Result<Value> {
    chrome.evaluate(
        "performance.getEntriesByType('resource')
           .filter(e => !(e.responseStatus >= 200 && e.responseStatus < 400))
           .map(e => [e.name, e.responseStatus])",
    )
}

/// Switching aircraft on the dev server, as a pilot does from the
/// chooser: the 172, the PC-21 and the 172 again. Every file the page
/// asks for on the way is served, its pictures are the small ones the
/// build makes, and each aircraft flies, on the runway.
#[test]
fn switching_aircraft_and_back() -> io::Result<()> {
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let _server = gallery::serve(Path::new(&server), &[])?;
    let chrome = &mut Chrome::launch(WINDOW.0, WINDOW.1, browser::Renderer::of_test()?)?;
    chrome.open(&format!("http://localhost:{}/?{}&{}", _server.port, page::SCALE, page::DAY))?;
    settled(chrome)?;
    assert_eq!(failed_requests(chrome)?, serde_json::json!([]), "loading the page");
    chrome.evaluate("performance.clearResourceTimings(); performance.setResourceTimingBufferSize(100000); true")?;

    for (id, name) in [("pc21", "Pilatus PC-21"), ("c172sp", "Cessna 172S Skyhawk SP")] {
        press(chrome, "KeyL")?;
        page::pause_thumbnails(chrome)?;
        let pictures = chrome.evaluate("Object.values(JSON.parse(document.body.dataset.pause).previews)")?;
        assert_eq!(pictures, serde_json::json!([[240, 144], [240, 144]]));
        page::pause_aircraft(chrome,id)?;
        chrome.wait_for(&format!("JSON.parse(document.body.dataset.flight).aircraft === '{name}'"), Duration::from_secs(300))?;
        run_for(chrome, 2.0)?;
        assert_at_the_start(chrome, &format!("switched to {id}"))?;
        assert_eq!(failed_requests(chrome)?, serde_json::json!([]), "switching to {id}");
    }
    let asked = chrome.evaluate("performance.getEntriesByType('resource').map(e => new URL(e.name).pathname)")?;
    for path in ["/assets/aircraft/pc21/flight.json", "/assets/aircraft/pc21/pc21.glb", "/assets/aircraft/c172sp/flight.json"] {
        assert!(asked.as_array().is_some_and(|a| a.iter().any(|p| p == path)), "{path} was not fetched: {asked}");
    }
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
