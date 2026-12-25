//! The mouse or a trackpad as a yoke: pure functions over plain data.
//! The page (`app/src/mouse.rs`) feeds it the pointer's events and reads
//! back, once a frame, a `Pad` in the standard layout, which goes in with
//! the real pads and the touch controls (`gamepad::poll`), and what the
//! wheel and a look drag did. Nothing here keeps time of its own: every
//! result is a function of the events and their timestamps, so it is the
//! same at any frame rate.
//!
//! - **Captured.** A click on the picture locks the pointer to it (the
//!   Pointer Lock API). From then on the pointer's movement is the stick's
//!   *position*: the offset from where it was captured, `Tuning::travel`
//!   CSS pixels of movement to the stop, held at the stop beyond it. Away
//!   from you is forward, right is right; it stays where it is left, as a
//!   gamepad's stick held there would, and a click centres it.
//! - **Released**, by Escape, a menu, the page losing focus or the
//!   browser taking the lock back: the stick centres at once
//!   (`lost`), the trims and the throttle stay.
//! - **Buttons and wheel.** What each does is in `input/devices/mouse.json`.
//! - **Look.** With the right button or Shift held, movement turns the
//!   view instead, `LOOK_PER_PX`, the view going where the hand goes.
//! - **Wheel.** The wheel, or two fingers on a trackpad, trims the nose:
//!   toward you is nose up, as a trim wheel's top rolled back.
//!   With look held it is the throttle instead, away from you more power.
//!   A trackpad's coasting after the fingers lift is told apart and
//!   dropped (`Wheel`).
//!
//! The stick as a position, not a rate: a position is what a hand can
//! hold still and come back to, and it is what the gamepad's and the
//! touch pad's sticks are, so all three feed `controls` the same way. A
//! rate (movement turning the stick) would need the hand to keep moving
//! to hold a force, and gives nothing to come back to.

use crate::Pad;
use crate::device::{At, Kind, Own, mouse as device};
use crate::function::{Duty, Function, active};
use crate::gamepad::STICK_DEADZONE;

/// The mouse pad's id, as a gamepad's: it names it in the HUD.
pub const ID: &str = "mouse";

/// How far the view turns for a CSS pixel of movement with look held:
/// a fifth of a degree, so that a hand's 450 pixels turn it 90 degrees.
pub const LOOK_PER_PX: f64 = 0.2;

/// One line of a wheel that counts in lines (`WheelEvent.deltaMode` 1,
/// Firefox on some systems), in CSS pixels: so that a notch of three
/// lines is the 100 pixels Chrome gives a notch.
pub const LINE_PX: f64 = 100.0 / 3.0;
/// One page (`deltaMode` 2).
pub const PAGE_PX: f64 = 800.0;

/// Wheel events this far apart, ms, or that turn the other way, start a
/// new gesture. macOS sends a trackpad's events about every 16 ms while
/// fingers move and while it coasts.
pub const GESTURE_GAP: f64 = 150.0;
/// So many events in a row each smaller than the one before, within a
/// gesture, and the gesture is coasting: that event and every one after
/// are dropped until the gesture ends or grows again. Two, because the
/// coasting's first events are its largest: a hand's own scrolling,
/// slowing, loses its last few pixels with it, which is the lesser harm.
pub const COASTING_AFTER: u32 = 2;

/// The numbers a player may want to change, `mouse=` in the address
/// (`app/src/start.rs`): travel and dead zone in CSS pixels of movement,
/// and the wheel's pixels for one step of trim (`trim::STEP`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// Movement from centre to the stop, CSS pixels.
    pub travel: f64,
    /// Movement from centre that is still centre, CSS pixels.
    pub deadzone: f64,
    /// Wheel movement for one step of trim, CSS pixels; negative turns
    /// it round.
    pub trim_px: f64,
}

