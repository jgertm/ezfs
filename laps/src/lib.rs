//! For the build's tools: where a run's time went, and work shared out
//! over the machine's cores.
//!
//! With `FLIGHTSIM_LAPS` set, a tool says each phase's wall time on
//! standard error as it ends (`lap`): for finding what is slow in a
//! build step. It changes no output. README, "Profiling".

pub mod ids;
pub mod parallel;

use std::sync::Mutex;
use std::time::Instant;

static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// Ends the phase `name`: says how long it took since the last was
/// ended, or since the first call.
pub fn lap(name: &str) {
    if std::env::var_os("FLIGHTSIM_LAPS").is_none() {
        return;
    }
    let mut last = LAST.lock().expect("nothing panics holding it");
    let now = Instant::now();
    if let Some(before) = *last {
        eprintln!("{:8.2} s  {name}", (now - before).as_secs_f64());
    }
    *last = Some(now);
}
