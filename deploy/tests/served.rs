//! The public site as released (`//deploy:release_loopback`: the same
//! as `:release` but for where its data is), served by a plain file
//! server (src/serve.rs: the release's files with its `_headers`, and
//! its objects by key from another origin, with CORS), opened on a
//! phone's screen with touch, and flown by a thumb for a few seconds:
//! the layout needs nothing of `//server`'s. Under the release's own
//! Content-Security-Policy, which nothing the page does may break; every
//! file it asks for comes, what it asks for by digest from the data
//! origin; and the web manifest's icons are there, as PNGs.

use std::io;
use std::path::Path;
use std::time::Duration;

use browser::Chrome;
use serde_json::{Value, json};

/// A 6.1-inch phone in landscape, CSS pixels, at its device pixel ratio.
const PHONE: (u32, u32, u32) = (844, 390, 3);
/// The data origin `:release_loopback` was built with.
const DATA_PORT: &str = "47912";

/// Before the page's scripts: every violation of the policy, kept.
const WATCH: &str = "window.ezfsViolations = [];
    document.addEventListener('securitypolicyviolation', e => ezfsViolations.push(`${e.violatedDirective} ${e.blockedURI}`));
    performance.setResourceTimingBufferSize(100000);";

fn touch(chrome: &mut Chrome, kind: &str, at: Option<(f64, f64)>) -> io::Result<()> {
    let points: Vec<Value> = at.into_iter().map(|(x, y)| json!({"id": 1, "x": x, "y": y})).collect();
    chrome.devtools("Input.dispatchTouchEvent", json!({"type": kind, "touchPoints": points})).map(|_| ())
}

#[test]
fn the_release_flies_from_a_plain_file_server_on_a_phone() -> io::Result<()> {
    let here = std::env::current_dir()?;
    let release = here.join(std::env::var("RELEASE").expect("RELEASE is set by the build"));
    let serve = std::env::var("SERVE").expect("SERVE is set by the build");
    let server = gallery::serve(
        Path::new(&serve),
        &["--release", release.to_str().unwrap(), "--site", here.to_str().unwrap(), "--data-port", DATA_PORT],
    )?;
    let mut chrome = Chrome::launch(PHONE.0, PHONE.1, browser::Renderer::of_test()?)?;
    let chrome = &mut chrome;
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({"width": PHONE.0, "height": PHONE.1, "deviceScaleFactor": PHONE.2, "mobile": true,
               "screenWidth": PHONE.0, "screenHeight": PHONE.1,
               "screenOrientation": {"type": "landscapePrimary", "angle": 90}}),
    )?;
    chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    chrome.before_every_page(WATCH)?;
    // In the air over the bay, the page choosing its own fidelity as a
    // phone's does. A date and time: no test depends on when it runs.
    let query = "lat=37.62&lon=-122.30&agl=600&heading=300&speed=55&date=2026-04-20&time=17:30";
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    if let Err(e) = chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience()) {
        let seen = chrome.evaluate("[ezfsViolations, performance.getEntriesByType('resource').filter(e => !(e.responseStatus >= 200 && e.responseStatus < 400)).map(e => [e.name, e.responseStatus]).slice(0, 10)]");
        return Err(io::Error::other(format!("{e}\nviolations and failed fetches: {seen:?}")));
    }

    // A thumb on the stick's pad, pulled to the left: a bank, for 3 s.
    let pad = chrome.evaluate(
        "(() => { const r = document.querySelector('#touch .tpad[data-side=left]').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2, r.width]; })()",
    )?;
    let (x, y, w) = (pad[0].as_f64().unwrap(), pad[1].as_f64().unwrap(), pad[2].as_f64().unwrap());
    let before = chrome.evaluate("JSON.parse(document.body.dataset.flight)")?;
    touch(chrome, "touchStart", Some((x, y)))?;
    touch(chrome, "touchMove", Some((x - w * 0.3, y)))?;
    std::thread::sleep(Duration::from_secs(3));
    touch(chrome, "touchEnd", None)?;
    let after = chrome.evaluate("JSON.parse(document.body.dataset.flight)")?;
    println!("before {before}\nafter  {after}");
    assert_ne!(before, after, "the flight moved");

    // Every file came; what was asked for by digest from the data origin.
    let fetched = chrome.evaluate(
        "performance.getEntriesByType('resource').map(e => [e.name, e.responseStatus ?? 0])",
    )?;
    let fetched = fetched.as_array().cloned().unwrap_or_default();
    let failed: Vec<&Value> = fetched.iter().filter(|e| e[1].as_u64().is_some_and(|s| s >= 400)).collect();
    assert!(failed.is_empty(), "failed: {failed:?}");
    let data = fetched.iter().filter(|e| e[0].as_str().is_some_and(|u| u.contains(&format!(":{DATA_PORT}/")))).count();
    println!("{} files fetched, {data} from the data origin", fetched.len());
    assert!(data > 100, "the data comes from the data origin: {data} files");
    // What the page asks for after it is ready to fly, by its label
    // too: the geoid's tiles and the clouds' noise.
    for late in ["/assets/geoid/tiles/", "/assets/clouds/noise.bin.fspk"] {
        let from_data = |e: &&Value| e[0].as_str().is_some_and(|u| u.contains(&format!(":{DATA_PORT}/")) && u.contains(late));
        assert!(fetched.iter().any(|e| from_data(&e)), "{late}: none from the data origin");
    }

    // The policy held, and the page served with it.
    let violations = chrome.evaluate("ezfsViolations")?;
    assert_eq!(violations, json!([]), "Content-Security-Policy violations");
    let headers = chrome.evaluate(
        "fetch('/', { method: 'HEAD', cache: 'no-store' }).then(r => [r.headers.get('content-security-policy'), r.headers.get('x-ezfs-build'), r.headers.get('x-content-type-options')])",
    )?;
    assert!(headers[0].as_str().is_some_and(|csp| csp.contains("connect-src 'self' http://localhost:47912")), "{headers}");
    assert!(headers[1].as_str().is_some_and(|b| b.len() == 16), "{headers}");
    assert_eq!(headers[2], "nosniff");

    // The manifest's icons: a phone's home screen takes the PNGs.
    let icons = chrome.evaluate(
        "(async () => { const href = document.querySelector('link[rel=manifest]').href; \
           const m = await (await fetch(href)).json(); \
           return Promise.all(m.icons.map(async i => { const r = await fetch(i.src); \
             return [i.src, i.sizes, r.status, r.headers.get('content-type'), (await r.arrayBuffer()).byteLength]; })); })()",
    )?;
    println!("icons {icons}");
    let icons = icons.as_array().cloned().unwrap_or_default();
    for size in ["192x192", "512x512"] {
        assert!(
            icons.iter().any(|i| i[1] == size && i[2] == 200 && i[3] == "image/png" && i[4].as_u64().unwrap_or(0) > 100),
            "a {size} PNG icon: {icons:?}"
        );
    }
    drop(server);
    Ok(())
}