impl Default for Tuning {
    fn default() -> Tuning {
        // 400 pixels: on a desktop at 96 a CSS inch, about 10 cm of
        // pointer on the screen, 6 cm of hand on a mouse at Windows' and
        // macOS's middle speeds; a dead zone of 8, 2% of it; a mouse's
        // notch (100 pixels) is 2.5 steps of trim, 50 fpm in the 172S at
        // cruise (`trim`).
        Tuning { travel: 400.0, deadzone: 8.0, trim_px: 40.0 }
    }
}

impl Tuning {
    /// From `mouse=travel,deadzone,trim`: any of them may be left out
    /// or empty and keeps its default. None if a number is not one or
    /// out of reason.
    pub fn parse(text: &str) -> Option<Tuning> {
        let mut tuning = Tuning::default();
        for (i, part) in text.split(',').enumerate() {
            if part.trim().is_empty() {
                continue;
            }
            let value: f64 = part.trim().parse().ok().filter(|v: &f64| v.is_finite())?;
            match i {
                0 if value >= 20.0 => tuning.travel = value,
                1 if value >= 0.0 => tuning.deadzone = value,
                2 if value != 0.0 => tuning.trim_px = value,
                _ => return None,
            }
        }
        (tuning.deadzone < tuning.travel).then_some(tuning)
    }
}

/// The wheel's gestures, to tell a hand's scrolling from a trackpad
/// coasting after the fingers lift. macOS keeps sending wheel events,
/// each smaller than the last, for a second or more after a flick, and no
/// browser says which are which. A gesture whose events have shrunk
/// `COASTING_AFTER` times in a row is taken to coast; fingers that wobble shrink
/// once and grow again; a mouse's notches
/// are all the same size and never do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wheel {
    /// The last event's time, ms, and its size and sign, CSS pixels.
    pub last: Option<(f64, f64)>,
    /// How many events in a row have been smaller than the one before.
    pub shrinking: u32,
    pub coasting: bool,
}

/// What a wheel event does: its movement, CSS pixels, toward the
/// player positive, or nothing if it is coasting. `natural`: the system
/// scrolls the content with the fingers, as macOS does by default, so
/// that toward the player is up the page.
pub fn wheel(state: &Wheel, time: f64, delta: f64, mode: u32, natural: bool) -> (Wheel, f64) {
    let px = delta * match mode {
        1 => LINE_PX,
        2 => PAGE_PX,
        _ => 1.0,
    };
    let toward = if natural { -px } else { px };
    if toward == 0.0 {
        return (*state, 0.0);
    }
    let next = match state.last {
        Some((t, before)) if time - t <= GESTURE_GAP && before.signum() == toward.signum() => {
            let shrinking = if toward.abs() < before.abs() {
                state.shrinking + 1
            } else if toward.abs() > before.abs() {
                0
            } else {
                state.shrinking
            };
            // Fingers put down again stop the coasting and push anew:
            // events grow.
            let coasting = (state.coasting && toward.abs() <= before.abs()) || shrinking >= COASTING_AFTER;
            Wheel { last: Some((time, toward)), shrinking, coasting }
        }
        _ => Wheel { last: Some((time, toward)), shrinking: 0, coasting: false },
    };
    (next, if next.coasting { 0.0 } else { toward })
}

/// How many buttons a browser tells apart (`MouseEvent.button`).
const BUTTONS: usize = 5;

/// The mouse, between frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mouse {
    /// The pointer is locked to the picture, and flies.
    pub captured: bool,
    /// It has been captured since the page loaded: its pad is offered
    /// from then on, at rest while not captured, so that a release is
    /// seen as a stick let go of (`controls`).
    pub used: bool,
    /// The stick's offset from centre, CSS pixels of movement, right and
    /// toward the player positive; within `Tuning::travel`.
    pub stick: (f64, f64),
    /// The button to look is held: movement looks.
    pub button_look: bool,
    /// The buttons held that `mouse.json` has, by their places there.
    pub held: [bool; BUTTONS],
    /// The view's turn since the last frame, radians, yaw right and
    /// pitch up.
    pub turned: (f64, f64),
    /// The wheel since the last frame: trim, of its travel, nose up
    /// positive; throttle, of its travel.
    pub trim: f64,
    pub throttle: f64,
    pub wheel: Wheel,
    /// When the mouse last did something, ms: the pad's timestamp.
    pub stamp: f64,
    /// When the lock was last lost, ms: an Escape pressed before then is
    /// the one that let go of it (`escape`).
    pub lost_at: Option<f64>,
}

