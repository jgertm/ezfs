//! The touch controls on the real page, in the pinned headless Chrome
//! with a phone's screen and touch emulated: touches dispatched through
//! the DevTools protocol, as a touch screen gives them, several at once;
//! everything after that is the page's own.
//!
//! A take-off and a turn flown with thumbs alone; then every control
//! from the left side alone and from the right side alone, through the
//! pause menu to a nearby airport and back; what lets go of the thumbs
//! (a cancel, a turn of the screen, a menu opening); full screen; and
//! the controls where `input::touch::Layout` puts them, which is what
//! its reach test holds to the thumbs' arcs.
//!
//! What this cannot show is a hand: whether the thumbs rest where the
//! reach model says, and how the controls feel. README, Controls,
//! "Touch".

mod page;

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use browser::Chrome;
use input::touch::{Insets, Layout, Side};
use page::{control, flight, menu, step};
use serde_json::{Value, json};

/// A 4.7-inch phone in landscape, CSS pixels (input::touch's tests).
const PHONE: (u32, u32) = (667, 375);
/// An 11-inch tablet in landscape.
const TABLET: (u32, u32) = (1210, 834);

fn emulate(chrome: &mut Chrome, (width, height): (u32, u32)) -> io::Result<()> {
    let landscape = width > height;
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": width, "height": height, "deviceScaleFactor": 1, "mobile": true,
            "screenWidth": width, "screenHeight": height,
            "screenOrientation": if landscape {
                json!({"type": "landscapePrimary", "angle": 90})
            } else {
                json!({"type": "portraitPrimary", "angle": 0})
            },
        }),
    )?;
    Ok(())
}

/// The page on a phone, its picture complete.
fn open(query: &str) -> io::Result<(gallery::Server, Chrome)> {
    page::fixed(query);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let mut chrome = Chrome::launch(PHONE.0, PHONE.1, browser::Renderer::of_test()?)?;
    emulate(&mut chrome, PHONE)?;
    chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    chrome.open(&format!("http://localhost:{}/?{query}", server.port))?;
    chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
    Ok((server, chrome))
}

/// The thumbs on the screen, by id, and where each is.
struct Hands {
    down: BTreeMap<u32, (f64, f64)>,
}

impl Hands {
    fn new() -> Hands {
        Hands { down: BTreeMap::new() }
    }

    fn send(&self, chrome: &mut Chrome, kind: &str) -> io::Result<()> {
        let points: Vec<Value> = self.down.iter().map(|(&id, &(x, y))| json!({"id": id, "x": x, "y": y})).collect();
        chrome.devtools("Input.dispatchTouchEvent", json!({"type": kind, "touchPoints": points}))?;
        Ok(())
    }

    fn press(&mut self, chrome: &mut Chrome, id: u32, at: (f64, f64)) -> io::Result<()> {
        self.down.insert(id, at);
        self.send(chrome, "touchStart")
    }

    fn slide(&mut self, chrome: &mut Chrome, id: u32, at: (f64, f64)) -> io::Result<()> {
        self.down.insert(id, at);
        self.send(chrome, "touchMove")
    }

    /// Moves several thumbs at once.
    fn slide_all(&mut self, chrome: &mut Chrome, to: &[(u32, (f64, f64))]) -> io::Result<()> {
        for &(id, at) in to {
            self.down.insert(id, at);
        }
        self.send(chrome, "touchMove")
    }

    /// Lifts one thumb; the others stay.
    fn lift(&mut self, chrome: &mut Chrome, id: u32) -> io::Result<()> {
        self.down.remove(&id);
        if self.down.is_empty() { self.send(chrome, "touchEnd") } else { self.send(chrome, "touchMove") }
    }

    fn cancel(&mut self, chrome: &mut Chrome) -> io::Result<()> {
        self.down.clear();
        self.send(chrome, "touchCancel")
    }

