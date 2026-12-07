//! The first-flight tutorial in the page and the native program: what
//! starts it, the family of input whose words it shows, the address
//! kept on its step, and `data-tutorial` for tests. The tutorial itself
//! is `session::tutorial`.
//!
//! `data-tutorial` on the body, while a tutorial runs, is JSON:
//!
//! ```json
//! {"step": 8, "name": "climb", "n": 8, "of": 12, "family": "touch",
//!  "words": "KEEP THE NOSE ...", "again": false, "ways": [false, false],
//!  "mistakes": 0}
//! ```
//!
//! `step` is the index in `session::tutorial::STEPS`; `n` and `of` are
//! the counter's. Ended, the attribute is `{"ended": true}`.

use session::tutorial::{self, Family, Run, STEPS};

use render::ui::Frame;

use crate::{App, start::Start};

/// The tutorial a page starts with: the one its address asks for, at the
/// step it names.
pub fn starting(start: &Start) -> Option<Run> {
    let step = tutorial::named(start.settings.tutorial.as_deref()?)?;
    Some(tutorial::begin(step, Family::Keys))
}

/// The family of input that flies: the touch controls, the mouse, a
/// gamepad, or else the keys.
pub fn family(app: &App) -> Family {
    match app.pads.pad.as_ref().map(|pad| pad.id.as_str()) {
        Some(input::touch::ID) => Family::Touch,
        Some(input::mouse::ID) => Family::Mouse,
        Some(_) => Family::Pad,
        None => Family::Keys,
    }
}

/// After a frame: the tutorial as `run` left it. A new step goes into
/// the address, so that a reload starts it; an end takes `tutorial` out
/// of the address and leaves the rest.
pub fn follow(app: &mut App, run: Option<Run>) {
    app.tutorial_chosen = false;
    let before = app.tutorial.map(|r| r.progress.step);
    app.tutorial = run.filter(|r| !r.ended);
    let now = app.tutorial.map(|r| r.progress.step);
    if before != now {
        app.start.settings.tutorial = now.map(|n| STEPS[n].name.to_string());
        crate::remember(app, &[]);
    }
    let shown = shown(app.tutorial.as_ref(), run.is_some());
    if shown != app.tutorial_shown {
        crate::set_body(&app.window, "data-tutorial", (!shown.is_empty()).then_some(shown.as_str()));
        app.tutorial_shown = shown;
    }
}

/// What `data-tutorial` says: see the module.
fn shown(run: Option<&Run>, ran: bool) -> String {
    let Some(run) = run else {
        return if ran { serde_json::json!({ "ended": true }).to_string() } else { String::new() };
    };
    let step = run.progress.step;
    let (n, of) = tutorial::count(step, run.family);
    serde_json::json!({
        "step": step,
        "name": STEPS[step].name,
        "n": n,
        "of": of,
        "family": format!("{:?}", run.family).to_lowercase(),
        "words": tutorial::words(STEPS[step].id, run.family),
        "again": run.again > 0.0,
        "ways": run.progress.ways,
        "mistakes": run.mistakes,
    })
    .to_string()
}

use crate::pause::{FOCUS, GOLD, INK, INK_ON_GOLD, PANEL, SCRIM};

/// A keycap's edge, the sentence's words, and the 01K bar.
const CAP: [f32; 4] = [1.0, 1.0, 1.0, 0.75];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const TRACK: [f32; 4] = [1.0, 1.0, 1.0, 0.12];
const BAR: [f32; 4] = [1.0, 1.0, 1.0, 0.85];

/// A word of the panel's sentence: a keycap's name or a plain word, and
/// whether it follows the last with no space, as punctuation after a
/// keycap does.
struct Word<'a> {
    text: &'a str,
    cap: bool,
    joined: bool,
}

/// The words of `sentence`, a `[name]` a keycap.
fn split(sentence: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    for (i, part) in sentence.split(['[', ']']).enumerate() {
        if i % 2 == 1 {
            out.push(Word { text: part, cap: true, joined: false });
        } else {
            for (j, word) in part.split_whitespace().enumerate() {
                out.push(Word { text: word, cap: false, joined: i > 0 && j == 0 && !part.starts_with(' ') });
            }
        }
    }
    out
}

/// Where the panel goes and its unit: left, top, width and the font's
/// pixel, renderer pixels. Top centre, 460 font pixels wide at most; with
/// the touch controls, at the top of the column between their sides.
fn place(app: &App, frame: &Frame) -> (f32, f32, f32, f32) {
    let (w, _) = (frame.size.0 as f32, frame.size.1 as f32);
    let u = frame.text_size / 8.0;
    let (left, right, top) = match crate::touch::panel(app) {
        Some((r, css, _)) => {
            let k = w / css as f32;
            (r.left as f32 * k, r.right as f32 * k, r.top as f32 * k + 8.0 * u)
        }
        None => (0.0, w, 24.0 * u),
    };
    let width = (460.0 * u).min(right - left - 2.0 * 19.0 * u);
    ((left + right - width) / 2.0, top, width, u)
}

/// The sentence laid out in lines inside `width`: each word's place from
/// the first line's left, and the number of lines.
fn lay_out(words: &[Word], width: f32, size: f32, u: f32) -> (Vec<(f32, usize)>, usize) {
    let font = render::ui::Font::DepartureMono;
    let space = 7.0 * u;
    let (mut x, mut line, mut out) = (0.0, 0, Vec::new());
    for (i, word) in words.iter().enumerate() {
        let w = font.width(word.text, size) + if word.cap { 8.0 * u } else { 0.0 };
        let gap = if i == 0 || word.joined { 0.0 } else { space };
        if x > 0.0 && x + gap + w > width && !word.joined {
            (x, line) = (0.0, line + 1);
        } else {
            x += gap;
        }
        out.push((x, line));
        x += w;
    }
    (out, line + 1)
}

