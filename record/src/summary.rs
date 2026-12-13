//! What a window of a session shows, in short: where the aircraft was,
//! the levels held and their changes, and the frame times. Pure: items
//! in, a summary out.

use serde::Serialize;

use crate::{Frame, Item, Level, flags};

/// A frame is late where it comes more than this many frames of the
/// held rate after the frame before: as the timed Deck flights count a
/// missed frame (deck/flights/frames.py, `MISSED`).
pub const LATE: f64 = 1.5;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Place {
    /// POSIX ms, UTC.
    pub utc: f64,
    /// Degrees, and m above the WGS 84 ellipsoid.
    pub lat: f64,
    pub lon: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Quantiles {
    pub count: usize,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub utc: f64,
    pub scale: f32,
    pub rung: u8,
    pub rate: f64,
    pub reach: u8,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Summary {
    pub from: f64,
    pub to: f64,
    /// Where the aircraft was at the window's start, middle and end.
    pub places: Vec<Place>,
    /// The level at the window's start, and each change in it.
    pub level: Option<Change>,
    pub changes: Vec<Change>,
    /// Calls for a frame, and frames given to the GPU.
    pub calls: usize,
    pub given: usize,
    /// The time between frames given, ms; the page's time and the GPU's
    /// for each frame given, ms.
    pub interval_ms: Quantiles,
    pub cpu_ms: Quantiles,
    pub gpu_ms: Quantiles,
    /// Frames given later than `LATE` frames of the rate held, and when.
    pub late: Vec<(f64, f64)>,
    /// Shares of the calls with the flight held, paused, and the menu
    /// open.
    pub waiting: f64,
    pub paused: f64,
    pub menu: f64,
}

fn quantiles(values: &mut [f64]) -> Quantiles {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n == 0 {
        return Quantiles::default();
    }
    let at = |q: f64| values[((q * (n - 1) as f64).round() as usize).min(n - 1)];
    Quantiles { count: n, p50: at(0.5), p95: at(0.95), p99: at(0.99), max: values[n - 1] }
}

fn change(utc: f64, level: &Level) -> Change {
    Change { utc, scale: level.scale, rung: level.rung, rate: level.rate, reach: level.reach, why: level.why.clone() }
}

fn place(frame: &Frame) -> Place {
    let g = geodesy::from_ecef(glam::DVec3::from_array(frame.pos));
    Place { utc: frame.utc, lat: g.lat.to_degrees(), lon: g.lon.to_degrees(), height: g.height }
}

/// The summary of the items' frames from `from` to `to`, POSIX ms.
/// Items are in the order written: a level item is in force from the
/// frame after it.
pub fn summary(items: &[Item], from: f64, to: f64) -> Summary {
    let mut out = Summary { from, to, ..Summary::default() };
    let mut level: Option<Level> = None;
    let mut last_given: Option<f64> = None;
    let (mut intervals, mut cpu, mut gpu) = (Vec::new(), Vec::new(), Vec::new());
    let mut frames: Vec<&Frame> = Vec::new();
    let (mut waiting, mut paused, mut menu) = (0usize, 0usize, 0usize);
    let mut utc = f64::NAN;
    for item in items {
        match item {
            Item::Level(l) => {
                if level.as_ref().is_none_or(|was| (was.scale, was.rung, was.rate, was.reach) != (l.scale, l.rung, l.rate, l.reach)) && utc >= from && utc <= to {
                    out.changes.push(change(utc, l));
                }
                level = Some(l.clone());
            }
            Item::Frame(f) => {
                utc = f.utc;
                if f.utc < from {
                    if f.flags & flags::GAVE != 0 {
                        last_given = Some(f.now);
                    }
                    continue;
                }
                if f.utc > to {
                    break;
                }
                if out.calls == 0 {
                    out.level = level.as_ref().map(|l| change(f.utc, l));
                }
                out.calls += 1;
                frames.push(f);
                waiting += usize::from(f.flags & flags::WAITING != 0);
                paused += usize::from(f.flags & flags::PAUSED != 0);
                menu += usize::from(f.flags & flags::MENU != 0);
                if f.flags & flags::GAVE == 0 {
                    continue;
                }
                out.given += 1;
                cpu.push(f64::from(f.cpu_ms));
                if f.gpu_ms.is_finite() {
                    gpu.push(f64::from(f.gpu_ms));
                }
                if let Some(last) = last_given {
                    let interval = f.now - last;
                    intervals.push(interval);
                    if let Some(l) = &level
                        && interval > LATE * 1000.0 / l.rate
                    {
                        out.late.push((f.utc, interval));
                    }
                }
                last_given = Some(f.now);
            }
            _ => {}
        }
    }
    if let (Some(first), Some(last)) = (frames.first(), frames.last()) {
        out.places = vec![place(first), place(frames[frames.len() / 2]), place(last)];
    }
    out.interval_ms = quantiles(&mut intervals);
    out.cpu_ms = quantiles(&mut cpu);
    out.gpu_ms = quantiles(&mut gpu);
    let calls = out.calls.max(1) as f64;
    (out.waiting, out.paused, out.menu) = (waiting as f64 / calls, paused as f64 / calls, menu as f64 / calls);
    out
}

impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "window {} to {}", crate::iso(self.from), crate::iso(self.to))?;
        for p in &self.places {
            writeln!(f, "  at {}: {:.5}, {:.5}, {:.0} m above the ellipsoid", crate::iso(p.utc), p.lat, p.lon, p.height)?;
        }
        let level = |c: &Change| format!("scale {:.3}, rung {}, {:.0} frames/s, reach {} ({})", c.scale, c.rung, c.rate, c.reach, c.why);
        match &self.level {
            Some(c) => writeln!(f, "  level: {}", level(c))?,
            None => writeln!(f, "  level: none recorded (no fidelity, or the address holds it)")?,
        }
        for c in &self.changes {
            writeln!(f, "  change at {}: {}", crate::iso(c.utc), level(c))?;
        }
        let q = |q: &Quantiles| format!("p50 {:.1}, p95 {:.1}, p99 {:.1}, max {:.1} ms ({} frames)", q.p50, q.p95, q.p99, q.max, q.count);
        writeln!(f, "  {} calls, {} frames given", self.calls, self.given)?;
        writeln!(f, "  between frames: {}", q(&self.interval_ms))?;
        writeln!(f, "  page: {}", q(&self.cpu_ms))?;
        writeln!(f, "  GPU: {}", q(&self.gpu_ms))?;
        writeln!(f, "  late frames: {}", self.late.len())?;
        for (utc, ms) in self.late.iter().take(20) {
            writeln!(f, "    {} {ms:.1} ms", crate::iso(*utc))?;
        }
        write!(f, "  held {:.0}%, paused {:.0}%, menu open {:.0}% of calls", self.waiting * 100.0, self.paused * 100.0, self.menu * 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(now: f64, gave: bool) -> Item {
        Item::Frame(Frame { now, utc: 1e12 + now, flags: if gave { flags::GAVE } else { 0 }, cpu_ms: 4.0, gpu_ms: 10.0, pos: [6_378_137.0, 0.0, 0.0], att: [0.0, 0.0, 0.0, 1.0], ev100: 12.0 })
    }

    fn level(rate: f64) -> Item {
        Item::Level(Level { scale: 1.0, rung: 0, rate, reach: 0, display: 60.0, why: "Settled".into() })
    }

    /// Frames 1/60 s apart at 60 frames/s, one 50 ms gap: one late frame.
    #[test]
    fn late_frames_are_counted() {
        let mut items = vec![level(60.0)];
        let mut now = 0.0;
        for n in 0..120 {
            now += if n == 60 { 50.0 } else { 1000.0 / 60.0 };
            items.push(frame(now, true));
        }
        let s = summary(&items, 1e12, 1e12 + 10_000.0);
        assert_eq!((s.calls, s.given), (120, 120));
        assert_eq!(s.late.len(), 1);
        assert!((s.interval_ms.p50 - 1000.0 / 60.0).abs() < 1e-9);
        assert_eq!(s.places[0].lat, 0.0);
        assert_eq!(s.level.as_ref().map(|l| l.rate), Some(60.0));
    }

    /// A level change in the window is listed with its time.
    #[test]
    fn changes_are_listed() {
        let items = vec![level(60.0), frame(10.0, true), frame(20.0, true), level(30.0), frame(40.0, true), level(30.0), frame(80.0, true)];
        let s = summary(&items, 1e12, 1e12 + 1000.0);
        assert_eq!(s.changes.len(), 1);
        assert_eq!(s.changes[0].rate, 30.0);
        assert_eq!(s.changes[0].utc, 1e12 + 20.0);
        // Only frames given count for intervals; a call that gave none does not.
        let s = summary(&[level(60.0), frame(0.0, true), frame(5.0, false), frame(16.0, true)], 0.0, 2e12);
        assert_eq!((s.calls, s.given, s.interval_ms.count), (3, 2, 1));
    }
}
