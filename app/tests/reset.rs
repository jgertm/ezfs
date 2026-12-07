//! A crash far from the runway, a press of the gamepad's View button,
//! and a take-off: one press puts the aircraft on the runway ready to
//! fly, in the pinned headless Chrome.
//!
//! The crash is in San Francisco, 45 km from Palo Alto, where the page
//! starts with the terrain there loaded and none of the runway's: the
//! start on the runway is made on terrain that comes after the press.

use std::io;
use std::time::Duration;

use browser::Chrome;

mod page;

/// A pad at rest that reports itself, and `press(button, value)`, as
/// `gamepad.rs` makes one.
const FAKE_PAD: &str = "
    window.fake = {
        id: 'Fake Pad (STANDARD GAMEPAD Vendor: 2dc8 Product: 6003)',
        index: 0, connected: true, mapping: 'standard', timestamp: 0,
        axes: [0, 0, 0, 0],
        buttons: Array.from({length: 17}, () => ({pressed: false, touched: false, value: 0})),
    };
    window.press = (button, value) => {
        fake.buttons[button] = {pressed: value > 0, touched: value > 0, value};
        fake.timestamp = performance.now();
    };
    window.push = (axis, value) => {
        fake.axes[axis] = value;
        fake.timestamp = performance.now();
    };
    navigator.getGamepads = () => [window.fake, null, null, null];
    true";

/// The time the take-off may take, the page running in real time.
const TAKE_OFF: Duration = Duration::from_secs(90);

const FLIGHT: &str = "JSON.parse(document.body.dataset.flight ?? '{}')";

fn warning(chrome: &mut Chrome) -> io::Result<String> {
    let value = chrome.evaluate("document.getElementById('warning').textContent")?;
    Ok(value.as_str().unwrap_or("").to_string())
}

#[test]
fn one_press_of_view_after_a_crash_and_the_aircraft_takes_off() -> io::Result<()> {
    // Nose down at 20 m over the city.
    let query = format!("lat=37.7793&lon=-122.4193&agl=20&pitch=-60&speed=50&heading=0&{}&{}", page::SCALE, page::DAY);
    let (_server, mut chrome) = page::open(&query)?;
    let chrome = &mut chrome;
    let patience = chrome.patience();
    chrome.wait_for(&format!("{FLIGHT}.crashed === true"), patience)?;
    assert!(warning(chrome)?.starts_with("CRASHED"), "{}", warning(chrome)?);

    // View, once.
    chrome.evaluate(FAKE_PAD)?;
    chrome.wait_for("document.getElementById('pad').textContent === 'Fake Pad'", patience)?;
    chrome.evaluate("press(8, 1)")?;
    chrome.wait_for(&format!("{FLIGHT}.airport === 'KPAO' && {FLIGHT}.crashed === false"), patience)?;
    chrome.evaluate("press(8, 0)")?;

    // On the runway once its terrain is there, on its wheels.
    chrome.wait_for("(w => w === '' || w.startsWith('CRASHED'))(document.getElementById('warning').textContent)", patience)?;
    let rest = page::flight(chrome)?;
    assert_eq!(warning(chrome)?, "", "after one press: {rest}");
    assert_eq!(rest["crashed"], false, "{rest}");
    assert_eq!(rest["parking_brake"], true, "{rest}");
    let height = rest["datum_height"].as_f64().expect("a height");
    assert!((0.0..3.0).contains(&height), "the datum {height} m above the runway: {rest}");

    // Full power, the stick back once it is fast, and away.
    chrome.evaluate("press(5, 1)")?;
    chrome.wait_for(&format!("{FLIGHT}.ground_speed > 28"), TAKE_OFF)?;
    chrome.evaluate("push(1, 0.5)")?;
    let away = chrome.wait_for(&format!("(f => f.crashed || f.datum_height > 15)({FLIGHT}) && {FLIGHT}"), TAKE_OFF)?;
    assert_eq!(away["crashed"], false, "{away}");
    assert!(warning(chrome)?.is_empty() || warning(chrome)? == "STALL", "{}", warning(chrome)?);

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
