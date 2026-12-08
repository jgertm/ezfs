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
use input::touch::{Insets, Layout, Mode, Side};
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

/// Whether a control is not shown now, asked at once: `at` waits for
/// one to come.
fn hidden(chrome: &mut Chrome, side: Side, control: &str) -> io::Result<bool> {
    let selector = format!("#touch .tc[data-side={}][data-control={control}]", side_name(side));
    let shown = chrome.evaluate(&format!("(() => {{ const e = document.querySelector({selector:?}); return !!e && !e.hidden && !e.hasAttribute('data-unplaced'); }})()"))?;
    Ok(shown.as_bool() != Some(true))
}

fn centre(chrome: &mut Chrome, selector: &str) -> io::Result<(f64, f64)> {
    // A control comes with its mode a frame or two after the mode's
    // change (a menu opening): waited for, not taken for missing. A
    // tap right after a menu opened found the d-pad not yet shown.
    let shown = format!("(() => {{ const e = document.querySelector({selector:?}); return !!e && !e.hidden && !e.hasAttribute('data-unplaced'); }})()");
    if chrome.wait_for(&shown, std::time::Duration::from_secs(5)).is_err() {
        return Err(io::Error::other(format!("{selector} is not shown")));
    }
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
        "({width: innerWidth, height: innerHeight, mode: JSON.parse(document.body.dataset.touch).mode, \
           safe: (r => [r.left, r.top, innerWidth - r.right, innerHeight - r.bottom])(document.querySelector('#touch-safe').getBoundingClientRect()), \
           controls: [...document.querySelectorAll('#touch .tc:not([hidden])')].map(e => { \
           const r = e.getBoundingClientRect(); return [e.dataset.side, e.dataset.control, r.left, r.top, r.right, r.bottom]; })})",
    )?;
    let (width, height) = (page["width"].as_f64().unwrap(), page["height"].as_f64().unwrap());
    let mode = match page["mode"].as_str().unwrap() {
        "menu" => Mode::Menu,
        "actions" => Mode::Actions,
        _ => Mode::Flight,
    };
    let safe = &page["safe"];
    let insets = Insets { left: safe[0].as_f64().unwrap(), top: safe[1].as_f64().unwrap(), right: safe[2].as_f64().unwrap(), bottom: safe[3].as_f64().unwrap() };
    let layout = Layout::new(width, height, insets, mode);
    let controls = page["controls"].as_array().unwrap();
    // The page shows the layout's controls but those not in use now
    // (`input::touch::view::Status::shows`), each where it says.
    assert!(controls.len() <= layout.controls.len() && controls.len() + 3 >= layout.controls.len(), "{when}: the page's controls: {controls:?}");
    for c in controls {
        let side = if c[0] == "left" { Side::Left } else { Side::Right };
        let (_, _, r) = layout.controls.iter().find(|(s, k, _)| *s == side && k.name() == c[1]).unwrap();
        for (got, want) in [(&c[2], r.left), (&c[3], r.top), (&c[4], r.right), (&c[5], r.bottom)] {
            assert!((got.as_f64().unwrap() - want).abs() < 0.6, "{when}: {c} is not at {r:?}");
        }
    }
    Ok(())
}

/// Nothing shown of the controls (buttons, strips, pads) lies over a
/// row of the menu or the instruments' strip, as the page draws them.
fn clear(chrome: &mut Chrome, when: &str) -> io::Result<()> {
    let v = chrome.evaluate(
        "({drawn: JSON.parse(document.body.dataset.touch).drawn, \
           controls: [...document.querySelectorAll('#touch .tc:not([hidden]), #touch .tpad')].filter(e => getComputedStyle(e).display !== 'none' && !e.hasAttribute('data-unplaced')).map(e => { \
           const r = e.getBoundingClientRect(); return [e.dataset.side + ' ' + (e.dataset.control ?? 'pad'), r.left, r.top, r.right, r.bottom]; })})",
    )?;
    let rect = |r: &Value| (r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap());
    let drawn: Vec<(String, (f64, f64, f64, f64))> = v["drawn"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, r)| (format!("row {i}"), rect(r)))
        .chain(v["drawn"]["strip"].as_array().map(|_| ("the strip".to_string(), rect(&v["drawn"]["strip"]))))
        .chain(v["drawn"]["list"].as_array().map(|_| ("the Actions list".to_string(), rect(&v["drawn"]["list"]))))
        .collect();
    assert!(!drawn.is_empty(), "{when}: nothing drawn to check");
    for c in v["controls"].as_array().unwrap() {
        let (l, t, r, b) = (c[1].as_f64().unwrap(), c[2].as_f64().unwrap(), c[3].as_f64().unwrap(), c[4].as_f64().unwrap());
        for (name, (dl, dt, dr, db)) in &drawn {
            assert!(r <= *dl || *dr <= l || b <= *dt || *db <= t, "{when}: {} over {name} at {:?}", c[0], (dl, dt, dr, db));
        }
    }
    Ok(())
}

