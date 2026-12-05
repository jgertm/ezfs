//! Bringing a frame in a pass at a time (`?telemetry&bisect`): for a
//! device nobody here holds that loses the GPU, or hangs, at its first
//! frame (an iPhone's Safari, 2026-12-05), one visit names the step.
//!
//! The frames are drawn in steps: the canvas alone (no pass), then the
//! frame's passes one more at a time (`render::Renderer::frame_pass_names`,
//! `set_pass_limit`), then the whole frame with its readbacks (the
//! meter, the passes' times, `inspect`). Each step is a stage of the
//! start, `step <k>: <what>`, sent before its first frame is drawn, so
//! that a page that stops there has said so, and ended once the GPU has
//! really finished that frame (`Renderer::finished`, a readback after
//! it); the next begins half a second later. Nothing is drawn while a
//! step's frame is being waited for.

use std::cell::Cell;
use std::rc::Rc;

use crate::App;

pub struct Bisect {
    step: usize,
    names: Vec<&'static str>,
    /// Whether the step has been said to begin, and whether its first
    /// frame has been drawn and is being waited for.
    begun: bool,
    drawn: bool,
    /// When the step's frame was finished on the GPU, on the page's
    /// clock, once it has been.
    finished: Rc<Cell<Option<f64>>>,
}

/// How long each step's frames are drawn after its first, ms.
const DWELL: f64 = 500.0;

impl Bisect {
    pub fn new() -> Bisect {
        Bisect { step: 0, names: render::Renderer::frame_pass_names(), begun: false, drawn: false, finished: Rc::new(Cell::new(None)) }
    }

    /// The name of step `k`, and the passes it draws (None: all).
    fn step(&self, k: usize) -> Option<(String, Option<usize>)> {
        match k {
            0 => Some(("step 0: the canvas alone".into(), Some(0))),
            k if k <= self.names.len() => Some((format!("step {k}: + {}", self.names[k - 1]), Some(k))),
            k if k == self.names.len() + 1 => Some((format!("step {k}: the whole frame, read back"), None)),
            _ => None,
        }
    }
}

/// Whether the page may draw a frame now; begins a step when one is due.
pub fn may_draw(app: &mut App, now: f64) -> bool {
    let Some(bisect) = app.bisect.as_mut() else { return true };
    if bisect.drawn {
        match bisect.finished.get() {
            // Still being waited for.
            None => return false,
            Some(at) if now - at < DWELL => return true,
            Some(_) => {
                bisect.step += 1;
                bisect.begun = false;
                bisect.drawn = false;
                bisect.finished.set(None);
            }
        }
    }
    match bisect.step(bisect.step) {
        None => {
            app.renderer.set_pass_limit(None);
            app.bisect = None;
            crate::beacon::ended("bisect", "every step drawn");
            true
        }
        Some((name, limit)) => {
            if !bisect.begun {
                bisect.begun = true;
                crate::beacon::began(&name, "");
                app.renderer.set_pass_limit(limit);
            }
            true
        }
    }
}

/// After a frame is given to the GPU: the step's first is waited for.
pub fn drew(app: &mut App) {
    let Some(bisect) = app.bisect.as_mut() else { return };
    if bisect.drawn {
        return;
    }
    bisect.drawn = true;
    let Some((name, _)) = bisect.step(bisect.step) else { return };
    let finished = bisect.finished.clone();
    let done = app.renderer.finished();
    let window = app.window.clone();
    crate::platform::spawn(async move {
        let mapped = done.await;
        crate::beacon::ended(&name, if mapped { "" } else { "its readback failed" });
        finished.set(Some(crate::clock(&window)));
    });
}
