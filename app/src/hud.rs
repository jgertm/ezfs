//! Instrument values shared by the GPU HUD and nonvisual host diagnostics.

use std::collections::HashMap;

use sim::Telemetry;
#[cfg(target_arch = "wasm32")]
use web_sys::{Document, Element};

use crate::flight::{Camera, Flight};

/// The help panel's table, as HTML, from the rows `input::help` gives.
pub fn help_table(rows: &[Vec<String>]) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;");
    rows.iter()
        .map(|row| {
            let cells: String = row.iter().map(|cell| format!("<td>{}</td>", escape(cell))).collect();
            format!("<tr>{cells}</tr>")
        })
        .collect()
}

const KNOTS: f64 = 1.943_844;
const FEET: f64 = 3.280_84;
const FEET_PER_MINUTE: f64 = 196.850_4;

/// What a flight that waits for a file says: that there is no connection,
/// where its request has dropped (`platform::connection`).
pub fn waits_for(waiting: bool) -> Option<&'static str> {
    waiting.then(|| if crate::platform::connection::lost() { "NO CONNECTION" } else { "LOADING TERRAIN" })
}

/// What each readout should say, keyed by element id. A number rounded
/// to nothing from below is -0.0, which prints its sign: 0.0 is added.
/// In a round of Air Combat its own display says that it is lost.
/// `loading` is what the flight waits for, if it does (`waits_for`).
/// `restart` is what the pad that flies calls its button for a new start.
pub fn readouts(flight: &Flight, t: &Telemetry, load_factor: f64, loading: Option<&str>, combat: bool, restart: Option<&str>) -> Vec<(&'static str, String)> {
    let crashed = match restart {
        Some(button) => format!("CRASHED · {button} to reset / Pause to restart"),
        None => "CRASHED · Pause to restart".into(),
    };
    let warning = if flight.state.crashed && combat {
        ""
    } else if flight.state.crashed {
        &crashed
    } else if flight.paused {
        "PAUSED"
    } else if let Some(what) = loading {
        what
    } else if t.stalled && !t.on_ground {
        "STALL"
    } else {
        ""
    };
    let c = &flight.controls;
    vec![
        ("ias", format!("{:.0}", t.ias * KNOTS)),
        ("gs", format!("{:.0}", t.ground_speed * KNOTS)),
        ("alt", format!("{:.0}", (t.altitude * FEET / 10.0).round() * 10.0 + 0.0)),
        ("hdg", format!("{:03.0}", t.heading.to_degrees().round() % 360.0)),
        ("vs", format!("{:+.0}", (t.vertical_speed * FEET_PER_MINUTE / 50.0).round() * 50.0 + 0.0)),
        ("g", format!("{load_factor:.1}")),
        ("thr", format!("{:.0}", c.throttle * 100.0)),
        // To the trim's step, a tenth of a percent (`input::trim::STEP`).
        ("trim", format!("{:+.1}", c.trim * 100.0)),
        // Empty, and so hidden, for an aircraft without them in the cockpit.
        ("aileron_trim", if t.aileron_trim { format!("{:+.1}", c.roll_trim * 100.0) } else { String::new() }),
        ("rudder_trim", if t.rudder_trim { format!("{:+.1}", c.yaw_trim * 100.0) } else { String::new() }),
        ("rpm", rpm(t)),
        ("flaps", format!("{:.0}", t.flap_angle.to_degrees())),
        // Empty, and so hidden, for an aircraft whose gear does not retract.
        ("gear", match t.gear {
            None => String::new(),
            Some(g) if g <= 0.0 => "DOWN".into(),
            Some(g) if g >= 1.0 => "UP".into(),
            Some(_) => "MOVING".into(),
        }),
        ("airbrake", match t.airbrake {
            None => String::new(),
            Some(a) if a <= 0.0 => "IN".into(),
            Some(_) => "OUT".into(),
        }),
        ("brake", if c.brake > 0.0 { "BRAKES" } else { "" }.into()),
        ("camera", match flight.camera {
            Camera::Chase => "chase",
            Camera::Cockpit => "cockpit",
            Camera::Observer => "observer",
        }.into()),
        ("warning", warning.into()),
    ]
}

/// Frames drawn and time passed since the frame rate was last reported.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameCounter {
    frames: u32,
    time: f64,
}

/// Counts a frame that took `elapsed` seconds. Twice a second, also
/// returns the average frame rate over the frames counted since.
pub fn count_frame(counter: FrameCounter, elapsed: f64) -> (FrameCounter, Option<f64>) {
    let counter = FrameCounter {
        frames: counter.frames + 1,
        time: counter.time + elapsed,
    };
    if counter.time >= 0.5 {
        (FrameCounter::default(), Some(counter.frames as f64 / counter.time))
    } else {
        (counter, None)
    }
}