    /// Presses and lets go, as a tap.
    fn tap(&mut self, chrome: &mut Chrome, id: u32, at: (f64, f64)) -> io::Result<()> {
        self.press(chrome, id, at)?;
        self.lift(chrome, id)
    }
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Left => "left",
        Side::Right => "right",
    }
}

/// The middle of a control, from the page: and that it is the topmost
/// thing there but the controls' own overlay, which takes no events.
fn at(chrome: &mut Chrome, side: Side, control: &str) -> io::Result<(f64, f64)> {
    let selector = format!("#touch .tc[data-side={}][data-control={control}]", side_name(side));
    centre(chrome, &selector)
}

fn centre(chrome: &mut Chrome, selector: &str) -> io::Result<(f64, f64)> {
    let r = chrome.evaluate(&format!(
        "(() => {{ const e = document.querySelector({selector:?}); if (!e || e.hidden) return null; \
         const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }})()"
    ))?;
    match (r[0].as_f64(), r[1].as_f64()) {
        (Some(x), Some(y)) => Ok((x, y)),
        _ => Err(io::Error::other(format!("{selector} is not shown"))),
    }
}

fn pad(chrome: &mut Chrome, side: Side) -> io::Result<(f64, f64)> {
    centre(chrome, &format!("#touch .tpad[data-side={}]", side_name(side)))
}

fn touch_state(chrome: &mut Chrome) -> io::Result<Value> {
    chrome.evaluate("JSON.parse(document.body.dataset.touch ?? 'null')")
}

/// CSS pixels a millimetre, as the page lays the controls out.
fn mm(chrome: &mut Chrome) -> io::Result<f64> {
    Ok(touch_state(chrome)?["mm"].as_f64().unwrap_or(f64::NAN))
}

/// The flight and the airspeed, in one call.
fn seen(chrome: &mut Chrome) -> io::Result<(Value, f64)> {
    let v = chrome.evaluate("[JSON.parse(document.body.dataset.flight ?? '{}'), Number(document.getElementById('ias').textContent)]")?;
    Ok((v[0].clone(), v[1].as_f64().unwrap_or(f64::NAN)))
}

/// `n` steps of the flight, asked for at once.
fn steps_at_once(chrome: &mut Chrome, n: usize) -> io::Result<()> {
    chrome
        .evaluate(&format!(
            "new Promise(done => {{ document.body.dataset.steps = '{n}'; \
             const wait = () => document.body.dataset.steps === '0' ? done(true) : requestAnimationFrame(wait); \
             requestAnimationFrame(wait); }})"
        ))
        .map(|_| ())
}

fn steps(chrome: &mut Chrome, n: usize) -> io::Result<()> {
    steps_at_once(chrome, n)
}

/// Lets the page draw a frame or two, for a tap to be seen.
fn settle(chrome: &mut Chrome) -> io::Result<()> {
    page::frames(chrome, 3)
}

fn offset((x, y): (f64, f64), dx: f64, dy: f64) -> (f64, f64) {
    (x + dx, y + dy)
}

fn heading(chrome: &mut Chrome) -> io::Result<f64> {
    Ok(flight(chrome)?["heading"].as_f64().unwrap_or(f64::NAN))
}

fn turned(from: f64, to: f64) -> f64 {
    (to - from + 540.0).rem_euclid(360.0) - 180.0
}

fn snapshot(chrome: &mut Chrome, name: &str) -> io::Result<()> {
    if let Some(dir) = std::env::var_os("TEST_UNDECLARED_OUTPUTS_DIR") {
        std::fs::write(Path::new(&dir).join(format!("{name}.png")), chrome.screenshot()?)?;
    }
    Ok(())
}

