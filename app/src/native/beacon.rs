//! Telemetry in a native program: none. The page's records go to the
//! server it came from (`beacon` in the page); a native program's
//! timings are its bench's report (native/). What the shared code asks
//! of a session is here, and there never is one.

use telemetry::Tally;

use crate::App;

pub const EVERY: f64 = 1000.0;

pub struct Sender {
    pub tally: Tally,
    pub drawn: (u64, u32, u64),
    pub camera: [f64; 3],
    pub first_frame: bool,
    pub every: f64,
}

impl Sender {
    pub fn exposure(&mut self, _: render::metering::Exposure, _: bool, _: Option<render::Metered>, _: u32) {}
    pub fn inspected(&mut self, _: Vec<render::inspect::Summary>) {}
}

pub fn began(_: &str, _: &str) {}

pub fn ended(_: &str, _: &str) {}

pub fn lost(_: &str) {}

pub fn send_step(_: &mut App, _: &Tally, _: f64) -> Option<()> {
    None
}
