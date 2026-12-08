//! The start of a flight as a browser test holds it: the aircraft on
//! Palo Alto's runway 31, the page's loads counted in the tab, and the
//! build the page is and the build served. For `start.rs` and `kept.rs`.

use std::io;
use std::time::Duration;

use browser::Chrome;
use serde_json::Value;
use session::airport::Airport;

use crate::page::flight;

/// A MacBook's window, CSS pixels.
pub const WINDOW: (u32, u32) = (2000, 1143);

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
/// standing, the parking brake set.
pub fn assert_on_the_runway(chrome: &mut Chrome, when: &str) -> io::Result<()> {
    let (down, right, off) = on_runway_31(chrome)?;
    let shown = flight(chrome)?;
    let width = record().runways[0].width;
    assert!(right.abs() < 1.0, "{when}: {right:.2} m right of the centreline ({shown})");
    assert!(right.abs() < width / 2.0, "{when}: off the pavement");
    assert!((down - DOWN_THE_RUNWAY).abs() < 1.0, "{when}: {down:.2} m down the runway ({shown})");
    assert!(off.abs() < 0.5, "{when}: pointing {off:.2}° off the runway ({shown})");
    assert!(shown["ground_speed"].as_f64().unwrap_or(f64::NAN) < 0.1, "{when}: moving ({shown})");
    assert_eq!(shown["parking_brake"], Value::Bool(true), "{when}: the parking brake is off");
    Ok(())
}

/// `assert_on_the_runway`, and the parking brake shown: the shipped
/// page draws it, the lifecycle page does not.
pub fn assert_at_the_start(chrome: &mut Chrome, when: &str) -> io::Result<()> {
    assert_on_the_runway(chrome, when)?;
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
pub fn loaded(chrome: &mut Chrome, loads: u32) -> io::Result<()> {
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
pub fn builds(chrome: &mut Chrome) -> io::Result<(Value, Value)> {
    let page = chrome.evaluate(r#"document.querySelector('meta[name="ezfs-build"]').content"#)?;
    let served = chrome.evaluate("fetch('/', {method: 'HEAD', cache: 'no-store'}).then(r => r.headers.get('x-ezfs-build'))")?;
    Ok((page, served))
}
