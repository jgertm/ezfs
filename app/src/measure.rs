//! What the page tells the tools that measure it.
//!
//! The gallery (`gallery/`) and the benchmark page (`web/bench.html`)
//! load this page and read two attributes of its `<body>`:
//!
//! - `data-stats`, set once the picture is complete: what drawing it
//!   takes, a `perf::Counts` as JSON. With `?overdraw` it waits for the
//!   count of how much each draw shades, where that can be counted.
//! - `data-bench`, with `?bench=<frames>`, set once that many frames
//!   have been timed: a `perf::Measured` as JSON.
//!
//! Timing starts when the picture is complete. The scene should be
//! paused, so that every frame draws the same thing; the page draws
//! every frame regardless. The first frames are left out, while the
//! browser and the GPU settle into a rhythm.

use perf::{Counts, Draw, Measured, Pass, PassTime, distribution};
use render::{DrawStats, Stats};

/// A frame's counts, as the tools take them. `draws` are the frame's own
/// or, where the scene's shading has been counted, the ones that came
/// with the count.
pub fn counts(backend: &str, size: (u32, u32), stats: &Stats, draws: &[DrawStats]) -> Counts {
    Counts {
        backend: backend.into(),
        width: size.0,
        height: size.1,
        memory_mib: (stats.memory_bytes() as f64 / (1 << 20) as f64).round() as u64,
        passes: stats
            .passes
            .iter()
            .map(|pass| Pass {
                name: pass.name.into(),
                draw_calls: pass.draw_calls,
                triangles: pass.triangles,
                pixels: pass.pixels,
                samples: pass.samples,
                bytes_written: pass.bytes_written,
            })
            .collect(),
        draws: draws
            .iter()
            .map(|draw| Draw {
                name: draw.name.into(),
                pass: draw.pass.into(),
                operations: draw.cost.operations,
                texture_reads: draw.cost.texture_reads,
                // To a thousandth: the last digits of a count depend on
                // how a GPU rounds the edges of triangles.
                coverage: draw.coverage.map(|coverage| (coverage * 1000.0).round() / 1000.0),
            })
            .collect(),
    }
}

/// The most frames that are left out before timing starts.
const WARM_UP: u32 = 10;

/// How many frames to wait for the GPU's last pass times after the
/// frames have been timed, on top of as many as were timed. Pass times
/// arrive a few frames late, and not every frame's are measured.
const PATIENCE: u32 = 30;

/// The frames timed so far.
#[derive(Clone, Debug)]
pub struct Bench {
    /// How many frames to time.
    frames: u32,
    /// How many frames have been seen, timed or not.
    seen: u32,
    /// Frame to frame, ms.
    frame_ms: Vec<f64>,
    /// The page's own work on each frame, ms.
    cpu_ms: Vec<f64>,
    /// The names of the passes, and for each frame whose pass times
    /// arrived, the time of each pass, ms.
    passes: Vec<&'static str>,
    gpu_ms: Vec<Vec<f64>>,
    /// The GPU time of each of those frames, first pass to last.
    gpu_frame_ms: Vec<f64>,
}

/// One frame, as the benchmark sees it.
pub struct Frame<'a> {
    /// Since the frame before, ms.
    pub frame_ms: f64,
    /// What the page's own code took, ms.
    pub cpu_ms: f64,
    pub stats: &'a Stats,
}

impl Bench {
    pub fn new(frames: u32) -> Bench {
        Bench {
            frames,
            seen: 0,
            frame_ms: Vec::new(),
            cpu_ms: Vec::new(),
            passes: Vec::new(),
            gpu_ms: Vec::new(),
            gpu_frame_ms: Vec::new(),
        }
    }

    /// Whether there is nothing left to wait for. `timed` says whether
    /// the renderer measures pass times at all.
    pub fn done(&self, timed: bool) -> bool {
        let warm_up = WARM_UP.min(self.frames);
        let all = self.frame_ms.len() as u32 >= self.frames;
        let waited = self.seen >= warm_up + 2 * self.frames + PATIENCE;
        all && (!timed || self.gpu_ms.len() as u32 >= self.frames || waited)
    }
}

/// The benchmark after one more frame.
pub fn record(bench: Bench, frame: &Frame) -> Bench {
    let mut bench = Bench {
        seen: bench.seen + 1,
        ..bench
    };
    if bench.seen <= WARM_UP.min(bench.frames) {
        return bench;
    }
    // To the microsecond: no clock here is finer.
    let rounded = |ms: f64| (ms * 1000.0).round() / 1000.0;
    if (bench.frame_ms.len() as u32) < bench.frames {
        bench.frame_ms.push(rounded(frame.frame_ms));
        bench.cpu_ms.push(rounded(frame.cpu_ms));
    }
    // Pass times are of a frame a little earlier, which drew the same.
    let times: Option<Vec<f64>> = frame.stats.passes.iter().map(|pass| pass.gpu_ms.map(rounded)).collect();
    if let Some(times) = times.filter(|_| (bench.gpu_ms.len() as u32) < bench.frames) {
        bench.passes = frame.stats.passes.iter().map(|pass| pass.name).collect();
        bench.gpu_ms.push(times);
        bench.gpu_frame_ms.extend(frame.stats.gpu_ms().map(rounded));
    }
    bench
}

/// What was measured, once `done`. None before any frame was timed.
pub fn result(bench: &Bench, counts: Counts) -> Option<Measured> {
    let totals = &bench.gpu_frame_ms;
    let pass_times = |(i, name): (usize, &&str)| {
        let times: Vec<f64> = bench.gpu_ms.iter().map(|passes| passes[i]).collect();
        Some(PassTime {
            name: name.to_string(),
            ms: distribution(&times)?,
        })
    };
    Some(Measured {
        counts,
        frames: bench.frames,
        frame_ms: distribution(&bench.frame_ms)?,
        cpu_ms: distribution(&bench.cpu_ms)?,
        gpu_ms: bench.passes.iter().enumerate().filter_map(pass_times).collect(),
        gpu_total_ms: distribution(totals),
    })
}
