//! The instrument readouts, as text in DOM elements over the canvas.

use std::collections::HashMap;

use sim::Telemetry;
use web_sys::{Document, Element};

use crate::flight::{Camera, Flight};

/// The help panel's table, as HTML, from the rows `input::help` gives.
pub fn help_table(rows: &[Vec<&str>]) -> String {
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

/// What each readout should say, keyed by element id.
pub fn readouts(flight: &Flight, t: &Telemetry, loading: bool) -> Vec<(&'static str, String)> {
    let warning = if flight.state.crashed {
        "CRASHED · Backspace to restart"
    } else if flight.paused {
        "PAUSED"
    } else if loading {
        "LOADING TERRAIN"
    } else if t.stalled && !t.on_ground {
        "STALL"
    } else {
        ""
    };
    let c = &flight.controls;
    vec![
        ("ias", format!("{:.0}", t.ias * KNOTS)),
        ("gs", format!("{:.0}", t.ground_speed * KNOTS)),
        ("alt", format!("{:.0}", (t.altitude * FEET / 10.0).round() * 10.0)),
        ("hdg", format!("{:03.0}", t.heading.to_degrees().round() % 360.0)),
        ("vs", format!("{:+.0}", (t.vertical_speed * FEET_PER_MINUTE / 50.0).round() * 50.0)),
        ("thr", format!("{:.0}", c.throttle * 100.0)),
        ("trim", format!("{:+.0}", c.trim * 100.0)),
        // Empty, and so hidden, for an aircraft without them in the cockpit.
        ("aileron_trim", if t.aileron_trim { format!("{:+.0}", c.roll_trim * 100.0) } else { String::new() }),
        ("rudder_trim", if t.rudder_trim { format!("{:+.0}", c.yaw_trim * 100.0) } else { String::new() }),
        ("rpm", format!("{:.0}", (t.rpm / 10.0).round() * 10.0)),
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

/// How much a new GPU time moves the one shown: it settles in about
/// twenty measurements, and a single slow frame barely shows.
const GPU_SMOOTHING: f64 = 0.1;

/// The GPU time to show after a new measurement, ms: an exponential
/// moving average, starting from the first.
pub fn smooth(shown: Option<f64>, measured: f64) -> f64 {
    shown.map_or(measured, |shown| shown + GPU_SMOOTHING * (measured - shown))
}

/// Writes readouts to the page, touching only elements whose text changed.
pub struct Hud {
    document: Document,
    elements: HashMap<String, Option<Element>>,
    shown: HashMap<String, String>,
}

impl Hud {
    pub fn new(document: Document) -> Hud {
        Hud {
            document,
            elements: HashMap::new(),
            shown: HashMap::new(),
        }
    }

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
    pub fn set_html(&mut self, id: &str, html: &str) {
        if self.shown.get(id).is_some_and(|shown| shown == html) {
            return;
        }
        if let Some(element) = self.document.get_element_by_id(id) {
            element.set_inner_html(html);
        }
        self.shown.insert(id.into(), html.into());
    }

    pub fn show(&mut self, readouts: &[(&'static str, String)]) {
        for (id, text) in readouts {
            self.set(id, text);
        }
    }
}