/// Every control is where the pure layout puts it for this viewport, so
/// that what the reach test holds of the layout holds of the page.
fn placed_as_laid_out(chrome: &mut Chrome, when: &str) -> io::Result<()> {
    let page = chrome.evaluate(
        "({width: innerWidth, height: innerHeight, controls: [...document.querySelectorAll('#touch .tc:not([hidden])')].map(e => { \
           const r = e.getBoundingClientRect(); return [e.dataset.side, e.dataset.control, r.left, r.top, r.right, r.bottom]; })})",
    )?;
    let (width, height) = (page["width"].as_f64().unwrap(), page["height"].as_f64().unwrap());
    let layout = Layout::new(width, height, Insets::default());
    let controls = page["controls"].as_array().unwrap();
    let flying = layout.controls.iter().filter(|(_, c, _)| input::touch::visible(*c, false)).count();
    assert_eq!(controls.len(), flying, "{when}: the page's controls: {controls:?}");
    for c in controls {
        let side = if c[0] == "left" { Side::Left } else { Side::Right };
        let (_, _, r) = layout.controls.iter().find(|(s, k, _)| *s == side && k.name() == c[1]).unwrap();
        for (got, want) in [(&c[2], r.left), (&c[3], r.top), (&c[4], r.right), (&c[5], r.bottom)] {
            assert!((got.as_f64().unwrap() - want).abs() < 0.6, "{when}: {c} is not at {r:?}");
        }
    }
    Ok(())
}

#[test]
fn a_takeoff_and_a_turn_by_touch() -> io::Result<()> {
    let (_server, mut chrome) = open(&format!("still&stepped&{}", page::DAY))?;
    let chrome = &mut chrome;
    let hands = &mut Hands::new();
    page::until(chrome, "document.getElementById('rpm').textContent > 0", 100)?;
    // The first touch shows the controls, if a phone's pointer had not.
    hands.tap(chrome, 9, (PHONE.0 as f64 / 2.0, 40.0))?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    let mm = mm(chrome)?;
    let runway = heading(chrome)?;

    // Full throttle: the left strip pushed up its whole travel.
    let strip = at(chrome, Side::Left, "throttle")?;
    hands.press(chrome, 1, strip)?;
    hands.slide(chrome, 1, offset(strip, 0.0, -31.0 * mm))?;
    settle(chrome)?;
    hands.lift(chrome, 1)?;
    settle(chrome)?;
    assert_eq!(control(chrome, "throttle")?, 1.0, "the throttle stays where the strip left it");
    snapshot(chrome, "takeoff")?;

    // The left thumb on the stick, the right on the pedals, holding the
    // runway's heading; rotate at 55 knots and climb at about 70.
    let (stick, pedals) = (pad(chrome, Side::Left)?, pad(chrome, Side::Right)?);
    hands.press(chrome, 1, stick)?;
    hands.press(chrome, 2, pedals)?;
    // The thumbs move every fifth of a second, as a pilot's might.
    let mut airborne = None;
    for n in 0..300 {
        let (f, ias) = seen(chrome)?;
        eprintln!("height {:.1} m, {ias} kt, bank {}, heading {}", f["datum_height"].as_f64().unwrap_or(0.0), f["bank"], f["heading"]);
        let error = turned(runway, f["heading"].as_f64().unwrap());
        let rudder = (-error * 1.5).clamp(-12.0, 12.0);
        let pull = if ias < 55.0 { 0.0 } else { (2.5 + (ias - 68.0) * 0.15).clamp(-2.0, 6.0) };
        hands.slide_all(chrome, &[(2, offset(pedals, rudder * mm, 0.0)), (1, offset(stick, 0.0, pull * mm))])?;
        steps_at_once(chrome, 2)?;
        if f["datum_height"].as_f64().unwrap_or(0.0) > 30.0 {
            airborne = Some(n);
            break;
        }
    }
    let airborne = airborne.ok_or_else(|| io::Error::other("not 30 m up after a minute of take-off run"))?;
    assert!(airborne > 25, "airborne after only {} s", airborne as f64 / 5.0);
    assert!(turned(runway, heading(chrome)?).abs() < 15.0, "off the runway's heading by {}", turned(runway, heading(chrome)?));
    hands.lift(chrome, 2)?;
    // On up to 60 m, wings level.
    for _ in 0..100 {
        let (f, ias) = seen(chrome)?;
        eprintln!("height {:.1} m, {ias} kt, bank {}, heading {}", f["datum_height"].as_f64().unwrap_or(0.0), f["bank"], f["heading"]);
        if f["datum_height"].as_f64().unwrap_or(0.0) > 60.0 {
            break;
        }
        let pull = (2.5 + (ias - 68.0) * 0.15).clamp(-2.0, 6.0);
        let roll = (-f["bank"].as_f64().unwrap() * 0.6).clamp(-6.0, 6.0);
        hands.slide(chrome, 1, offset(stick, roll * mm, pull * mm))?;
        steps_at_once(chrome, 2)?;
    }
    snapshot(chrome, "climb")?;

    // A turn to the right: banked 20 degrees for ten seconds, then
    // level, holding the climb.
    let before = heading(chrome)?;
    assert!(flight(chrome)?["datum_height"].as_f64().unwrap() > 60.0, "not 60 m up");
    for n in 0..75 {
        let (f, ias) = seen(chrome)?;
        eprintln!("height {:.1} m, {ias} kt, bank {}, heading {}", f["datum_height"].as_f64().unwrap_or(0.0), f["bank"], f["heading"]);
        let pull = (2.5 + (ias - 68.0) * 0.15).clamp(-2.0, 6.0);
        let bank = if n < 50 { 20.0 } else { 0.0 };
        let roll = ((bank - f["bank"].as_f64().unwrap()) * 0.6).clamp(-6.0, 6.0);
        let point = offset(stick, roll * mm, pull * mm);
        hands.slide(chrome, 1, point)?;
        steps_at_once(chrome, 2)?;
    }
    let turn = turned(before, heading(chrome)?);
    assert!(turn > 15.0, "turned {turn} degrees");
    let height = flight(chrome)?["datum_height"].as_f64().unwrap();
    assert!(height > 30.0, "down to {height} m in the turn");
    hands.lift(chrome, 1)?;
    step(chrome)?;
    assert_eq!(control(chrome, "pitch")?, 0.0, "the stick centres when the thumb lifts");
    Ok(())
}