/// Every control shown has a label, at the menu's one text size (11
/// CSS px, a font pixel on whole device pixels), drawn whole (no reduced
/// opacity); and each label reads whatever is behind it. Each is drawn
/// over flat white, flat black and a bright sky's gradient in turn, in
/// place of the picture: its glyphs and their halo are the same pixels
/// over all three (the halo is opaque), and the glyphs stand at least
/// 7 : 1 (WCAG 2.2) against the halo. The picture drawn has no part in
/// it, so no change to the scene can fail it.
fn labelled(chrome: &mut Chrome, when: &str) -> io::Result<()> {
    let v = chrome.evaluate(
        "({ratio: devicePixelRatio, labels: [...document.querySelectorAll('#touch .tc:not([hidden]), #touch .tpad:not(.touched)')] \
           .filter(e => getComputedStyle(e).display !== 'none' && !e.hasAttribute('data-unplaced')) \
           .map(e => { const s = e.querySelector('span'), r = s.getBoundingClientRect(), cs = getComputedStyle(s); \
             return {name: e.dataset.side + ' ' + (e.dataset.control ?? 'pad'), text: s.textContent.trim(), size: parseFloat(cs.fontSize), \
               opacity: Number(getComputedStyle(e).opacity), rect: [r.left, r.top, r.right, r.bottom]}; })})",
    )?;
    let ratio = v["ratio"].as_f64().unwrap();
    let wanted = 11.0 * ratio.round().max(1.0) / ratio;
    let labels = v["labels"].as_array().unwrap();
    assert!(!labels.is_empty(), "{when}: no controls shown");
    // The page over each backdrop in turn, between the picture and the
    // controls.
    let mut shots = Vec::new();
    for backdrop in ["#ffffff", "#000000", "linear-gradient(to right, #ffffff, #96afcd, #fff6d8, #ffffff)"] {
        chrome.evaluate(&format!(
            "(() => {{ let d = document.getElementById('backdrop'); if (!d) {{ d = document.createElement('div'); d.id = 'backdrop'; \
               d.style.cssText = 'position:fixed;inset:0;z-index:9;pointer-events:none'; document.body.append(d); }} \
               d.style.background = {backdrop:?}; return true; }})()"
        ))?;
        page::frames(chrome, 2)?;
        shots.push(gallery::pixels(&chrome.screenshot()?).map_err(io::Error::other)?);
    }
    chrome.evaluate("document.getElementById('backdrop').remove(), true")?;
    let width = shots[0].0;
    let scale = width as f64 / number(chrome, "innerWidth")?;
    let luminance = |p: [u8; 3]| {
        let lin = |c: u8| {
            let c = c as f64 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(p[0]) + 0.7152 * lin(p[1]) + 0.0722 * lin(p[2])
    };
    for l in labels {
        let name = l["name"].as_str().unwrap();
        assert!(!l["text"].as_str().unwrap().is_empty(), "{when}: {name} has no label");
        let size = l["size"].as_f64().unwrap();
        assert!((size - wanted).abs() < 0.05, "{when}: {name}'s label is {size} px, not {wanted}");
        assert_eq!(l["opacity"].as_f64(), Some(1.0), "{when}: {name} is drawn faded");
        let r: Vec<f64> = l["rect"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap() * scale).collect();
        let height = shots[0].1.len() / width;
        let at: Vec<usize> = (r[1].max(0.0) as usize..(r[3] as usize).min(height))
            .flat_map(|y| (r[0].max(0.0) as usize..(r[2] as usize).min(width)).map(move |x| y * width + x))
            .collect();
        // The pixels the backdrop does not reach: the glyphs and the halo.
        let same = |i: usize| (0..3).all(|c| {
            let v = shots.iter().map(|(_, p)| p[i][c] as i32);
            v.clone().max().unwrap() - v.min().unwrap() <= 6
        });
        let mut kept: Vec<f64> = at.iter().filter(|&&i| same(i)).map(|&i| luminance(shots[1].1[i])).collect();
        assert!(kept.len() >= 20, "{when}: {name}'s label has no halo of its own");
        kept.sort_by(f64::total_cmp);
        let (dark, light) = (kept[kept.len() / 100], kept[kept.len() - 1 - kept.len() / 100]);
        let contrast = (light + 0.05) / (dark + 0.05);
        assert!(contrast >= 7.0, "{when}: {name}'s label reads {contrast:.1} : 1 against its halo");
        // The glyphs are on the halo: over black, what is bright is the
        // same over white, but for a tenth (YAW's knob, under its label,
        // is a control's own part and shows the backdrop at its edges). Each
        // label's contrast is in the outputs' `contrast.txt`.
        let bright = at.iter().filter(|&&i| luminance(shots[1].1[i]) > light / 2.0).count();
        let loose = at.iter().filter(|&&i| luminance(shots[1].1[i]) > light / 2.0 && !same(i)).count();
        assert!(loose * 10 <= bright, "{when}: {name}: {loose} of its {bright} glyph pixels show the backdrop through");
        if let Some(dir) = std::env::var_os("TEST_UNDECLARED_OUTPUTS_DIR") {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(Path::new(&dir).join("contrast.txt"))?;
            writeln!(f, "{when}: {name} {contrast:.1} : 1, {loose} of {bright} loose")?;
        }
    }
    Ok(())
}

/// The instruments' overlay flying with the touch controls: at the foot
/// of the picture, within the safe area, so that the top is clear; its
/// readouts at the reduced size (a font pixel one and a half device
/// pixels, rounded down, at least two), its labels at the one size; and
/// no aileron or rudder trim in it.
fn overlay(chrome: &mut Chrome, when: &str) -> io::Result<()> {
    let v = chrome.evaluate(
        "({drawn: JSON.parse(document.body.dataset.touch).drawn, height: innerHeight, ratio: devicePixelRatio, \
           safe: document.getElementById('touch-safe').getBoundingClientRect().bottom})",
    )?;
    let strip: Vec<f64> = v["drawn"]["strip"].as_array().unwrap_or_else(|| panic!("{when}: no strip")).iter().map(|x| x.as_f64().unwrap()).collect();
    let (height, safe) = (v["height"].as_f64().unwrap(), v["safe"].as_f64().unwrap());
    assert!(strip[3] <= safe + 0.5, "{when}: the strip at {strip:?} below the safe area's foot {safe}");
    assert!(strip[1] >= 0.3 * height, "{when}: the strip at {strip:?} in the top of the picture");
    assert!(strip[3] >= 0.45 * height, "{when}: the strip at {strip:?} not at the foot");
    let k = v["ratio"].as_f64().unwrap().round().max(1.0);
    let sizes: Vec<f64> = v["drawn"]["sizes"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    let readout = 8.0 * (1.5 * k).floor().max(2.0) / v["ratio"].as_f64().unwrap();
    assert!((sizes[0] - readout).abs() < 0.05 && (sizes[1] - 8.0 * k / v["ratio"].as_f64().unwrap()).abs() < 0.05, "{when}: sizes {sizes:?}");
    let shows = v["drawn"]["shows"].to_string();
    assert!(!shows.contains("AIL TRIM") && !shows.contains("RUD TRIM") && shows.contains("TRIM"), "{when}: the strip shows {shows}");
    assert_eq!(v["drawn"]["shows"], json!(["IAS KT", "ALT FT", "HDG", "VS FPM", "TRIM", "FLAPS"]), "{when}: the strip shows six on touch");
    Ok(())
}

fn number(chrome: &mut Chrome, expression: &str) -> io::Result<f64> {
    page::number(chrome, expression)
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

    // Full throttle: the strip on the right pushed up its whole travel.
    let strip = at(chrome, Side::Right, "throttle")?;
    hands.press(chrome, 1, strip)?;
    hands.slide(chrome, 1, offset(strip, 0.0, -31.0 * mm))?;
    settle(chrome)?;
    hands.lift(chrome, 1)?;
    settle(chrome)?;
    assert_eq!(control(chrome, "throttle")?, 1.0, "the throttle stays where the strip left it");
    snapshot(chrome, "takeoff")?;

    // The left thumb on the stick, the right on YAW, holding the
    // runway's heading; rotate at 55 knots and climb at about 70.
    let (stick, pedals) = (pad(chrome, Side::Left)?, at(chrome, Side::Right, "yaw")?);
    hands.press(chrome, 1, stick)?;
    hands.press(chrome, 2, pedals)?;
    // The thumbs move every fifth of a second, as a pilot's might.
    let mut airborne = None;
    for n in 0..300 {
        let (f, ias) = seen(chrome)?;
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
    // TRIM LEVEL: the pitch trim set for level flight at this power, a
    // few frames after the tap.
    let trim = control(chrome, "trim")?;
    let key = at(chrome, Side::Right, "level")?;
    hands.tap(chrome, 3, key)?;
    for _ in 0..10 {
        if control(chrome, "trim")? != trim {
            break;
        }
        page::frames(chrome, 2)?;
    }
    assert_ne!(control(chrome, "trim")?, trim, "TRIM LEVEL sets the trim");
    Ok(())
}

/// Moves the pause menu's focus to the row `label` with this side's d-pad
/// and selects it with its OK.
/// Moves to the row that opens the screen titled `label` (by what it
/// opens, not its words), or else the first row whose words hold it,
/// and taps OK.
fn choose(chrome: &mut Chrome, hands: &mut Hands, side: Side, label: &str) -> io::Result<()> {
    let state = page::pause(chrome)?;
    let rows = state["rows"].clone();
    let opens = state["actions"].as_array().and_then(|a| a.iter().position(|a| a["screen"] == label));
    let target = opens
        .or_else(|| rows.as_array().and_then(|r| r.iter().position(|row| row.as_str().is_some_and(|s| s.contains(label)))))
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

/// Taps ACT, moves the list to the row of `row` (an action's name, as
/// `actions_rows` lists them) with this side's d-pad, and changes it
/// `times` times with < (negative) or >.
fn in_the_list(chrome: &mut Chrome, hands: &mut Hands, side: Side, row: &str, times: i32) -> io::Result<()> {
    let point = at(chrome, side, "actions")?;
    hands.tap(chrome, 1, point)?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'actions'", chrome.patience())?;
    settle(chrome)?;
    // Its way out says so, lit: one key, on the right.
    let closing = chrome.evaluate("[...document.querySelectorAll('#touch .tc[data-control=actions]:not([hidden])')].map(e => [e.dataset.side, e.textContent, e.classList.contains('lit')])")?;
    assert_eq!(closing, json!([["right", "CLOSE", true]]), "{side:?}: the list's way out");
    for _ in 0..12 {
        let f = flight(chrome)?;
        let selected = f["actions_row"].as_str().unwrap();
        if selected == row {
            break;
        }
        let rows = f["actions_rows"].as_array().unwrap();
        let place = |name: &str| rows.iter().position(|r| r == name).unwrap_or_else(|| panic!("{side:?}: no {name} row in {rows:?}"));
        let point = at(chrome, side, if place(selected) < place(row) { "down" } else { "up" })?;
        hands.tap(chrome, 1, point)?;
        settle(chrome)?;
    }
    assert_eq!(flight(chrome)?["actions_row"].as_str(), Some(row), "{side:?}: the list's row");
    for _ in 0..times.abs() {
        let point = at(chrome, side, if times < 0 { "left" } else { "right" })?;
        hands.tap(chrome, 1, point)?;
        settle(chrome)?;
    }
    let point = at(chrome, side, "actions")?;
    hands.tap(chrome, 1, point)?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'flight'", chrome.patience()).map(|_| ())
}

/// Everything from one side: flying, the view, the actions, the menu to
/// a nearby airport and back, full screen.
fn everything(chrome: &mut Chrome) -> io::Result<()> {
    let hands = &mut Hands::new();
    let mm = mm(chrome)?;
    // Every control but the stick is the right thumb's.
    let side = Side::Right;
    let s = side_name(side);

    // On the runway the parking brake is set: BRAKE says PARK, in amber.
    let brake = |chrome: &mut Chrome| chrome.evaluate(&format!(
        "(e => [e.querySelector('span').textContent, e.classList.contains('on')])(document.querySelector('#touch .tc[data-side={s}][data-control=brake]'))"
    ));
    assert_eq!(brake(chrome)?, json!(["BRAKE\nPARK", true]), "{s}: BRAKE parked");

    // The throttle a third open.
    let strip = at(chrome, side, "throttle")?;
    hands.press(chrome, 1, strip)?;
    hands.slide(chrome, 1, offset(strip, 0.0, -10.0 * mm))?;
    settle(chrome)?;
    hands.lift(chrome, 1)?;
    settle(chrome)?;
    let throttle = control(chrome, "throttle")?;
    assert!((throttle - 1.0 / 3.0).abs() < 0.02, "{s}: throttle {throttle}");
    // POWER says what it is and, at rest, where it is set: the setting
    // beside a handle at its height.
    settle(chrome)?;
    let power = chrome.evaluate(&format!(
        "(e => {{ const r = e.getBoundingClientRect(), b = e.querySelector('b').getBoundingClientRect(); \
           return [e.querySelector('em').textContent, e.querySelector('span').textContent, (r.bottom - (b.top + b.height / 2)) / r.height]; }})\
         (document.querySelector('#touch .tc[data-side={s}][data-control=throttle]'))"
    ))?;
    assert_eq!(power[0], "POWER", "{s}: POWER's word");
    assert_eq!(power[1].as_str(), Some(format!("{:.0}", throttle * 100.0).as_str()), "{s}: POWER's setting at rest");
    assert!((power[2].as_f64().unwrap() - throttle).abs() < 0.03, "{s}: POWER's handle at {power}");
    step(chrome)?;
    assert!(!flight(chrome)?["parking_brake"].as_bool().unwrap(), "{s}: the throttle takes the parking brake off");
    settle(chrome)?;
    assert_eq!(brake(chrome)?, json!(["BRAKE", false]), "{s}: BRAKE no longer parked");

    // The stick, on the left: back and right.
    let centre = pad(chrome, Side::Left)?;
    hands.press(chrome, 1, centre)?;
    hands.slide(chrome, 1, offset(centre, 8.0 * mm, 8.0 * mm))?;
    step(chrome)?;
    assert!(control(chrome, "pitch")? > 0.2 && control(chrome, "roll")? > 0.2, "{s}: the stick");
    hands.lift(chrome, 1)?;
    step(chrome)?;
    assert_eq!((control(chrome, "pitch")?, control(chrome, "roll")?), (0.0, 0.0), "{s}: the stick centres");

    // YAW, slid left: left rudder; let go, centred.
    let yaw = at(chrome, side, "yaw")?;
    hands.press(chrome, 1, yaw)?;
    hands.slide(chrome, 1, offset(yaw, -12.0 * mm, 0.0))?;
    step(chrome)?;
    assert!(control(chrome, "yaw")? < -0.5, "{s}: YAW to the left");
    hands.lift(chrome, 1)?;
    step(chrome)?;
    assert_eq!(control(chrome, "yaw")?, 0.0, "{s}: YAW springs to centre");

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

    // The pitch trim from its keys, held: TRIM UP noses up while it is
    // held, TRIM DN down; each says so.
    let labels = chrome.evaluate("['down', 'up', 'level'].map(c => document.querySelector(`#touch .tc[data-side=right][data-control=${c}] span`).textContent)")?;
    assert_eq!(labels, json!(["TRIM\nUP", "TRIM\nDN", "TRIM\nLEVEL"]), "{s}: the trims' keys");
    let trim = control(chrome, "trim")?;
    let key = at(chrome, side, "down")?;
    hands.press(chrome, 1, key)?;
    steps(chrome, 10)?;
    hands.lift(chrome, 1)?;
    step(chrome)?;
    let up = control(chrome, "trim")?;
    assert!(up > trim, "{s}: TRIM UP held, the trim {trim} to {up}");
    let key = at(chrome, side, "up")?;
    hands.press(chrome, 1, key)?;
    steps(chrome, 20)?;
    hands.lift(chrome, 1)?;
    step(chrome)?;
    assert!(control(chrome, "trim")? < trim, "{s}: TRIM DN held");

    // Flaps a notch down from FLAPS DN, and up from FLAPS UP above it;
    // and down again through Aircraft Actions, which also has them.
    let labels = chrome.evaluate("['right', 'left'].map(c => document.querySelector(`#touch .tc[data-side=right][data-control=${c}] span`).textContent)")?;
    assert_eq!(labels, json!(["FLAPS\nDN", "FLAPS\nUP"]), "{s}: the flaps' keys");
    let point = at(chrome, side, "right")?;
    hands.tap(chrome, 1, point)?;
    steps(chrome, 2)?;
    assert!((control(chrome, "flaps")? - 1.0 / 3.0).abs() < 1e-6, "{s}: FLAPS DN, a notch");
    let point = at(chrome, side, "left")?;
    hands.tap(chrome, 1, point)?;
    steps(chrome, 2)?;
    assert_eq!(control(chrome, "flaps")?, 0.0, "{s}: FLAPS UP");
    in_the_list(chrome, hands, side, "Flaps", 1)?;
    assert!((control(chrome, "flaps")? - 1.0 / 3.0).abs() < 1e-6, "{s}: flaps down a notch in the list");
    in_the_list(chrome, hands, side, "Flaps", -1)?;
    assert_eq!(control(chrome, "flaps")?, 0.0, "{s}: flaps up in the list");

    // The view: the next camera; the scene dragged with this thumb, 20 mm
    // to the right, turns the view 30 degrees left and stays; LOOK AHEAD,
    // shown only then, back.
    let camera = flight(chrome)?["camera"].clone();
    let point = at(chrome, side, "view")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert_ne!(flight(chrome)?["camera"], camera, "{s}: the view");
    assert!(hidden(chrome, side, "recenter")?, "{s}: no LOOK AHEAD straight ahead");
    let sky = (PHONE.0 as f64 / 2.0 + 20.0, 40.0);
    hands.press(chrome, 1, sky)?;
    for k in 1..=4 {
        hands.slide(chrome, 1, offset(sky, 5.0 * k as f64 * mm, 0.0))?;
        settle(chrome)?;
    }
    hands.lift(chrome, 1)?;
    steps(chrome, 3)?;
    let yaw = flight(chrome)?["look"][0].as_f64().unwrap();
    assert!((yaw + 30f64.to_radians()).abs() < 0.01, "{s}: looking {} degrees", yaw.to_degrees());
    let point = at(chrome, side, "recenter")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert_eq!(flight(chrome)?["look"], json!([0.0, 0.0]), "{s}: recentred");
    settle(chrome)?;
    assert!(hidden(chrome, side, "recenter")?, "{s}: LOOK AHEAD gone once the view is ahead");
    for _ in 0..2 {
        let point = at(chrome, side, "view")?;
        hands.tap(chrome, 1, point)?;
    }
    settle(chrome)?;
    assert_eq!(flight(chrome)?["camera"], camera, "{s}: round the views");

    // The menu: Airport, Nearby Airports, down the list past the first,
    // that one; back up, and resume there.
    let point = at(chrome, side, "pause")?;
    hands.tap(chrome, 1, point)?;
    wait_menu(chrome, "Paused")?;
    assert!(at(chrome, side, "back").is_ok(), "{s}: Back shows in a menu");
    settle(chrome)?;
    let closing = chrome.evaluate("[...document.querySelectorAll('#touch .tc[data-control=pause]:not([hidden]), #touch .tc[data-control=back]:not([hidden])')].map(e => [e.dataset.side, e.dataset.control, e.textContent, e.classList.contains('lit')])")?;
    assert_eq!(closing, json!([["right", "back", "BACK", true], ["right", "pause", "RESUME", true]]), "{s}: the menu's ways out, on the right alone");
    assert!(hidden(chrome, side, "throttle")?, "{s}: the throttle hides in a menu");
    choose(chrome, hands, side, "Airport")?;
    wait_menu(chrome, "Airport")?;
    choose(chrome, hands, side, "Nearby")?;
    wait_menu(chrome, "Nearby")?;
    chrome.wait_for("JSON.parse(document.body.dataset.pause).actions.some(a => a.kind === 'nearby-airport')", chrome.patience())?;
    settle(chrome)?;
    clear(chrome, &format!("{s}: the nearby airports"))?;
    let nearby: Vec<String> = page::pause(chrome)?["actions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["kind"] == "nearby-airport")
        .map(|a| a["value"].as_str().unwrap().to_string())
        .collect();
    let pick = nearby.get(2).cloned().expect("three airports near Palo Alto");
    let row = page::pause(chrome)?["rows"].as_array().unwrap().iter().find(|r| r.as_str().unwrap().contains(&pick)).unwrap().as_str().unwrap().to_string();
    choose(chrome, hands, side, &row)?;
    wait_menu(chrome, "Airport")?;
    let point = at(chrome, side, "back")?;
    hands.tap(chrome, 1, point)?;
    wait_menu(chrome, "Paused")?;
    choose(chrome, hands, side, "and resume")?;
    chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;
    assert_eq!(flight(chrome)?["airport"], pick.as_str(), "{s}: starts at the airport chosen");
    Ok(())
}

/// The stick on the left; every other control, from the throttle to the
/// menus, with the right thumb; what lets go of the thumbs; full screen;
/// a tablet.
#[test]
fn the_right_thumb_works_everything() -> io::Result<()> {
    let query = format!("still&stepped&{}", page::DAY);
    let (_server, mut chrome) = open(&query)?;
    let chrome = &mut chrome;
    page::until(chrome, "document.getElementById('rpm').textContent > 0", 100)?;
    let hands = &mut Hands::new();
    hands.tap(chrome, 9, (PHONE.0 as f64 / 2.0, 40.0))?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    settle(chrome)?;
    placed_as_laid_out(chrome, "a phone")?;
    clear(chrome, "a phone flying")?;

    everything(chrome)?;
    // Nothing but the stick on the left, in any mode.
    assert_eq!(chrome.evaluate("[...document.querySelectorAll('#touch .tc[data-side=left]')].every(e => e.hidden)")?, json!(true), "a control on the left");

    // What lets go of the thumbs. Throttle open, then the stick, the
    // brakes and a strip held, and the touches cancelled: stick and
    // brakes let go, throttle and trim where they were.
    let mm = mm(chrome)?;
    let strip = at(chrome, Side::Right, "throttle")?;
    hands.press(chrome, 1, strip)?;
    hands.slide(chrome, 1, offset(strip, 0.0, -15.0 * mm))?;
    let stick = pad(chrome, Side::Left)?;
    hands.press(chrome, 2, stick)?;
    hands.slide(chrome, 2, offset(stick, 0.0, 10.0 * mm))?;
    let point = at(chrome, Side::Right, "brake")?;
    hands.press(chrome, 3, point)?;
    step(chrome)?;
    let (throttle, trim) = (control(chrome, "throttle")?, control(chrome, "trim")?);
    assert!(throttle > 0.4 && control(chrome, "pitch")? > 0.3 && control(chrome, "brake")? == 1.0);
    hands.cancel(chrome)?;
    step(chrome)?;
    assert_eq!((control(chrome, "pitch")?, control(chrome, "brake")?), (0.0, 0.0), "a cancel lets go");
    assert_eq!((control(chrome, "throttle")?, control(chrome, "trim")?), (throttle, trim), "a cancel keeps throttle and trim");

    // A turn of the screen: the stick held, then portrait.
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
    placed_as_laid_out(chrome, "a menu")?;
    clear(chrome, "the pause menu")?;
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
    clear(chrome, "full screen")?;
    chrome.key("KeyY", true)?;
    chrome.key("KeyY", false)?;
    chrome.wait_for(windowed, chrome.patience())?;
    for side in [Side::Right] {
        let point = at(chrome, side, "fullscreen")?;
        hands.tap(chrome, 1, point)?;
        chrome.wait_for(full, chrome.patience())?;
        chrome.wait_for("document.querySelectorAll('#touch .tc.on[data-control=fullscreen]:not([hidden])').length === 1", chrome.patience())?;
        let point = at(chrome, side, "fullscreen")?;
        hands.tap(chrome, 1, point)?;
        chrome.wait_for(windowed, chrome.patience())?;
    }
    // From the pause menu's row, worked by touch.
    let point = at(chrome, Side::Right, "pause")?;
    hands.tap(chrome, 2, point)?;
    wait_menu(chrome, "Paused")?;
    // The row is there only while it does something: not once full
    // screen, which the system's gesture or Escape leaves.
    choose(chrome, hands, Side::Right, "Full screen")?;
    chrome.wait_for(full, chrome.patience())?;
    chrome.wait_for("!JSON.parse(document.body.dataset.pause).rows.some(r => r.startsWith('Full screen'))", chrome.patience())?;
    chrome.evaluate("document.exitFullscreen().then(() => true)")?;
    chrome.wait_for(windowed, chrome.patience())?;
    chrome.wait_for("JSON.parse(document.body.dataset.pause).rows.some(r => r.startsWith('Full screen'))", chrome.patience())?;
    let point = at(chrome, Side::Right, "back")?;
    hands.tap(chrome, 2, point)?;
    chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;

    // On a tablet: the same millimetres, larger pixels, the d-pad kept.
    emulate(chrome, TABLET)?;
    chrome.wait_for(&format!("innerWidth === {}", TABLET.0), chrome.patience())?;
    settle(chrome)?;
    placed_as_laid_out(chrome, "a tablet")?;
    clear(chrome, "a tablet flying")?;
    assert!(at(chrome, Side::Right, "up").is_ok(), "a tablet keeps the d-pad");
    // With the list open, no CTR: its R3 is the list's then.
    let point = at(chrome, Side::Right, "actions")?;
    hands.tap(chrome, 1, point)?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'actions'", chrome.patience())?;
    placed_as_laid_out(chrome, "a tablet with the list open")?;
    assert!(hidden(chrome, Side::Right, "recenter")?, "CTR with the list open");
    let point = at(chrome, Side::Right, "actions")?;
    hands.tap(chrome, 1, point)?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'flight'", chrome.patience())?;
    assert!(hidden(chrome, Side::Right, "recenter")?, "no LOOK AHEAD with the view straight ahead");
    let point = at(chrome, Side::Right, "pause")?;
    hands.tap(chrome, 2, point)?;
    wait_menu(chrome, "Paused")?;
    settle(chrome)?;
    clear(chrome, "a tablet's menu")?;
    let point = at(chrome, Side::Right, "back")?;
    hands.tap(chrome, 2, point)?;
    chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;

    assert_eq!(menu(chrome)?, "");
    let problems = gallery::problems(chrome);
    assert!(problems.is_empty(), "the page reported: {problems:#?}");
    Ok(())
}

/// Pictures to look at, of a phone and two tablets, in flight and with
/// the Airport menu open, and a phone with thumbs on stick and throttle:
/// in the test's outputs. Each is also held clear: nothing over the
/// strip or a row.
#[test]
fn pictures() -> io::Result<()> {
    let query = format!("still&stepped&airport=KPAO&agl=120&speed=50&{}", page::DAY);
    let (_server, mut chrome) = open(&query)?;
    let chrome = &mut chrome;
    let hands = &mut Hands::new();
    hands.tap(chrome, 9, (PHONE.0 as f64 / 2.0, 40.0))?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    for (name, size) in [("phone", PHONE), ("tablet-11", TABLET), ("tablet-13", (1376, 1032))] {
        emulate(chrome, size)?;
        chrome.wait_for(&format!("innerWidth === {}", size.0), chrome.patience())?;
        chrome.evaluate(&format!("ezfsScene({query:?})"))?;
        chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
        settle(chrome)?;
        clear(chrome, &format!("{name} flying"))?;
        labelled(chrome, &format!("{name} flying"))?;
        overlay(chrome, &format!("{name} flying"))?;
        snapshot(chrome, &format!("{name}-flight"))?;
        if name == "phone" {
            let mm = mm(chrome)?;
            let (stick, strip) = (pad(chrome, Side::Left)?, at(chrome, Side::Right, "throttle")?);
            hands.press(chrome, 1, stick)?;
            hands.slide(chrome, 1, offset(stick, 4.0 * mm, 5.0 * mm))?;
            hands.press(chrome, 2, strip)?;
            hands.slide(chrome, 2, offset(strip, 0.0, -8.0 * mm))?;
            page::frames(chrome, 30)?;
            snapshot(chrome, "phone-active")?;
            hands.lift(chrome, 2)?;
            hands.lift(chrome, 1)?;
            page::frames(chrome, 60)?;
            snapshot(chrome, "phone-faded")?;
            // The Aircraft Actions list open: its d-pad and OK, the list
            // between the sides.
            let point = at(chrome, Side::Right, "actions")?;
            hands.tap(chrome, 3, point)?;
            chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'actions'", chrome.patience())?;
            settle(chrome)?;
            clear(chrome, "the phone's Actions list")?;
            labelled(chrome, "the phone's Actions list")?;
            snapshot(chrome, "phone-actions")?;
            let point = at(chrome, Side::Right, "actions")?;
            hands.tap(chrome, 3, point)?;
            chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'flight'", chrome.patience())?;
        }
        let point = at(chrome, Side::Right, "pause")?;
        hands.tap(chrome, 3, point)?;
        wait_menu(chrome, "Paused")?;
        choose(chrome, hands, Side::Right, "Airport")?;
        wait_menu(chrome, "Airport")?;
        settle(chrome)?;
        clear(chrome, &format!("{name}'s Airport menu"))?;
        labelled(chrome, &format!("{name}'s Airport menu"))?;
        snapshot(chrome, &format!("{name}-menu"))?;
        let point = at(chrome, Side::Right, "back")?;
        hands.tap(chrome, 3, point)?;
        wait_menu(chrome, "Paused")?;
        let point = at(chrome, Side::Right, "pause")?;
        hands.tap(chrome, 3, point)?;
        chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;
    }
    Ok(())
}

/// An iPhone 14 in Safari and from the home screen, in landscape and
/// upright: each orientation with Safari's toolbar shown and then hidden
/// (the page only resized, as the toolbar does it), with the safe area
/// iOS gives the page. The picture is the whole viewport; every control
/// is inside it and its safe area, where the layout says, and clear of
/// the instruments and the menu. Pictures of each in the outputs.
#[test]
fn an_iphone_with_its_toolbar_shown_and_hidden() -> io::Result<()> {
    let query = format!("still&stepped&airport=KPAO&agl=120&speed=50&{}", page::DAY);
    let (_server, mut chrome) = open(&query)?;
    let chrome = &mut chrome;
    let hands = &mut Hands::new();
    hands.tap(chrome, 9, (PHONE.0 as f64 / 2.0, 40.0))?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    // (name, viewport, safe area: left, top, right, bottom)
    let landscape = [("landscape-safari", (844, 280), (47, 0, 47, 0)), ("landscape-home", (844, 390), (47, 0, 47, 21))];
    let upright = [("portrait-safari", (390, 699), (0, 47, 0, 0)), ("portrait-home", (390, 844), (0, 47, 0, 34))];
    for pair in [landscape, upright] {
        // The first of a pair loads the scene; the second is the toolbar
        // going, the page resized under the same flight.
        for (i, (name, size, (l, t, r, b))) in pair.into_iter().enumerate() {
            emulate(chrome, size)?;
            chrome.devtools("Emulation.setSafeAreaInsetsOverride", json!({"insets": {"left": l, "top": t, "right": r, "bottom": b}}))?;
            chrome.wait_for(&format!("innerWidth === {} && innerHeight === {}", size.0, size.1), chrome.patience())?;
            if i == 0 {
                chrome.evaluate(&format!("ezfsScene({query:?})"))?;
                chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
            }
            settle(chrome)?;
            let canvas = chrome.evaluate("(r => [r.left, r.top, r.width, r.height])(document.getElementById('view').getBoundingClientRect())")?;
            let canvas: Vec<f64> = canvas.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            assert_eq!(canvas, vec![0.0, 0.0, size.0 as f64, size.1 as f64], "{name}: the picture is the viewport");
            let inside = chrome.evaluate(&format!(
                "[...document.querySelectorAll('#touch .tc:not([hidden]), #touch .tpad:not([data-unplaced])')].every(e => {{ \
                   const r = e.getBoundingClientRect(); return r.left >= {l} - 0.5 && r.top >= {t} - 0.5 && r.right <= innerWidth - {r} + 0.5 && r.bottom <= innerHeight - {b} + 0.5; }})"
            ))?;
            assert_eq!(inside, json!(true), "{name}: every control in the picture's safe area");
            placed_as_laid_out(chrome, name)?;
            clear(chrome, &format!("{name} flying"))?;
            overlay(chrome, &format!("{name} flying"))?;
            if i == 1 {
                // The controls have followed the resize; a still page
                // draws its picture again only once the scene is set again.
                chrome.evaluate(&format!("ezfsScene({query:?})"))?;
                chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
                settle(chrome)?;
            }
            snapshot(chrome, name)?;
            let point = at(chrome, Side::Right, "pause")?;
            hands.tap(chrome, 3, point)?;
            wait_menu(chrome, "Paused")?;
            choose(chrome, hands, Side::Right, "Airport")?;
            wait_menu(chrome, "Airport")?;
            settle(chrome)?;
            placed_as_laid_out(chrome, &format!("{name}'s menu"))?;
            clear(chrome, &format!("{name}'s Airport menu"))?;
            snapshot(chrome, &format!("{name}-menu"))?;
            let point = at(chrome, Side::Right, "back")?;
            hands.tap(chrome, 3, point)?;
            wait_menu(chrome, "Paused")?;
            let point = at(chrome, Side::Right, "pause")?;
            hands.tap(chrome, 3, point)?;
            chrome.wait_for("!document.body.dataset.menu", chrome.patience())?;
        }
    }
    Ok(())
}