/// Counts `drawn` frames the GPU finished in `elapsed` seconds. Twice
/// a second, also returns their average rate since: the frames shown,
/// which is what a frame rate is. The browser calls for a frame at the
/// display's rate whether or not the GPU has drawn the last (Chrome
/// holds the call back when frames queue, Firefox does not), and
/// counting the calls said sixty where the GPU drew ten.
pub fn count_drawn(counter: FrameCounter, drawn: u32, elapsed: f64) -> (FrameCounter, Option<f64>) {
    let counter = FrameCounter {
        frames: counter.frames + drawn,
        time: counter.time + elapsed,
    };
    if counter.time >= 0.5 {
        (FrameCounter::default(), Some(counter.frames as f64 / counter.time))
    } else {
        (counter, None)
    }
}

/// How many frames the GPU may still be drawing when another is given
/// to it. A browser that does not hold frames back itself would be
/// given sixty a second for the ten its GPU draws, each shown later
/// than the last. Two for a flight: a browser reports a frame done a
/// frame or two after it was given, and held to one, a page that
/// takes 16 ms a frame showed 27 a second. One for a still picture,
/// whose readings wait behind every frame in flight.
pub fn frames_in_flight(still: bool) -> usize {
    if still { 1 } else { 2 }
}

/// How long a frame may be held back for the GPU, ms, before one is
/// drawn anyway: a GPU that never reports its work done (a lost device
/// says so itself) must not stop the page.
pub const HELD_BACK: f64 = 1000.0;

/// Whether to draw a frame now, with `in_flight` frames given to the
/// GPU and not yet drawn, `waited` ms after the last was given.
pub fn draw_now(in_flight: usize, still: bool, waited: f64) -> bool {
    in_flight < frames_in_flight(still) || waited >= HELD_BACK
}

/// How much a new GPU time moves the one shown: it settles in about
/// twenty measurements, and a single slow frame barely shows.
const GPU_SMOOTHING: f64 = 0.1;

/// The GPU time to show after a new measurement, ms: an exponential
/// moving average, starting from the first.
pub fn smooth(shown: Option<f64>, measured: f64) -> f64 {
    shown.map_or(measured, |shown| shown + GPU_SMOOTHING * (measured - shown))
}

/// Stores readouts for the GPU UI, updating nonvisual probes when changed.
/// A native program's are kept as its page's texts (`platform`).
pub struct Hud {
    #[cfg(target_arch = "wasm32")]
    document: Document,
    #[cfg(target_arch = "wasm32")]
    elements: HashMap<String, Option<Element>>,
    #[cfg(not(target_arch = "wasm32"))]
    window: crate::platform::Window,
    shown: HashMap<String, String>,
}

impl Hud {
    #[cfg(target_arch = "wasm32")]
    pub fn new(window: &crate::platform::Window) -> Hud {
        Hud {
            document: window.document().expect("a page has a document"),
            elements: HashMap::new(),
            shown: HashMap::new(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(window: &crate::platform::Window) -> Hud {
        Hud { window: window.clone(), shown: HashMap::new() }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set(&mut self, id: &str, text: &str) {
        if self.shown.get(id).is_none_or(|shown| shown != text) {
            crate::platform::set_text(&self.window, id, text);
            self.shown.insert(id.into(), text.into());
        }
    }

    /// The help's table and the like are HTML, which a native program
    /// does not show: it keeps them, as it keeps a readout's text.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_html(&mut self, id: &str, html: &str) {
        self.set(id, html);
    }

    #[cfg(target_arch = "wasm32")]
    pub fn set(&mut self, id: &str, text: &str) {
        if self.shown.get(id).is_some_and(|shown| shown == text) {
            return;
        }
        let document = &self.document;
        let element = self
            .elements
            .entry(id.into())
            .or_insert_with(|| document.get_element_by_id(id));
        if let Some(element) = element {
            element.set_text_content(Some(text));
        }
        self.shown.insert(id.into(), text.into());
    }

    /// Like `set`, for an element's contents as HTML.
    #[cfg(target_arch = "wasm32")]
    pub fn set_html(&mut self, id: &str, html: &str) {
        if self.shown.get(id).is_some_and(|shown| shown == html) {
            return;
        }
        if let Some(element) = self.document.get_element_by_id(id) {
            element.set_inner_html(html);
        }
        self.shown.insert(id.into(), html.into());
    }

    pub(crate) fn text(&self, id: &str) -> &str { self.shown.get(id).map_or("", String::as_str) }

    pub fn show(&mut self, readouts: &[(&'static str, String)]) {
        for (id, text) in readouts {
            self.set(id, text);
        }
    }
}

/// The engine's speed: a propeller's in rev/min, each jet's in percent.
fn rpm(t: &sim::Telemetry) -> String {
    let jets: Vec<String> = t.jets.iter().flatten().map(|j| format!("{:.0}", j.speed * 100.0)).collect();
    if jets.is_empty() { format!("{:.0}", (t.rpm / 10.0).round() * 10.0) } else { jets.join("/") + "%" }
}