/// Moves the pause menu's focus to the row `label` with this side's d-pad
/// and selects it with its OK.
fn choose(chrome: &mut Chrome, hands: &mut Hands, side: Side, label: &str) -> io::Result<()> {
    let rows = page::pause(chrome)?["rows"].clone();
    let target = rows
        .as_array()
        .and_then(|r| r.iter().position(|row| row.as_str().is_some_and(|s| s.contains(label))))
        .ok_or_else(|| io::Error::other(format!("no {label} in {rows}")))?;
    for _ in 0..rows.as_array().unwrap().len() + 1 {
        let focus = page::pause(chrome)?["focus"].as_u64().unwrap() as usize;
        if focus == target {
            break;
        }
        let way = if focus < target { "down" } else { "up" };
        let point = at(chrome, side, way)?;
        hands.tap(chrome, 3, point)?;
        settle(chrome)?;
    }
    assert_eq!(page::pause(chrome)?["focus"].as_u64(), Some(target as u64), "{side:?} d-pad to {label}");
    let point = at(chrome, side, "brake")?;
    hands.tap(chrome, 3, point)?;
    settle(chrome)
}

fn wait_menu(chrome: &mut Chrome, title: &str) -> io::Result<()> {
    chrome.wait_for(&format!("document.body.dataset.menu === {title:?}"), chrome.patience()).map(|_| ())
}