/// The tutorial's panel over the flight: its title and count, the step's
/// sentence with its keycaps, and the step's two squares or its bar; the
/// intro's choices over the scrim; TRY AGAIN in the middle after a
/// mistake. Nothing while paused.
pub fn draw(app: &App, frame: &mut Frame) {
    let Some(run) = app.tutorial.as_ref() else { return };
    if app.pause.is_some() {
        return;
    }
    let step = run.progress.step;
    let spec = &STEPS[step];
    let intro = step == 0;
    let size = frame.text_size;
    let (left, mut top, width, u) = place(app, frame);
    let (w, h) = (frame.size.0 as f32, frame.size.1 as f32);
    if intro {
        frame.rect(0.0, 0.0, w, h, SCRIM);
        top = (h * 0.4 - 65.0 * u).max(top);
    }
    let sentence = if intro { tutorial::text(spec.id, 0) } else { tutorial::words(spec.id, run.family).unwrap_or("") };
    let words = split(sentence);
    let inner = width - 24.0 * u;
    let (places, lines) = lay_out(&words, inner, size, u);
    let line = 16.0 * u;
    let gap = 6.0 * u;
    let ways = matches!(spec.done, tutorial::Done::BothWays(..));
    let bar = match spec.done {
        tutorial::Done::Steady { axis, lo, hi, .. } => Some((axis, lo, hi)),
        _ => None,
    };
    let foot = if ways || bar.is_some() { gap + 8.0 * u } else { 0.0 };
    let choices = if intro { 2.0 * (gap + 28.0 * u) } else { 0.0 };
    let height = 8.0 * u + line + gap + lines as f32 * line + foot + choices + 10.0 * u;
    frame.rect(left, top, width, height, PANEL);
    frame.rect(left, top, u, height, GOLD);
    let x0 = left + 12.0 * u;
    let mut y = top + 8.0 * u;
    // The title, and the count at its right: none on the intro.
    frame.text(x0, y + 4.0 * u, size, tutorial::text("panel", 0), GOLD);
    if !intro {
        let (n, of) = tutorial::count(step, run.family);
        let count = tutorial::text("panel", 1).replace("{n}", &n.to_string()).replace("{of}", &of.to_string());
        let font = render::ui::Font::DepartureMono;
        frame.text(left + width - 12.0 * u - font.width(&count, size), y + 4.0 * u, size, &count, GOLD);
    }
    y += line + gap;
    let font = render::ui::Font::DepartureMono;
    for (word, &(x, l)) in words.iter().zip(&places) {
        let (x, ty) = (x0 + x, y + l as f32 * line + 4.0 * u);
        if word.cap {
            let cw = font.width(word.text, size) + 8.0 * u;
            let (top, bottom) = (ty - 3.0 * u, ty + size + 3.0 * u);
            for [a, b] in [[[x, top], [x + cw, top]], [[x, bottom], [x + cw, bottom]], [[x + u / 2.0, top], [x + u / 2.0, bottom]], [[x + cw - u / 2.0, top], [x + cw - u / 2.0, bottom]]] {
                frame.line(a, b, u, CAP);
            }
            frame.text(x + 4.0 * u, ty, size, word.text, WHITE);
        } else {
            frame.text(x, ty, size, word.text, WHITE);
        }
    }
    y += lines as f32 * line;
    if ways {
        y += gap;
        for (i, done) in run.progress.ways.iter().enumerate() {
            let x = x0 + i as f32 * 13.0 * u;
            if *done {
                frame.rect(x, y, 8.0 * u, 8.0 * u, GOLD);
            }
            outline(frame, x, y, 8.0 * u, 8.0 * u, u, GOLD);
        }
    }
    if let Some((axis, lo, hi)) = bar {
        y += gap;
        let value = tutorial::axis(&app.flight.controls, axis).clamp(0.0, 1.0) as f32;
        frame.rect(x0, y, inner, 8.0 * u, TRACK);
        frame.rect(x0, y, inner * value, 8.0 * u, BAR);
        outline(frame, x0 + inner * lo as f32, y - 3.0 * u, inner * (hi - lo) as f32, 14.0 * u, u, GOLD);
    }
    if intro {
        for (i, choice) in [tutorial::text("intro choices", 0), tutorial::text("intro choices", 1)].iter().enumerate() {
            y += gap;
            let focused = i == 0;
            if focused {
                frame.rect(x0, y, inner, 28.0 * u, FOCUS);
                frame.rect(x0, y, 2.0 * u, 28.0 * u, GOLD);
            }
            frame.text(x0 + 10.0 * u, y + 10.0 * u, size, choice, if focused { GOLD } else { INK });
            y += 28.0 * u;
        }
    }
    if run.again > 0.0 {
        let again = tutorial::text("again", 0);
        let aw = font.width(again, size) + 20.0 * u;
        let (x, y) = ((w - aw) / 2.0, h * 0.46);
        frame.rect(x, y, aw, size + 8.0 * u, GOLD);
        frame.text(x + 10.0 * u, y + 4.0 * u, size, again, INK_ON_GOLD);
    }
}

/// A rectangle's edge, `t` thick, inside it.
fn outline(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, t: f32, color: [f32; 4]) {
    frame.rect(x, y, w, t, color);
    frame.rect(x, y + h - t, w, t, color);
    frame.rect(x, y, t, h, color);
    frame.rect(x + w - t, y, t, h, color);
}
