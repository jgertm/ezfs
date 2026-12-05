//! The mouse flies the real page, in the pinned headless Chrome: a click
//! on the picture locks the pointer to it, movement is the stick, a
//! click centres it, Escape lets go of it (and the next pauses), Shift
//! turns movement into look, the wheel trims, a menu opening lets go, and
//! the keys still work beside it; then a take-off and a turn flown with
//! the mouse on the stick and R for the throttle.
//!
//! Headless Chrome grants the pointer lock to a click sent through the
//! DevTools protocol, which is trusted input; it refuses
//! `unadjustedMovement` on Linux, so the page's fallback is what flies
//! here. The clicks, the wheel and the keys are the protocol's. The
//! movement under the lock is not: the pinned headless Chrome warps its
//! pointer back to the corner after the lock and after every move, and
//! reports each warp as movement, which no browser with a window does
//! (each move came with its opposite, 2026-12-05). So the movement is
//! handed to the page as the `mousemove` a browser sends, with its
//! `movementX` and `movementY`, and the buttons under the lock are
//! pressed where that Chrome holds the pointer. What it cannot show:
//! a real Escape, which a browser with a window takes for itself and
//! which ends the lock before the page sees it (here the page sees the
//! key while still locked and lets go itself; `input::mouse::escape`'s
//! tests cover the other order), a macOS trackpad's coasting
//! (`input::mouse`'s tests), and how any of it feels.
//!
//! The page is opened with `stepped`, so the flight moves a tenth of a
//! second for each step asked of it.

use std::io;

use browser::Chrome;
use serde_json::{Value, json};

mod page;
use page::{control, flight, open, pause, press, readout, step, until};

/// The hand on the mouse: where Chrome is told the pointer is, from
/// which it reckons the movement the page sees under the lock.
struct Hand {
    at: (f64, f64),
    shift: bool,
    /// The pointer is locked: Chrome holds it at the corner.
    locked: bool,
}

impl Hand {
    fn send(&self, chrome: &mut Chrome, kind: &str, button: &str) -> io::Result<()> {
        let (x, y) = if self.locked { (0.0, 0.0) } else { self.at };
        let mut event = json!({"type": kind, "x": x, "y": y, "button": button, "modifiers": if self.shift { 8 } else { 0 }});
        if kind != "mouseMoved" {
            event["clickCount"] = json!(1);
        }
        chrome.devtools("Input.dispatchMouseEvent", event).map(|_| ())
    }

    /// Moves the mouse by CSS pixels, right and toward the player
    /// positive.
    fn moves(&mut self, chrome: &mut Chrome, dx: f64, dy: f64) -> io::Result<()> {
        if self.locked {
            chrome.evaluate(&format!(
                "document.dispatchEvent(new MouseEvent('mousemove', {{movementX: {dx}, movementY: {dy}, shiftKey: {}, bubbles: true}}))",
                self.shift
            ))?;
            return Ok(());
        }
        self.at = (self.at.0 + dx, self.at.1 + dy);
        self.send(chrome, "mouseMoved", "none")
    }

    /// Back over the middle of the picture, the pointer free.
    fn home(&mut self, chrome: &mut Chrome) -> io::Result<()> {
        self.at = (320.0, 240.0);
        self.locked = false;
        self.send(chrome, "mouseMoved", "none")
    }

    fn click(&self, chrome: &mut Chrome, button: &str) -> io::Result<()> {
        self.send(chrome, "mousePressed", button)?;
        self.send(chrome, "mouseReleased", button)
    }

    fn wheel(&self, chrome: &mut Chrome, delta_y: f64) -> io::Result<()> {
        let (x, y) = if self.locked { (0.0, 0.0) } else { self.at };
        chrome
            .devtools(
                "Input.dispatchMouseEvent",
                json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": delta_y, "modifiers": if self.shift { 8 } else { 0 }}),
            )
            .map(|_| ())
    }
}

/// What the page says the mouse is doing: the body's `data-mouse`.
fn mouse(chrome: &mut Chrome) -> io::Result<Value> {
    chrome.evaluate("JSON.parse(document.body.dataset.mouse ?? 'null')")
}

fn captured(chrome: &mut Chrome) -> io::Result<bool> {
    Ok(mouse(chrome)?["captured"] == json!(true))
}

/// Clicks the picture and waits for the lock; then a click centres the
/// stick from what the lock's warp moved it by (`Hand`).
fn capture(chrome: &mut Chrome, hand: &mut Hand) -> io::Result<()> {
    hand.home(chrome)?;
    hand.click(chrome, "left")?;
    chrome.wait_for("JSON.parse(document.body.dataset.mouse ?? '{}').captured === true", chrome.patience())?;
    hand.locked = true;
    hand.click(chrome, "left")?;
    step(chrome)?;
    Ok(())
}

/// What the stick reads, for a movement of `px` from centre with the
/// default tuning: past the dead zone, through the pad's curve.
fn stick_for(px: f64) -> f64 {
    let t = input::mouse::Tuning::default();
    input::gamepad::curve(((px - t.deadzone) / (t.travel - t.deadzone)).min(1.0))
}