/// The lock was granted: the stick starts at centre.
pub fn captured(mouse: &Mouse, time: f64) -> Mouse {
    Mouse { captured: true, used: true, stick: (0.0, 0.0), button_look: false, held: [false; BUTTONS], stamp: time, ..*mouse }
}

/// The lock is gone, however: the stick centres and nothing is held. What
/// the wheel did stays to be applied.
pub fn lost(mouse: &Mouse, time: f64) -> Mouse {
    Mouse {
        captured: false,
        stick: (0.0, 0.0),
        button_look: false,
        held: [false; BUTTONS],
        turned: (0.0, 0.0),
        stamp: time,
        lost_at: Some(time),
        ..*mouse
    }
}

/// Another pad flies now: the stick centres, so that it does not hold the
/// aircraft where it was left once that pad is at rest.
pub fn relieved(mouse: &Mouse) -> Mouse {
    Mouse { stick: (0.0, 0.0), ..*mouse }
}

/// The pointer moved by `(dx, dy)` CSS pixels (`movementX`, `movementY`,
/// down positive). `look`: Shift is held.
pub fn moved(mouse: &Mouse, tuning: &Tuning, dx: f64, dy: f64, look: bool, time: f64) -> Mouse {
    if !mouse.captured || (dx == 0.0 && dy == 0.0) {
        return *mouse;
    }
    let mut next = Mouse { stamp: time, ..*mouse };
    if look || mouse.button_look {
        let per_px = LOOK_PER_PX.to_radians();
        next.turned = (mouse.turned.0 + dx * per_px, mouse.turned.1 - dy * per_px);
    } else {
        let (x, y) = (mouse.stick.0 + dx, mouse.stick.1 + dy);
        let r = x.hypot(y);
        let scale = if r > tuning.travel { tuning.travel / r } else { 1.0 };
        next.stick = (x * scale, y * scale);
    }
    next
}

/// A button's place among those `mouse.json` has, and what it does.
fn button_at(button: i16) -> Option<(usize, &'static [Function])> {
    let at = At::Button(usize::try_from(button).ok()?);
    device().buttons().enumerate().find(|(_, c)| c.at == at).map(|(i, c)| (i, &c.does[..]))
}

/// A button went down (`MouseEvent.button`). To centre the stick and to
/// look are the mouse's own; the rest is the pad's (`sample`).
pub fn pressed(mouse: &Mouse, button: i16, duty: Duty, time: f64) -> Mouse {
    let Some((i, does)) = button_at(button).filter(|_| mouse.captured) else { return *mouse };
    let mut next = Mouse { stamp: time, ..*mouse };
    next.held[i] = true;
    for function in active(does, duty) {
        match function {
            Function::CentreStick => next.stick = (0.0, 0.0),
            Function::Look => next.button_look = true,
            _ => {}
        }
    }
    next
}

pub fn let_go(mouse: &Mouse, button: i16) -> Mouse {
    let Some((i, does)) = button_at(button) else { return *mouse };
    let mut next = *mouse;
    next.held[i] = false;
    next.button_look &= !does.contains(&Function::Look);
    next
}

