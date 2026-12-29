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
use input::touch::{Insets, Layout, Mode, Screen, Side};
use page::{control, flight, menu, step};
use serde_json::{Value, json};

/// A 4.7-inch phone in landscape, CSS pixels (input::touch's tests).
const PHONE: (u32, u32) = (667, 375);
/// An 11-inch tablet in landscape: its screen, and its viewport in
/// Safari, the bars shown.
const TABLET: (u32, u32) = (1210, 834);
const TABLET_SAFARI: (u32, u32) = (1210, 760);

fn emulate(chrome: &mut Chrome, size: (u32, u32)) -> io::Result<()> {
    emulate_on(chrome, size, size)
}

/// A viewport `width` by `height` on a screen `screen` in size.
fn emulate_on(chrome: &mut Chrome, (width, height): (u32, u32), screen: (u32, u32)) -> io::Result<()> {
    let landscape = width > height;
    chrome.devtools(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": width, "height": height, "deviceScaleFactor": 1, "mobile": true,
            "screenWidth": screen.0, "screenHeight": screen.1,
            "screenOrientation": if landscape {
                json!({"type": "landscapePrimary", "angle": 90})
            } else {
                json!({"type": "portraitPrimary", "angle": 0})
            },
        }),
    )?;
    Ok(())
}

/// A still page whose picture costs little: the test is about the controls and
/// the menus over it. SwiftShader takes most of the time for the ground.
const LIGHT: &str = "still&stepped&scale=0.25&detail=0.05&buildings=none&meter=off";

