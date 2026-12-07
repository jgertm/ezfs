//! The watchdog: a thread that writes to the log (`log`) when the frame thread stops.
//! The frame thread calls `beat` after each frame. The last stage it passed is `render::last_stage`.
//! After `STALL` with no beat, the watchdog writes the time and the last stage.
//! It writes again at each doubling of the time, and once when frames start again.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The time with no frame that the watchdog reports, ms.
pub const STALL: f64 = 5000.0;

/// The program's clock at the last frame, ms, as `f64` bits.
static BEAT: AtomicU64 = AtomicU64::new(0);

/// Notes that the frame thread completed a frame at `now`, ms.
pub fn beat(now: f64) {
    BEAT.store(now.to_bits(), Ordering::Release);
}

/// What the watchdog writes at `now` after a beat at `last`, given the stall it last reported, ms.
/// Returns the line and the stall now reported.
pub fn check(now: f64, last: f64, reported: f64, stage: &str) -> (Option<String>, f64) {
    let since = now - last;
    if since < STALL {
        let line = (reported > 0.0).then(|| format!("watchdog: frames again after {:.1} s", reported / 1000.0));
        return (line, 0.0);
    }
    if since >= reported.max(STALL / 2.0) * 2.0 || reported == 0.0 {
        return (Some(format!("watchdog: no frame for {:.1} s, last stage {stage}", since / 1000.0)), since);
    }
    (None, reported)
}

/// Starts the watchdog thread.
pub fn start() {
    beat(app::native::now());
    let spawned = std::thread::Builder::new().name("watchdog".into()).spawn(|| {
        let mut reported = 0.0;
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let last = f64::from_bits(BEAT.load(Ordering::Acquire));
            let (line, now_reported) = check(app::native::now(), last, reported, render::last_stage());
            if let Some(line) = line {
                crate::log::line(&line);
            }
            reported = now_reported;
        }
    });
    if let Err(e) = spawned {
        crate::log::line(&format!("watchdog: not started: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stall is reported at 5 s, then at 10, 20 and 40 s, and its end once.
    #[test]
    fn a_stall_is_reported_at_each_doubling_and_its_end_once() {
        let mut reported = 0.0;
        let mut lines = Vec::new();
        for now in (0..=50_000).step_by(500).map(f64::from) {
            let (line, r) = check(now, 0.0, reported, "render: surface");
            reported = r;
            lines.extend(line);
        }
        let (line, r) = check(50_500.0, 50_400.0, reported, "hud");
        lines.extend(line);
        assert_eq!(r, 0.0);
        assert_eq!(
            lines,
            [
                "watchdog: no frame for 5.0 s, last stage render: surface",
                "watchdog: no frame for 10.0 s, last stage render: surface",
                "watchdog: no frame for 20.0 s, last stage render: surface",
                "watchdog: no frame for 40.0 s, last stage render: surface",
                "watchdog: frames again after 40.0 s",
            ]
        );
        assert_eq!(check(1000.0, 900.0, 0.0, "hud"), (None, 0.0));
    }
}