/// The wheel turned while captured: `delta` as `WheelEvent.deltaY`, or
/// with look held whichever of `deltaX` and `deltaY` is larger (macOS
/// turns a wheel with Shift into sideways scrolling).
pub fn scrolled(mouse: &Mouse, tuning: &Tuning, delta: f64, mode: u32, natural: bool, look: bool, time: f64) -> Mouse {
    if !mouse.captured {
        return *mouse;
    }
    let (wheel, toward) = wheel(&mouse.wheel, time, delta, mode, natural);
    let mut next = Mouse { wheel, ..*mouse };
    if toward != 0.0 {
        next.stamp = time;
        let at = At::Wheel { look: look || mouse.button_look };
        // A mouse's notch moves the throttle 5%, as a bumper's tap.
        let (throttle, trim) = (toward / 2000.0, toward / tuning.trim_px * crate::trim::STEP);
        for function in device().controls.iter().filter(|c| c.at == at).flat_map(|c| &c.does) {
            match function {
                Function::ThrottleUp => next.throttle += throttle,
                Function::ThrottleDown => next.throttle -= throttle,
                Function::TrimUp => next.trim += trim,
                Function::TrimDown => next.trim -= trim,
                _ => {}
            }
        }
    }
    next
}

/// A key for pitch or roll went down: it takes that axis from the mouse,
/// whose stick centres along it, as a gamepad's stick let go of
/// (`controls`); the other axis stays where the mouse holds it.
pub fn key_takes(mouse: &Mouse, function: Function) -> Mouse {
    match function {
        Function::RollLeft | Function::RollRight => Mouse { stick: (0.0, mouse.stick.1), ..*mouse },
        Function::NoseUp | Function::NoseDown => Mouse { stick: (mouse.stick.0, 0.0), ..*mouse },
        _ => *mouse,
    }
}

/// What an Escape key does while the mouse flies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escape {
    /// Captured: it lets go of the pointer, and nothing else. The page
    /// asks the browser to end the lock.
    Release,
    /// The browser has already ended the lock on it (Chrome and Firefox
    /// take Escape for themselves while the pointer is locked): it did
    /// its work, and pauses nothing.
    Spent,
    /// The page's Escape: pause, close a menu.
    Pass,
}

/// Escape went down at `time` (`KeyboardEvent.timeStamp`, the same
/// clock as the lock's events). The first Escape lets go of the pointer;
/// the next pauses.
pub fn escape(mouse: &Mouse, time: f64) -> Escape {
    if mouse.captured {
        Escape::Release
    } else if mouse.lost_at.is_some_and(|lost| time <= lost) {
        Escape::Spent
    } else {
        Escape::Pass
    }
}

/// The stick's deflection, -1..1 each way, after the mouse's dead zone:
/// the share of the travel past it, round, so that its direction is kept.
pub fn deflection(mouse: &Mouse, tuning: &Tuning) -> (f64, f64) {
    let (x, y) = mouse.stick;
    let r = x.hypot(y);
    if r <= tuning.deadzone {
        return (0.0, 0.0);
    }
    let past = ((r - tuning.deadzone) / (tuning.travel - tuning.deadzone)).min(1.0);
    (x / r * past, y / r * past)
}

/// What a frame takes from the mouse, besides its pad.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Taken {
    /// The view's turn, radians, yaw right and pitch up.
    pub look: (f64, f64),
    /// Trim to add, of its travel, nose up positive.
    pub trim: f64,
    /// Throttle to add, of its travel.
    pub throttle: f64,
}