/// The page on a phone, its picture complete.
fn open(query: &str) -> io::Result<(gallery::Server, Chrome)> {
    page::fixed(query);
    let server = std::env::var("SERVER").expect("SERVER is set by the build");
    let server = gallery::serve(Path::new(&server), &[])?;
    let mut chrome = Chrome::launch(PHONE.0, PHONE.1)?;
    emulate(&mut chrome, PHONE)?;
    chrome.devtools("Emulation.setTouchEmulationEnabled", json!({"enabled": true, "maxTouchPoints": 5}))?;
    // SwiftShader can take longer than the page's watchdog permits for a
    // frame. The watchdog starts at the first beat: this page has none.
    chrome.before_every_page("Object.defineProperty(window, 'ezfsBeat', { get() {}, set() {} })")?;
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

/// `n` steps of the flight, asked for at once. It returns at the end of the
/// last step's frame, not at the next one: a frame takes SwiftShader long.
fn steps(chrome: &mut Chrome, n: usize) -> io::Result<()> {
    chrome
        .evaluate(&format!(
            "new Promise(done => {{ const body = document.body; \
             const seen = new MutationObserver(() => {{ if (body.dataset.steps === '0') {{ seen.disconnect(); done(true); }} }}); \
             body.dataset.steps = '{n}'; \
             seen.observe(body, {{ attributeFilter: ['data-steps'] }}); }})"
        ))
        .map(|_| ())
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

/// Every control is where the pure layout puts it for this viewport and
/// screen, so that what the reach test holds of the layout holds of the
/// page.
fn placed_as_laid_out(chrome: &mut Chrome, when: &str) -> io::Result<()> {
    let page = chrome.evaluate(
        "({width: innerWidth, height: innerHeight, screen: [screen.width, screen.height, devicePixelRatio], mode: JSON.parse(document.body.dataset.touch).mode, \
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
    let s = &page["screen"];
    let screen = Screen { width: s[0].as_f64().unwrap(), height: s[1].as_f64().unwrap(), ratio: s[2].as_f64().unwrap() };
    let layout = Layout::on(screen, width, height, insets, mode);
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
    assert!(!drawn.is_empty(), "{when}: nothing drawn to check: {}", v["drawn"]);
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
             return {name: e.dataset.side + ' ' + (e.dataset.control ?? 'pad'), text: s.textContent.trim(), size: parseFloat(cs.fontSize), small: e.matches('.small, .smaller'), \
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
        // `input::touch::view::letters`.
        let wanted = if l["small"] == true { wanted.min(10.0) } else { wanted };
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
/// pixels, rounded down, at least two), its labels at the one size.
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
    // What it shows, and in how many rows: headless_touch_strip_test.
    Ok(())
}

fn number(chrome: &mut Chrome, expression: &str) -> io::Result<f64> {
    page::number(chrome, expression)
}

/// A take-off and a turn flown with thumbs alone, on the runway the page
/// starts on.
fn a_takeoff_and_a_turn_by_touch(chrome: &mut Chrome) -> io::Result<()> {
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
    // runway's heading; rotate at 55 knots, level the wings in the air
    // and climb at about 70. The thumb on YAW is calm, half a millimetre
    // for a degree: at three times that, a fifth of a second late, the
    // nose swings 25 degrees each way.
    let (stick, pedals) = (pad(chrome, Side::Left)?, at(chrome, Side::Right, "yaw")?);
    hands.press(chrome, 1, stick)?;
    hands.press(chrome, 2, pedals)?;
    // The thumbs move every fifth of a second, as a pilot's might.
    let (mut airborne, mut farthest) = (None, 0.0f64);
    for n in 0..300 {
        let (f, ias) = seen(chrome)?;
        let error = turned(runway, f["heading"].as_f64().unwrap());
        farthest = farthest.max(error.abs());
        let height = f["datum_height"].as_f64().unwrap_or(0.0);
        let bank = f["bank"].as_f64().unwrap();
        let rudder = (-error * 0.5).clamp(-12.0, 12.0);
        let roll = if height > 3.0 { (-bank * 0.6).clamp(-6.0, 6.0) } else { 0.0 };
        let pull = if ias < 55.0 { 0.0 } else { (2.5 + (ias - 68.0) * 0.15).clamp(-2.0, 6.0) };
        hands.slide_all(chrome, &[(2, offset(pedals, rudder * mm, 0.0)), (1, offset(stick, roll * mm, pull * mm))])?;
        steps(chrome, 2)?;
        if n % 10 == 0 {
            println!("{:.1} s: heading {error:+.1}, bank {bank:+.1}, {height:.1} m, {ias:.0} kt, YAW {rudder:+.1} mm gives {:+.2}", n as f64 / 5.0, control(chrome, "yaw")?);
        }
        if height > 30.0 {
            airborne = Some(n);
            break;
        }
    }
    let airborne = airborne.ok_or_else(|| io::Error::other("not 30 m up after a minute of take-off run"))?;
    assert!(airborne > 25, "airborne after only {} s", airborne as f64 / 5.0);
    assert!(farthest < 10.0, "off the runway's heading by {farthest}");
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
        steps(chrome, 2)?;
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
        steps(chrome, 2)?;
    }
    let turn = turned(before, heading(chrome)?);
    assert!(turn > 15.0, "turned {turn} degrees");
    let height = flight(chrome)?["datum_height"].as_f64().unwrap();
    assert!(height > 30.0, "down to {height} m in the turn");
    hands.lift(chrome, 1)?;
    step(chrome)?;
    assert_eq!(control(chrome, "pitch")?, 0.0, "the stick centres when the thumb lifts");
    // LEVEL TRIM: the pitch trim runs to that of level flight at this
    // power, from a few frames after the tap.
    let trim = control(chrome, "trim")?;
    let key = at(chrome, Side::Right, "level")?;
    hands.tap(chrome, 3, key)?;
    for _ in 0..10 {
        if control(chrome, "trim")? != trim {
            break;
        }
        step(chrome)?;
    }
    assert_ne!(control(chrome, "trim")?, trim, "LEVEL TRIM sets the trim");
    Ok(())
}

/// Taps the pause menu's row that opens the screen titled `label` (by
/// what it opens, not its words), or else the first whose words hold
/// it; drags the rows up into view first where it is not shown.
fn choose(chrome: &mut Chrome, hands: &mut Hands, _side: Side, label: &str) -> io::Result<()> {
    let state = page::pause(chrome)?;
    let rows = state["rows"].clone();
    let opens = state["actions"].as_array().and_then(|a| a.iter().position(|a| a["screen"] == label));
    let target = opens
        .or_else(|| rows.as_array().and_then(|r| r.iter().position(|row| row.as_str().is_some_and(|s| s.contains(label)))))
        .ok_or_else(|| io::Error::other(format!("no {label} in {rows}")))?;
    // Dragged up until it is shown, then tapped.
    for _ in 0..rows.as_array().unwrap().len() + 1 {
        let drawn = touch_state(chrome)?["drawn"].clone();
        let first = drawn["first"].as_u64().unwrap() as usize;
        let shown = drawn["rows"].as_array().unwrap().clone();
        let middle = |r: &Value| ((r[0].as_f64().unwrap() + r[2].as_f64().unwrap()) / 2.0, (r[1].as_f64().unwrap() + r[3].as_f64().unwrap()) / 2.0);
        if let Some(r) = target.checked_sub(first).and_then(|i| shown.get(i)) {
            hands.tap(chrome, 3, middle(r))?;
            return settle(chrome);
        }
        // As many rows as it is below, a screenful at most, in one drag.
        let by = (target + 1 - first - shown.len()).min(shown.len() - 1);
        let (last, to) = (middle(&shown[shown.len() - 1]), middle(&shown[shown.len() - 1 - by]));
        hands.press(chrome, 3, last)?;
        hands.slide(chrome, 3, ((last.0 + to.0) / 2.0, (last.1 + to.1) / 2.0))?;
        hands.slide(chrome, 3, to)?;
        hands.lift(chrome, 3)?;
        settle(chrome)?;
    }
    Err(io::Error::other(format!("{label} never shown")))
}

fn wait_menu(chrome: &mut Chrome, title: &str) -> io::Result<()> {
    chrome.wait_for(&format!("document.body.dataset.menu === {title:?}"), chrome.patience()).map(|_| ())
}

/// Taps MORE, then the list's row of `row` (an action's name, as
/// `actions_rows` lists them) on its ◄ (`way` -1), its middle (0) or
/// its ► (1), then CLOSE.
fn in_the_list(chrome: &mut Chrome, hands: &mut Hands, side: Side, row: &str, way: i32) -> io::Result<()> {
    let point = at(chrome, side, "actions")?;
    hands.tap(chrome, 1, point)?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'actions'", chrome.patience())?;
    settle(chrome)?;
    let rows = flight(chrome)?["actions_rows"].clone();
    let i = rows.as_array().unwrap().iter().position(|r| r == row).unwrap_or_else(|| panic!("{side:?}: no {row} row in {rows}"));
    let r = touch_state(chrome)?["drawn"]["list_rows"][i].clone();
    let (l, t, rt, b) = (r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap());
    let x = match way {
        -1 => l + 0.05 * (rt - l),
        1 => l + 0.95 * (rt - l),
        _ => (l + rt) / 2.0,
    };
    hands.tap(chrome, 1, (x, (t + b) / 2.0))?;
    settle(chrome)?;
    assert_eq!(flight(chrome)?["actions_row"].as_str(), Some(row), "{side:?}: the row tapped");
    let point = at(chrome, side, "actions")?;
    hands.tap(chrome, 1, point)?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'flight'", chrome.patience()).map(|_| ())
}

/// Each key of the right side once, and the flight it changes: the
/// brakes, the trim, the flaps, the fuel from Aircraft Actions (MORE,
/// its row tapped, CLOSE), the camera, the view turned by a
/// drag on the sky and CENTRE VIEW; then the menu to a nearby airport and
/// back. What each control shows and does is held without a browser
/// (`//input:input_test`, `input::touch` and `input::touch::view`): this
/// is the page's own work, its events and its frame.
fn everything(chrome: &mut Chrome) -> io::Result<()> {
    let hands = &mut Hands::new();
    let mm = mm(chrome)?;
    let side = Side::Right;
    let s = side_name(side);

    let brake = at(chrome, side, "brake")?;
    hands.press(chrome, 1, brake)?;
    step(chrome)?;
    assert_eq!(control(chrome, "brake")?, 1.0, "{s}: the brakes");
    hands.lift(chrome, 1)?;
    step(chrome)?;

    let trim = control(chrome, "trim")?;
    let key = at(chrome, side, "down")?;
    hands.press(chrome, 1, key)?;
    steps(chrome, 10)?;
    hands.lift(chrome, 1)?;
    step(chrome)?;
    assert!(control(chrome, "trim")? > trim, "{s}: TRIM UP held trims");

    let point = at(chrome, side, "right")?;
    hands.tap(chrome, 1, point)?;
    steps(chrome, 2)?;
    assert!((control(chrome, "flaps")? - 2.0 / 3.0).abs() < 1e-6, "{s}: FLAPS DN, a notch");
    // MORE: the fuel's row tapped, off and on again. Where on a row a
    // tap does what: headless_menu_touch_test.
    let cutoff = |chrome: &mut Chrome| chrome.evaluate("JSON.parse(document.body.dataset.controls).cutoff");
    in_the_list(chrome, hands, side, "Fuel", 0)?;
    assert_eq!(cutoff(chrome)?, json!(true), "{s}: the fuel off in the list");
    in_the_list(chrome, hands, side, "Fuel", 0)?;
    assert_eq!(cutoff(chrome)?, json!(false), "{s}: the fuel on in the list");

    let camera = flight(chrome)?["camera"].clone();
    let point = at(chrome, side, "view")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert_ne!(flight(chrome)?["camera"], camera, "{s}: the view");
    let sky = (PHONE.0 as f64 / 2.0 + 20.0, 40.0);
    hands.press(chrome, 1, sky)?;
    for k in 1..=4 {
        hands.slide(chrome, 1, offset(sky, 5.0 * k as f64 * mm, 0.0))?;
        settle(chrome)?;
    }
    hands.lift(chrome, 1)?;
    steps(chrome, 3)?;
    assert_ne!(flight(chrome)?["look"], json!([0.0, 0.0]), "{s}: a drag on the sky turns the view");
    let point = at(chrome, side, "recenter")?;
    hands.tap(chrome, 1, point)?;
    settle(chrome)?;
    assert_eq!(flight(chrome)?["look"], json!([0.0, 0.0]), "{s}: CENTRE VIEW");
    // Round the views to the first, which has the strip that `clear`
    // holds the controls off.
    for _ in 0..3 {
        if flight(chrome)?["camera"] == camera {
            break;
        }
        let point = at(chrome, side, "view")?;
        hands.tap(chrome, 1, point)?;
        settle(chrome)?;
    }
    assert_eq!(flight(chrome)?["camera"], camera, "{s}: round the views");

    // The menu: Airport, Nearby Airports, down the list past the first,
    // that one; back up, and resume there.
    let point = at(chrome, side, "pause")?;
    hands.tap(chrome, 1, point)?;
    wait_menu(chrome, "Paused")?;
    settle(chrome)?;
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

/// The page flown by touch, in one page: a take-off and a turn; then,
/// back on the runway (`window.ezfsScene`), each key once, the menu to a
/// nearby airport, what lets go of the thumbs, full screen, and a tablet.
/// A browser test: it is the page's own events, elements and frame, which
/// the headless program does not have (the native build has no touch).
#[test]
fn flown_by_touch() -> io::Result<()> {
    // The ground is there, and is not drawn: half of the time of a frame.
    let query = format!("{LIGHT}&terrain=off&{}", page::DAY);
    let (_server, mut chrome) = open(&query)?;
    let chrome = &mut chrome;
    a_takeoff_and_a_turn_by_touch(chrome)?;
    chrome.evaluate(&format!("ezfsScene({:?})", format!("airport=KPAO&{query}")))?;
    chrome.wait_for("JSON.parse(document.body.dataset.flight ?? '{}').datum_height < 5", chrome.patience())?;
    page::until(chrome, "document.getElementById('rpm').textContent > 0", 100)?;
    let hands = &mut Hands::new();
    hands.tap(chrome, 9, (PHONE.0 as f64 / 2.0, 40.0))?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", chrome.patience())?;
    settle(chrome)?;
    placed_as_laid_out(chrome, "a phone")?;
    clear(chrome, "a phone flying")?;

    everything(chrome)?;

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

    // Full screen, as the browser does it, from FULL SCREEN; the
    // controls where the layout puts them in it.
    let full = "!!document.fullscreenElement";
    let windowed = "!document.fullscreenElement";
    let point = at(chrome, Side::Right, "fullscreen")?;
    hands.tap(chrome, 1, point)?;
    chrome.wait_for(full, chrome.patience())?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).fullscreen === true", chrome.patience())?;
    settle(chrome)?;
    placed_as_laid_out(chrome, "full screen")?;
    clear(chrome, "full screen")?;
    let point = at(chrome, Side::Right, "fullscreen")?;
    hands.tap(chrome, 1, point)?;
    chrome.wait_for(windowed, chrome.patience())?;

    // On a tablet in Safari, its bars shown: laid out as the tablet its
    // screen says it is (`input::touch::is_tablet`), not by the viewport,
    // whose short side is a phone's. The controls where the layout puts
    // them, flying and with the list open, clear of what is drawn.
    emulate_on(chrome, TABLET_SAFARI, TABLET)?;
    chrome.wait_for(&format!("innerWidth === {} && innerHeight === {}", TABLET_SAFARI.0, TABLET_SAFARI.1), chrome.patience())?;
    settle(chrome)?;
    assert_eq!(touch_state(chrome)?["mm"], json!(132.0 / 25.4), "a tablet's millimetre");
    placed_as_laid_out(chrome, "a tablet")?;
    clear(chrome, "a tablet flying")?;
    let point = at(chrome, Side::Right, "actions")?;
    hands.tap(chrome, 1, point)?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'actions'", chrome.patience())?;
    placed_as_laid_out(chrome, "a tablet with the list open")?;
    let point = at(chrome, Side::Right, "actions")?;
    hands.tap(chrome, 1, point)?;
    chrome.wait_for("JSON.parse(document.body.dataset.touch).mode === 'flight'", chrome.patience())?;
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

/// An iPhone 14 in Safari and from the home screen, in landscape and
/// upright: each orientation with Safari's toolbar shown and then hidden
/// (the page only resized, as the toolbar does it), with the safe area
/// iOS gives the page. The picture is the whole viewport; every control
/// is inside it and its safe area, where the layout says, and clear of
/// the instruments and the menu. Pictures of each in the outputs.
#[test]
fn an_iphone_with_its_toolbar_shown_and_hidden() -> io::Result<()> {
    let query = format!("{LIGHT}&airport=KPAO&agl=120&speed=50&{}", page::DAY);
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
            labelled(chrome, &format!("{name} flying"))?;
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
            labelled(chrome, &format!("{name}'s Airport menu"))?;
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

/// The menu under a finger whose id is as long as an iPhone's, which an
/// f32 does not hold: a drag scrolls the rows, and a tap opens one.
/// Chrome gives its own fingers short ids, so the page's script makes
/// these events. A browser test: the ids come through the page's
/// listeners.
#[test]
fn a_finger_with_a_long_id_scrolls_and_taps_the_menu() -> io::Result<()> {
    let (_server, mut chrome) = open(&format!("{LIGHT}&{}", page::DAY))?;
    let c = &mut chrome;
    c.evaluate(
        "window.finger = (kind, x, y) => document.getElementById('view').dispatchEvent(new PointerEvent('pointer' + kind, \
         {pointerId: 1234567891, pointerType: 'touch', isPrimary: true, clientX: x, clientY: y, bubbles: true, cancelable: true})); \
         window.drawn = () => JSON.parse(document.body.dataset.touch ?? '{}').drawn; \
         window.middle = i => { const [l, t, r, b] = drawn().rows[i]; return [(l + r) / 2, (t + b) / 2]; }; true",
    )?;
    Hands::new().tap(c, 9, (PHONE.0 as f64 / 2.0, 40.0))?;
    c.wait_for("JSON.parse(document.body.dataset.touch ?? '{}').shown === true", c.patience())?;
    for (size, by) in [(PHONE, 2), ((390, 699), 3)] {
        emulate(c, size)?;
        settle(c)?;
        let point = at(c, Side::Right, "pause")?;
        Hands::new().tap(c, 3, point)?;
        wait_menu(c, "Paused")?;
        settle(c)?;
        let first = "drawn().first";
        assert_eq!(c.evaluate(first)?, 0);
        c.evaluate(&format!(
            "(() => {{ const [x, y] = middle({by}), to = middle(0)[1]; finger('down', x, y); finger('move', x, (y + to) / 2); \
             finger('move', x, to); finger('up', x, to); return true; }})()"
        ))?;
        settle(c)?;
        assert_eq!(c.evaluate(first)?, by, "{size:?}: the rows follow the finger");
        // The first row shown is now the one that opens a screen.
        let opens = page::pause(c)?["actions"][by]["screen"].clone();
        c.evaluate("(() => { const [x, y] = middle(0); finger('down', x, y); finger('up', x, y); return true; })()")?;
        wait_menu(c, opens.as_str().expect("a row that opens a screen"))?;
        let point = at(c, Side::Right, "pause")?;
        Hands::new().tap(c, 3, point)?;
        c.wait_for("!document.body.dataset.menu", c.patience())?;
    }
    Ok(())
}
