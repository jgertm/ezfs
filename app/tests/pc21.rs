//! The Pilatus PC-21 in the real page, in the pinned headless Chrome:
//! chosen with `aircraft=pc21`, it stands on its wheels with the gear
//! shown down, the gear key moves the lever and the gear stays down with
//! weight on the wheels, and the throttle key sets it rolling on its
//! turboprop.
//!
//! Only that the page flies this aircraft from its keys is shown here.
//! Its take-off, the gear coming up and the climb are flown without a
//! browser, in `//session:takeoff_test`.

use std::io;

mod page;
use page::{control, open, press, readout, step, text, until};

#[test]
fn the_page_flies_the_pc21() -> io::Result<()> {
    let (_server, mut chrome) = open(&format!("still&stepped&aircraft=pc21&{}", page::DAY))?;
    let chrome = &mut chrome;
    let flight = chrome.evaluate("JSON.parse(document.body.dataset.flight).aircraft")?;
    assert_eq!(flight, "Pilatus PC-21");

    // On its wheels, the gear down, the engine idling.
    until(chrome, "document.getElementById('rpm').textContent > 0", 100)?;
    // Over the ground: the airspeed reads the page's default breeze.
    assert!(readout(chrome, "gs")? < 3.0, "moving before the throttle is touched");
    assert_eq!(text(chrome, "gear")?, "DOWN");
    assert_eq!(text(chrome, "warning")?, "");

    // The gear lever up on the ground does nothing: weight on the wheels.
    press(chrome, "KeyU")?;
    for _ in 0..10 {
        step(chrome)?;
    }
    assert_eq!(control(chrome, "gear")?, 1.0, "the lever did not move");
    assert_eq!(text(chrome, "gear")?, "DOWN", "the gear came up on the ground");
    press(chrome, "KeyU")?;

    // Half throttle, and it rolls.
    chrome.key("KeyR", true)?;
    until(chrome, "JSON.parse(document.body.dataset.controls).throttle >= 0.5", 30)?;
    chrome.key("KeyR", false)?;
    until(chrome, "document.getElementById('ias').textContent >= 20", 150)?;
    assert_eq!(control(chrome, "gear")?, 0.0);
    assert_eq!(text(chrome, "warning")?, "");

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