/// Everything from one side: flying, the view, the actions, the menu to
/// a nearby airport and back, full screen.
fn one_side(chrome: &mut Chrome, side: Side) -> io::Result<()> {
    let hands = &mut Hands::new();
    let mm = mm(chrome)?;
    let s = side_name(side);

    // The throttle a third open.
    let strip = at(chrome, side, "throttle")?;
    hands.press(chrome, 1, strip)?;
    hands.slide(chrome, 1, offset(strip, 0.0, -10.0 * mm))?;
    settle(chrome)?;
    hands.lift(chrome, 1)?;
    settle(chrome)?;
    let throttle = control(chrome, "throttle")?;
    assert!((throttle - 1.0 / 3.0).abs() < 0.02, "{s}: throttle {throttle}");
    step(chrome)?;
    assert!(!flight(chrome)?["parking_brake"].as_bool().unwrap(), "{s}: the throttle takes the parking brake off");

    // The stick, back and right.
    let centre = pad(chrome, side)?;
    hands.press(chrome, 1, centre)?;
    hands.slide(chrome, 1, offset(centre, 8.0 * mm, 8.0 * mm))?;
    step(chrome)?;
    assert!(control(chrome, "pitch")? > 0.2 && control(chrome, "roll")? > 0.2, "{s}: the stick");
    hands.lift(chrome, 1)?;
    step(chrome)?;
    assert_eq!((control(chrome, "pitch")?, control(chrome, "roll")?), (0.0, 0.0), "{s}: the stick centres");

    // The brakes, steering left as the thumb slides.
    let brake = at(chrome, side, "brake")?;
    hands.press(chrome, 1, brake)?;
    hands.slide(chrome, 1, offset(brake, -12.0 * mm, 0.0))?;
    step(chrome)?;
    assert_eq!(control(chrome, "brake")?, 1.0, "{s}: the brakes");
    assert!(control(chrome, "yaw")? < -0.5, "{s}: steering left on the brakes");
    hands.lift(chrome, 1)?;
    step(chrome)?;
    assert_eq!((control(chrome, "brake")?, control(chrome, "yaw")?), (0.0, 0.0), "{s}: the brakes off");

    // Trim, held: nose down, then up again.
    let trim = control(chrome, "trim")?;
    let point = at(chrome, side, "up")?;
    hands.press(chrome, 1, point)?;
    steps(chrome, 5)?;
    hands.lift(chrome, 1)?;
    assert!(control(chrome, "trim")? < trim, "{s}: trim nose down");
    let point = at(chrome, side, "down")?;
    hands.press(chrome, 1, point)?;
    steps(chrome, 5)?;
    hands.lift(chrome, 1)?;
    assert!((control(chrome, "trim")? - trim).abs() < 0.02, "{s}: trim back up");

    // Flaps a notch down and up.
    let point = at(chrome, side, "right")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert!((control(chrome, "flaps")? - 1.0 / 3.0).abs() < 1e-6, "{s}: flaps down a notch");
    let point = at(chrome, side, "left")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert_eq!(control(chrome, "flaps")?, 0.0, "{s}: flaps up");

    // The view: the next camera; look about over the sky with this
    // thumb, and back to straight ahead.
    let camera = flight(chrome)?["camera"].clone();
    let point = at(chrome, side, "view")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert_ne!(flight(chrome)?["camera"], camera, "{s}: the view");
    let sky = (PHONE.0 as f64 / 2.0 + if side == Side::Left { -10.0 } else { 10.0 }, 40.0);
    hands.press(chrome, 1, sky)?;
    hands.slide(chrome, 1, offset(sky, 15.0 * mm, 0.0))?;
    steps(chrome, 3)?;
    hands.lift(chrome, 1)?;
    assert!(flight(chrome)?["look"][0].as_f64().unwrap() > 0.1, "{s}: looking right");
    let point = at(chrome, side, "recenter")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert_eq!(flight(chrome)?["look"], json!([0.0, 0.0]), "{s}: recentred");
    let point = at(chrome, side, "view")?;
    hands.tap(chrome, 1, point)?;
    let point = at(chrome, side, "view")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert_eq!(flight(chrome)?["camera"], camera, "{s}: round the views");

    // Aircraft Actions, open and closed.
    let point = at(chrome, side, "actions")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert_eq!(flight(chrome)?["actions"], true, "{s}: Aircraft Actions open");
    let point = at(chrome, side, "actions")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert_eq!(flight(chrome)?["actions"], false, "{s}: Aircraft Actions closed");

    // The menu: Airport, Nearby Airports, down the list past the first,
    // that one; back up, and resume there.
    let point = at(chrome, side, "pause")?;
    hands.tap(chrome, 1, point)?;
    wait_menu(chrome, "Paused")?;
    assert!(at(chrome, side, "back").is_ok(), "{s}: Back shows in a menu");
    assert!(at(chrome, side, "throttle").is_err(), "{s}: the throttle hides in a menu");
    choose(chrome, hands, side, "Airport / runway")?;
    wait_menu(chrome, "Airport / runway")?;
    choose(chrome, hands, side, "Nearby Airports")?;
    wait_menu(chrome, "Nearby Airports")?;
    chrome.wait_for("JSON.parse(document.body.dataset.pause).actions.some(a => a.kind === 'nearby-airport')", chrome.patience())?;
    let nearby: Vec<String> = page::pause(chrome)?["actions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["kind"] == "nearby-airport")
        .map(|a| a["value"].as_str().unwrap().to_string())
        .collect();
    let pick = nearby.get(if side == Side::Left { 2 } else { 3 }).cloned().expect("four airports near Palo Alto");
    let row = page::pause(chrome)?["rows"].as_array().unwrap().iter().find(|r| r.as_str().unwrap().contains(&pick)).unwrap().as_str().unwrap().to_string();
    choose(chrome, hands, side, &row)?;
    wait_menu(chrome, "Airport / runway")?;
    if side == Side::Left {
        snapshot(chrome, "phone-menu")?;
    }
    let point = at(chrome, side, "back")?;
    hands.tap(chrome, 1, point)?;
    wait_menu(chrome, "Paused")?;
    choose(chrome, hands, side, "Resume")?;
    chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;
    assert_eq!(flight(chrome)?["airport"], pick.as_str(), "{s}: starts at the airport chosen");
    Ok(())
}

#[test]
fn each_side_alone_works_everything() -> io::Result<()> {
    let query = format!("still&stepped&{}", page::DAY);
    let (_server, mut chrome) = open(&query)?;
    let chrome = &mut chrome;
    page::until(chrome, "document.getElementById('rpm').textContent > 0", 100)?;
    let hands = &mut Hands::new();
    hands.tap(chrome, 9, (PHONE.0 as f64 / 2.0, 40.0))?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    placed_as_laid_out(chrome, "a phone")?;
    snapshot(chrome, "phone")?;

    for side in [Side::Left, Side::Right] {
        one_side(chrome, side)?;
        // Back at Palo Alto, on its parking brake, for the other side.
        chrome.evaluate(&format!("flightsimScene({:?})", format!("airport=KPAO&{query}")))?;
        chrome.wait_for("JSON.parse(document.body.dataset.flight ?? '{}').airport === 'KPAO'", chrome.patience())?;
    }

    // What lets go of the thumbs. Throttle open, trimmed, then the stick,
    // the brakes and a strip held, and the touches cancelled: stick and
    // brakes let go, throttle and trim where they were.
    let mm = mm(chrome)?;
    let strip = at(chrome, Side::Right, "throttle")?;
    hands.press(chrome, 1, strip)?;
    hands.slide(chrome, 1, offset(strip, 0.0, -15.0 * mm))?;
    let point = pad(chrome, Side::Left)?;
    hands.press(chrome, 2, point)?;
    let point = offset(pad(chrome, Side::Left)?, 0.0, 10.0 * mm);
    hands.slide(chrome, 2, point)?;
    let point = at(chrome, Side::Left, "brake")?;
    hands.press(chrome, 3, point)?;
    step(chrome)?;
    let (throttle, trim) = (control(chrome, "throttle")?, control(chrome, "trim")?);
    assert!(throttle > 0.4 && control(chrome, "pitch")? > 0.3 && control(chrome, "brake")? == 1.0);
    hands.cancel(chrome)?;
    step(chrome)?;
    assert_eq!((control(chrome, "pitch")?, control(chrome, "brake")?), (0.0, 0.0), "a cancel lets go");
    assert_eq!((control(chrome, "throttle")?, control(chrome, "trim")?), (throttle, trim), "a cancel keeps throttle and trim");

    // A turn of the screen: the stick held, then portrait.
    let stick = pad(chrome, Side::Left)?;
    hands.press(chrome, 1, stick)?;
    hands.slide(chrome, 1, offset(stick, 0.0, 10.0 * mm))?;
    step(chrome)?;
    assert!(control(chrome, "pitch")? > 0.3);
    emulate(chrome, (PHONE.1, PHONE.0))?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).fingers.length === 0", chrome.patience())?;
    step(chrome)?;
    assert_eq!(control(chrome, "pitch")?, 0.0, "a turn of the screen lets go");
    hands.lift(chrome, 1)?;
    emulate(chrome, PHONE)?;
    chrome.wait_for(&format!("innerWidth === {}", PHONE.0), chrome.patience())?;
    settle(chrome)?;
    placed_as_laid_out(chrome, "turned back")?;

    // A menu opening: the stick held, the other thumb on MENU.
    hands.press(chrome, 1, stick)?;
    hands.slide(chrome, 1, offset(stick, 0.0, 10.0 * mm))?;
    step(chrome)?;
    let point = at(chrome, Side::Right, "pause")?;
    hands.tap(chrome, 2, point)?;
    wait_menu(chrome, "Paused")?;
    hands.slide(chrome, 1, offset(stick, 0.0, 12.0 * mm))?;
    settle(chrome)?;
    assert_eq!(touch_state(chrome)?["fingers"], json!([]), "a menu opening lets go");
    hands.lift(chrome, 1)?;
    let point = at(chrome, Side::Right, "pause")?;
    hands.tap(chrome, 2, point)?;
    chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;
    step(chrome)?;
    assert_eq!(control(chrome, "pitch")?, 0.0, "the stick let go behind the menu");

    // Full screen, by the key and by the button of each side, and the
    // controls where the layout puts them in it.
    let full = "!!document.fullscreenElement";
    let windowed = "!document.fullscreenElement";
    assert_eq!(touch_state(chrome)?["fullscreen_available"], true);
    chrome.key("KeyY", true)?;
    chrome.key("KeyY", false)?;
    chrome.wait_for(full, chrome.patience())?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).fullscreen === true", chrome.patience())?;
    settle(chrome)?;
    placed_as_laid_out(chrome, "full screen")?;
    chrome.key("KeyY", true)?;
    chrome.key("KeyY", false)?;
    chrome.wait_for(windowed, chrome.patience())?;
    for side in [Side::Left, Side::Right] {
        let point = at(chrome, side, "fullscreen")?;
        hands.tap(chrome, 1, point)?;
        chrome.wait_for(full, chrome.patience())?;
        // Both sides' controls say so.
        chrome.wait_for("document.querySelectorAll('#touch .tc.on[data-control=fullscreen]').length === 2", chrome.patience())?;
        let point = at(chrome, side, "fullscreen")?;
        hands.tap(chrome, 1, point)?;
        chrome.wait_for(windowed, chrome.patience())?;
    }
    // From the pause menu's row, worked by touch.
    let point = at(chrome, Side::Left, "pause")?;
    hands.tap(chrome, 2, point)?;
    wait_menu(chrome, "Paused")?;
    choose(chrome, hands, Side::Left, "Full screen")?;
    chrome.wait_for(full, chrome.patience())?;
    choose(chrome, hands, Side::Right, "Full screen")?;
    chrome.wait_for(windowed, chrome.patience())?;
    let point = at(chrome, Side::Left, "back")?;
    hands.tap(chrome, 2, point)?;
    chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;

    // On a tablet: the same millimetres, larger pixels.
    emulate(chrome, TABLET)?;
    chrome.wait_for(&format!("innerWidth === {}", TABLET.0), chrome.patience())?;
    settle(chrome)?;
    placed_as_laid_out(chrome, "a tablet")?;
    snapshot(chrome, "tablet")?;

    assert_eq!(menu(chrome)?, "");
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}
