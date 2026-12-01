//! The keyboard reaches the flight in the real page, in the pinned
//! headless Chrome: a key the browser reports moves its control, a
//! command key does what it says, and the page's frames fly the aircraft
//! with them, from the default start down the runway.
//!
//! Only the wiring is shown here, in a few seconds of flight. Whole
//! take-offs through the same bindings and the same frame step are flown
//! without a browser, in `//session:takeoff_test`.
//!
//! Keys are pressed through the DevTools protocol, as a keyboard would
//! press them, and what happens is read off the page: the control
//! positions from the body's `data-controls`, speed and engine speed
//! from the instrument readouts. The page is opened with `stepped`, so
//! the flight moves a tenth of a second for each step asked of it,
//! whatever draws it and however busy the machine is.

use std::io;

mod page;
use page::{control, held, open, press, readout, step, text, until};

#[test]
fn the_keyboard_flies_the_page() -> io::Result<()> {
    let (_server, mut chrome) = open(&format!("still&stepped&{}", page::DAY))?;
    let chrome = &mut chrome;

    // Standing on the runway with the engine idling.
    until(chrome, "document.getElementById('rpm').textContent > 0", 100)?;
    // Over the ground: the airspeed reads the page's default breeze.
    assert!(readout(chrome, "gs")? < 3.0, "moving before the throttle is touched");
    assert!((400.0..1000.0).contains(&readout(chrome, "rpm")?), "idling at {} RPM", readout(chrome, "rpm")?);
    // Standing on the runway the g meter reads one.
    assert_eq!(readout(chrome, "g")?, 1.0, "the g meter standing");
    assert_eq!(control(chrome, "flaps")?, 0.0);

    // A command key: the flap lever moves a notch at once.
    press(chrome, "KeyX")?;
    step(chrome)?;
    assert!((control(chrome, "flaps")? - 1.0 / 3.0).abs() < 1e-6, "the flap lever at {}", control(chrome, "flaps")?);

    // The stick, the ailerons and the pedals follow their keys while
    // they are held, each way, and spring back when they are let go.
    for (name, positive, negative) in [("pitch", "KeyS", "KeyW"), ("roll", "KeyD", "KeyA"), ("yaw", "KeyE", "KeyQ")] {
        for (key, way) in [(positive, 1.0), (negative, -1.0)] {
            let moved = held(chrome, key, 3, name)?;
            assert!(moved * way > 0.3, "{key} held for three steps left {name} at {moved}");
            for _ in 0..4 {
                step(chrome)?;
            }
            assert_eq!(control(chrome, name)?, 0.0, "{name} did not spring back from {key}");
        }
    }

    // The throttle key held until it is wide open; it stays there, the
    // engine speeds up and the aircraft rolls.
    chrome.key("KeyR", true)?;
    until(chrome, "JSON.parse(document.body.dataset.controls).throttle === 1", 30)?;
    chrome.key("KeyR", false)?;
    until(chrome, "document.getElementById('ias').textContent >= 20", 150)?;
    assert_eq!(control(chrome, "throttle")?, 1.0);
    assert!(readout(chrome, "rpm")? > 2000.0, "the engine at {} RPM", readout(chrome, "rpm")?);
    assert_eq!(text(chrome, "warning")?, "");

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
