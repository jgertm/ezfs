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