/// The pad the mouse makes this frame, once it has been captured, and
/// what the wheel and look did since the last frame, which are then
/// taken out of the mouse.
///
/// The stick goes in at the gamepad's own scale: the pad's dead zone
/// (`gamepad::STICK_DEADZONE`) is added back, so that `gamepad::stick`
/// takes it out again and only the mouse's own, `Tuning::deadzone`, is
/// felt. The pad's response curve stays: gentler around the centre,
/// where an approach is flown; so does its angular deadzone
/// (`gamepad::ANGULAR_DEADZONE`), for a hand on a mouse pulled back
/// wanders sideways as a thumb does.
pub fn sample(mouse: &Mouse, tuning: &Tuning, index: u32) -> (Mouse, Option<Pad>, Taken) {
    let taken = Taken { look: mouse.turned, trim: mouse.trim, throttle: mouse.throttle };
    let next = Mouse { turned: (0.0, 0.0), trim: 0.0, throttle: 0.0, ..*mouse };
    if !mouse.used {
        return (next, None, taken);
    }
    let (x, y) = deflection(mouse, tuning);
    let r = x.hypot(y);
    let mut axes = vec![0.0; 4];
    if r > 0.0 {
        let at = STICK_DEADZONE + (1.0 - STICK_DEADZONE) * r;
        axes[0] = x / r * at;
        axes[1] = y / r * at;
    }
    let own = Own { kind: Kind::Mouse, buttons: device().buttons().collect(), ..Own::default() };
    let buttons = mouse.held.iter().take(own.buttons.len()).map(|&held| f64::from(held as u8)).collect();
    let pad = Pad { index, id: ID.into(), mapping: "standard".into(), timestamp: mouse.stamp, axes, buttons, tuning: Default::default(), own };
    (next, Some(pad), taken)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    const T: Tuning = Tuning { travel: 400.0, deadzone: 8.0, trim_px: 40.0 };

    fn flying() -> Mouse {
        captured(&Mouse::default(), 0.0)
    }

    /// The stick the flight sees from the mouse's pad: as `controls`
    /// reads it.
    fn seen(mouse: &Mouse) -> (f64, f64) {
        let (_, pad, _) = sample(mouse, &T, 7);
        let pad = pad.expect("a captured mouse has a pad");
        (gamepad::stick(&pad, 0), gamepad::stick(&pad, 1))
    }

    #[test]
    fn movement_is_the_stick_position_with_its_dead_zone_and_stop() {
        let m = flying();
        assert_eq!(seen(&m), (0.0, 0.0));
        // Within the dead zone: centre.
        assert_eq!(seen(&moved(&m, &T, 5.0, -5.0, false, 1.0)), (0.0, 0.0));
        // Half way past the dead zone, toward the player: half stick back,
        // shaped by the pad's curve as a thumb's would be.
        let half = 8.0 + (400.0 - 8.0) / 2.0;
        let (x, y) = seen(&moved(&m, &T, 0.0, half, false, 1.0));
        assert_eq!(x, 0.0);
        assert!(close(y, gamepad::curve(0.5)), "{y}");
        // Response starts from nothing at the dead zone's edge: no step.
        let (_, y) = seen(&moved(&m, &T, 0.0, 8.5, false, 1.0));
        assert!(y > 0.0 && y < 0.002, "{y}");
        // Past the stop the stick stays at the stop, and coming back
        // moves it at once: there is no travel lost beyond the stop.
        let far = moved(&m, &T, 900.0, 0.0, false, 1.0);
        assert_eq!(far.stick, (400.0, 0.0));
        assert_eq!(seen(&far).0, 1.0);
        let back = moved(&far, &T, -100.0, 0.0, false, 2.0);
        assert_eq!(back.stick, (300.0, 0.0));
        // Right is right, away from the player forward.
        let (x, y) = seen(&moved(&m, &T, 200.0, -200.0, false, 1.0));
        assert!(x > 0.0 && y < 0.0 && close(x, -y));
    }

    #[test]
    fn the_same_movement_in_any_number_of_events_is_the_same_stick() {
        // As at 30, 60 or 120 events a second over the same half second.
        let path = |n: usize| (0..n).fold(flying(), |m, i| moved(&m, &T, 150.0 / n as f64, -90.0 / n as f64, false, i as f64));
        let (a, b, c) = (path(15), path(30), path(60));
        assert!(close(a.stick.0, c.stick.0) && close(a.stick.1, c.stick.1));
        assert!(close(b.stick.0, c.stick.0) && close(b.stick.1, c.stick.1));
        // Sampled every frame or once, the view turns as far.
        let looking = |n: usize, frames: usize| {
            let mut m = flying();
            let mut turned = (0.0, 0.0);
            for i in 0..n {
                m = moved(&m, &T, 300.0 / n as f64, 0.0, true, i as f64);
                if i % (n / frames) == 0 {
                    let (next, _, taken) = sample(&m, &T, 7);
                    m = next;
                    turned.0 += taken.look.0;
                }
            }
            turned.0 + sample(&m, &T, 7).2.look.0
        };
        assert!(close(looking(60, 60), looking(60, 2)));
        assert!(close(looking(60, 2), 60f64.to_radians()));
    }

    #[test]
    fn a_click_centres_and_letting_go_centres_and_holds_nothing() {
        let m = moved(&flying(), &T, 120.0, 80.0, false, 1.0);
        assert_eq!(pressed(&m, 0, Duty::Flight, 2.0).stick, (0.0, 0.0));
        // Lost: centred, look let go, not flying; the pad is still offered,
        // at rest, so that the stick is seen let go of.
        let m = pressed(&m, 2, Duty::Flight, 2.0);
        let gone = lost(&m, 3.0);
        assert!(!gone.captured && !gone.button_look);
        let (_, pad, _) = sample(&gone, &T, 7);
        assert_eq!(pad.unwrap().axes, vec![0.0; 4]);
        // Movement while not captured moves nothing.
        assert_eq!(moved(&gone, &T, 50.0, 50.0, false, 4.0), gone);
        // A mouse never captured offers no pad.
        assert!(sample(&Mouse::default(), &T, 7).1.is_none());
        // Captured again, it starts at centre.
        assert_eq!(captured(&gone, 5.0).stick, (0.0, 0.0));
    }

    #[test]
    fn what_the_wheel_did_survives_a_release_but_a_look_does_not() {
        let m = scrolled(&flying(), &T, 100.0, 0, false, false, 1.0);
        let m = moved(&m, &T, 40.0, 0.0, true, 2.0);
        let (_, _, taken) = sample(&lost(&m, 3.0), &T, 7);
        assert!(close(taken.trim, 2.5 * crate::trim::STEP));
        assert_eq!(taken.look, (0.0, 0.0));
    }

    #[test]
    fn a_key_takes_its_axis_and_leaves_the_other() {
        let m = moved(&flying(), &T, 120.0, 80.0, false, 1.0);
        assert_eq!(key_takes(&m, Function::RollLeft).stick, (0.0, 80.0));
        assert_eq!(key_takes(&m, Function::NoseUp).stick, (120.0, 0.0));
        assert_eq!(key_takes(&m, Function::YawLeft).stick, (120.0, 80.0));
    }

    #[test]
    fn look_held_turns_the_view_and_leaves_the_stick() {
        let m = moved(&flying(), &T, 100.0, 0.0, false, 1.0);
        let looked = moved(&m, &T, 50.0, 25.0, true, 2.0);
        assert_eq!(looked.stick, m.stick);
        assert!(close(looked.turned.0, 10f64.to_radians()));
        assert!(close(looked.turned.1, -5f64.to_radians()));
        let button = moved(&pressed(&m, 2, Duty::Flight, 2.0), &T, 50.0, 0.0, false, 3.0);
        assert_eq!(button.stick, m.stick);
        assert!(!moved(&let_go(&button, 2), &T, 50.0, 0.0, false, 4.0).stick.0.eq(&m.stick.0));
    }

    #[test]
    fn the_first_escape_lets_go_the_next_pauses() {
        let m = moved(&flying(), &T, 100.0, 0.0, false, 1.0);
        assert_eq!(escape(&m, 10.0), Escape::Release);
        // The browser ended the lock on the key itself: that key, which
        // came before, is spent; one pressed after pauses.
        let gone = lost(&m, 12.0);
        assert_eq!(escape(&gone, 11.0), Escape::Spent);
        assert_eq!(escape(&gone, 12.0), Escape::Spent);
        assert_eq!(escape(&gone, 400.0), Escape::Pass);
        assert_eq!(escape(&Mouse::default(), 5.0), Escape::Pass);
    }

    #[test]
    fn a_wheel_trims_toward_the_player_nose_up_and_with_look_throttles() {
        let m = flying();
        // A mouse's notch, toward the player.
        let t = scrolled(&m, &T, 100.0, 0, false, false, 1.0);
        assert!(close(t.trim, 2.5 * crate::trim::STEP));
        // The same notch in lines, as Firefox may count it.
        let l = scrolled(&m, &T, 3.0, 1, false, false, 1.0);
        assert!(close(l.trim, t.trim));
        // With natural scrolling, toward the player is up the page.
        let n = scrolled(&m, &T, -100.0, 0, true, false, 1.0);
        assert!(close(n.trim, t.trim));
        // Away from the player with look held: 5% more power.
        let p = scrolled(&m, &T, -100.0, 0, false, true, 1.0);
        assert!(close(p.throttle, 0.05) && p.trim == 0.0);
        // Not captured, nothing.
        assert_eq!(scrolled(&Mouse::default(), &T, 100.0, 0, false, false, 1.0).trim, 0.0);
        // A negative tuning turns it round.
        let r = Tuning { trim_px: -40.0, ..T };
        assert!(close(scrolled(&m, &r, 100.0, 0, false, false, 1.0).trim, -t.trim));
    }

    /// A trackpad's flick as macOS sends it: the fingers' events, then
    /// the coasting after they lift, every 16 ms, each smaller.
    fn flick(m: Mouse, from: f64, fingers: &[f64], coast: &[f64]) -> Mouse {
        fingers
            .iter()
            .chain(coast)
            .enumerate()
            .fold(m, |m, (i, d)| scrolled(&m, &T, *d, 0, false, false, from + 16.0 * i as f64))
    }

    #[test]
    fn a_trackpad_coasting_after_the_fingers_lift_trims_nothing() {
        let fingers = [4.0, 10.0, 18.0, 22.0, 20.0, 21.0];
        let coast = [19.0, 16.0, 13.0, 10.0, 8.0, 6.0, 5.0, 4.0, 3.0, 2.0, 2.0, 1.0, 1.0, 1.0];
        let m = flick(flying(), 0.0, &fingers, &coast);
        let fingers_only: f64 = fingers.iter().sum();
        // The coasting's first few events count before it is told apart:
        // what is lost is small, what is dropped is most of it.
        let counted = m.trim / crate::trim::STEP * T.trim_px;
        let first: f64 = coast[..COASTING_AFTER as usize - 1].iter().sum();
        assert!(close(counted, fingers_only + first), "{counted}");
        assert!(counted - fingers_only < 0.25 * coast.iter().sum::<f64>());
        // Fingers down again in the coasting push anew and count.
        let again = scrolled(&m, &T, 6.0, 0, false, false, 16.0 * 20.0);
        assert!(again.trim > m.trim);
        // A pause starts a new gesture, which counts from its first event.
        let later = scrolled(&m, &T, 1.0, 0, false, false, 16.0 * 20.0 + GESTURE_GAP + 100.0);
        assert!(later.trim > m.trim);
        // A mouse's notches, all alike, never coast, however many.
        let notches = (0..20).fold(flying(), |m, i| scrolled(&m, &T, 100.0, 0, false, false, 30.0 * i as f64));
        assert!(close(notches.trim, 20.0 * 2.5 * crate::trim::STEP));
    }

    #[test]
    fn tuning_from_the_address() {
        assert_eq!(Tuning::parse("600"), Some(Tuning { travel: 600.0, ..Tuning::default() }));
        assert_eq!(Tuning::parse("300,0,-20"), Some(Tuning { travel: 300.0, deadzone: 0.0, trim_px: -20.0 }));
        assert_eq!(Tuning::parse(",12"), Some(Tuning { deadzone: 12.0, ..Tuning::default() }));
        assert_eq!(Tuning::parse("x"), None);
        assert_eq!(Tuning::parse("100,100"), None);
        assert_eq!(Tuning::parse("400,8,0"), None);
        assert_eq!(Tuning::parse("400,8,40,1"), None);
    }
}