fn close(a: f64, b: f64, within: f64) -> bool {
    (a - b).abs() <= within
}

#[test]
fn the_mouse_flies_the_page() -> io::Result<()> {
    let (_server, mut chrome) = open(&format!("still&stepped&{}", page::DAY))?;
    let chrome = &mut chrome;
    let mut hand = Hand { at: (320.0, 240.0), shift: false, locked: false };
    hand.moves(chrome, 0.0, 0.0)?;
    step(chrome)?;
    assert_eq!(mouse(chrome)?["captured"], json!(false), "flying by mouse before a click");

    // A click on the picture: the pointer is the page's, the stick at
    // centre, and nothing was paused or opened by it.
    capture(chrome, &mut hand)?;
    assert_eq!(chrome.evaluate("document.pointerLockElement?.id ?? null")?, json!("view"));
    assert_eq!(pause(chrome)?, Value::Null);
    assert_eq!(chrome.evaluate("document.getElementById('yoke').hidden")?, json!(false));

    // Toward the player is back, right is right, as far as moved.
    hand.moves(chrome, 0.0, 150.0)?;
    step(chrome)?;
    assert!(
        close(control(chrome, "pitch")?, stick_for(150.0), 1e-3),
        "pitch {} for 150 px: mouse {}, controls {}, pad {}",
        control(chrome, "pitch")?,
        mouse(chrome)?,
        chrome.evaluate("document.body.dataset.controls")?,
        chrome.evaluate("document.getElementById('pad').textContent")?
    );
    hand.moves(chrome, 100.0, 0.0)?;
    step(chrome)?;
    let both = mouse(chrome)?;
    assert!(both["stick"][0].as_f64().unwrap() > 0.0 && both["stick"][1].as_f64().unwrap() > 0.0, "{both}");
    assert_eq!(both["flies"], json!(true));
    assert!(control(chrome, "roll")? > 0.0);
    // Held, it stays where it is.
    let held = (control(chrome, "pitch")?, control(chrome, "roll")?);
    for _ in 0..5 {
        step(chrome)?;
    }
    assert_eq!((control(chrome, "pitch")?, control(chrome, "roll")?), held, "the stick moved, held still");

    // A click centres it at once.
    hand.click(chrome, "left")?;
    step(chrome)?;
    assert_eq!((control(chrome, "pitch")?, control(chrome, "roll")?), (0.0, 0.0));

    // A key takes its axis from the mouse; the mouse keeps the other.
    hand.moves(chrome, 120.0, 120.0)?;
    step(chrome)?;
    chrome.key("KeyW", true)?;
    step(chrome)?;
    step(chrome)?;
    assert!(control(chrome, "pitch")? < 0.0, "W against the mouse's back stick: pitch {}", control(chrome, "pitch")?);
    assert!(control(chrome, "roll")? > 0.0, "the mouse's roll went with W");
    chrome.key("KeyW", false)?;
    hand.click(chrome, "left")?;
    for _ in 0..3 {
        step(chrome)?;
    }

    // Shift held: movement looks, right is right, and the stick stays.
    let before = flight(chrome)?["look"][0].as_f64().unwrap_or(f64::NAN);
    chrome.key("ShiftLeft", true)?;
    hand.shift = true;
    hand.moves(chrome, 100.0, 0.0)?;
    step(chrome)?;
    assert_eq!(mouse(chrome)?["look"], json!(true));
    let turned = flight(chrome)?["look"][0].as_f64().unwrap_or(f64::NAN) - before;
    assert!(close(turned, 20f64.to_radians(), 0.01), "looked {turned} rad for 100 px");
    assert_eq!(control(chrome, "roll")?, 0.0);
    // With Shift the wheel is the throttle, away from the player more.
    let throttle = control(chrome, "throttle")?;
    hand.wheel(chrome, -100.0)?;
    step(chrome)?;
    assert!(close(control(chrome, "throttle")? - throttle, 0.05, 1e-6), "a notch moved the throttle {}", control(chrome, "throttle")? - throttle);
    chrome.key("ShiftLeft", false)?;
    hand.shift = false;
    // The right button held looks too.
    hand.send(chrome, "mousePressed", "right")?;
    hand.moves(chrome, -100.0, 0.0)?;
    hand.send(chrome, "mouseReleased", "right")?;
    step(chrome)?;
    assert_eq!(control(chrome, "roll")?, 0.0);
    assert!(close(flight(chrome)?["look"][0].as_f64().unwrap_or(f64::NAN), before, 0.01));

    // The wheel trims: a notch toward the player, two and a half steps
    // nose up (Chrome on Linux scrolls with the content: not natural).
    let trim = control(chrome, "trim")?;
    hand.wheel(chrome, 100.0)?;
    step(chrome)?;
    assert!(close(control(chrome, "trim")? - trim, 2.5 * input::trim::STEP, 1e-9), "a notch trimmed {}", control(chrome, "trim")? - trim);

    // Escape lets go: the stick centres, nothing pauses, the pointer is
    // free. The next Escape pauses, and the one after closes the menu.
    hand.moves(chrome, 0.0, 200.0)?;
    step(chrome)?;
    assert!(control(chrome, "pitch")? > 0.3);
    press(chrome, "Escape")?;
    step(chrome)?;
    hand.locked = false;
    assert!(!captured(chrome)?, "still captured after Escape");
    assert_eq!(chrome.evaluate("document.pointerLockElement")?, Value::Null);
    assert_eq!(control(chrome, "pitch")?, 0.0, "a deflection left held after Escape");
    assert_eq!(pause(chrome)?, Value::Null, "the first Escape paused");
    assert_eq!(chrome.evaluate("document.getElementById('yoke').hidden")?, json!(true));
    press(chrome, "Escape")?;
    step(chrome)?;
    assert_ne!(pause(chrome)?, Value::Null, "the second Escape did not pause");
    press(chrome, "Escape")?;
    step(chrome)?;
    assert_eq!(pause(chrome)?, Value::Null, "the menu did not close");

    // A menu opening lets go, and the force with it.
    capture(chrome, &mut hand)?;
    hand.moves(chrome, 0.0, 200.0)?;
    step(chrome)?;
    assert!(control(chrome, "pitch")? > 0.3);
    press(chrome, "KeyO")?;
    step(chrome)?;
    hand.locked = false;
    assert!(!captured(chrome)?, "still captured with a menu open");
    assert_eq!(chrome.evaluate("document.pointerLockElement")?, Value::Null);
    page::pause_resume(chrome)?;
    step(chrome)?;
    assert_eq!(pause(chrome)?, Value::Null, "the menu did not close");
    assert_eq!(control(chrome, "pitch")?, 0.0, "the menu left the stick held");

    // The keys alone still fly, the mouse let go of.
    chrome.key("KeyD", true)?;
    step(chrome)?;
    step(chrome)?;
    assert!(control(chrome, "roll")? > 0.2);
    chrome.key("KeyD", false)?;
    for _ in 0..4 {
        step(chrome)?;
    }
    assert_eq!(control(chrome, "roll")?, 0.0);

    // A take-off and a turn, the stick on the mouse alone: full power
    // with R, rotate at 55 kt, climb, then a 20-degree bank to the
    // right held while the heading comes round 30 degrees.
    capture(chrome, &mut hand)?;
    let mut stick = (0.0, 0.0);
    let mut to = |chrome: &mut Chrome, hand: &mut Hand, target: (f64, f64)| -> io::Result<()> {
        let (dx, dy) = (target.0 - stick.0, target.1 - stick.1);
        stick = target;
        hand.moves(chrome, dx, dy)
    };
    chrome.key("KeyR", true)?;
    until(chrome, "Number(document.getElementById('ias').textContent) >= 55", 400)?;
    chrome.key("KeyR", false)?;
    to(chrome, &mut hand, (0.0, 120.0))?;
    until(chrome, "JSON.parse(document.body.dataset.flight).datum_height > 15", 150)?;
    // Climb at 500 fpm: pitch by the vertical speed; roll by the bank
    // and how fast it changes, since the ailerons set a rate of roll.
    let mut last_bank = 0.0;
    let mut fly = |chrome: &mut Chrome, bank_wanted: f64| -> io::Result<(f64, f64)> {
        let f = flight(chrome)?;
        let bank = f["bank"].as_f64().unwrap_or(f64::NAN);
        let rolling = bank - last_bank;
        last_bank = bank;
        let vs = readout(chrome, "vs")?;
        let roll = (6.0 * (bank_wanted - bank) - 60.0 * rolling).clamp(-150.0, 150.0);
        let pitch = (40.0 + (500.0 - vs) * 0.1).clamp(-60.0, 160.0);
        Ok((roll, pitch))
    };
    for _ in 0..100 {
        let target = fly(chrome, 0.0)?;
        to(chrome, &mut hand, target)?;
        step(chrome)?;
    }
    let f = flight(chrome)?;
    assert!(f["datum_height"].as_f64().unwrap() > 40.0, "not climbing: {f}");
    let heading = f["heading"].as_f64().unwrap();
    let mut held = Vec::new();
    for _ in 0..300 {
        let target = fly(chrome, 20.0)?;
        to(chrome, &mut hand, target)?;
        step(chrome)?;
        let f = flight(chrome)?;
        let turned = (f["heading"].as_f64().unwrap() - heading + 180.0).rem_euclid(360.0) - 180.0;
        if turned > 10.0 {
            held.push(f["bank"].as_f64().unwrap());
        }
        if turned > 30.0 {
            break;
        }
    }
    let f = flight(chrome)?;
    let turned = (f["heading"].as_f64().unwrap() - heading + 180.0).rem_euclid(360.0) - 180.0;
    assert!(turned > 30.0, "turned {turned} degrees right: {f}");
    let (least, most) = held.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    assert!(least > 12.0 && most < 28.0, "the bank held between {least} and {most} degrees: {held:?}");
    assert!(f["datum_height"].as_f64().unwrap() > 40.0, "lost the height in the turn: {f}");
    press(chrome, "Escape")?;
    step(chrome)?;
    assert!(!captured(chrome)?);

    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
