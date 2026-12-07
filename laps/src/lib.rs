//! Build tools use this crate to measure elapsed time and distribute work across cores.
//! Set `EZFS_LAPS` to report the elapsed time for each phase on standard error.

pub mod ids;
pub mod parallel;

use std::sync::Mutex;
use std::time::Instant;

static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// Ends the phase `name`: says how long it took since the last was
/// ended, or since the first call.
pub fn lap(name: &str) {
    if std::env::var_os("EZFS_LAPS").is_none() {
        return;
    }
    let mut last = LAST.lock().expect("nothing panics holding it");
    let now = Instant::now();
    if let Some(before) = *last {
        eprintln!("{:8.2} s  {name}", (now - before).as_secs_f64());
    }
    *last = Some(now);
}
