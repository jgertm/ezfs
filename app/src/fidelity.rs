//! The page's side of its fidelity (`render::scale`, README "Render
//! scale"): what it tells the controller and what it does with the
//! level it says. The controller is pure; here are the clock, the
//! storage and the renderer.
//!
//! A flight with no `scale` set, not still, not driven and not a survey
//! has one. Each call for a frame is a tick; each frame drawn, once the
//! GPU has done it, a sample: the page's own time for it, and the GPU's,
//! from its timestamps where the browser has them and otherwise from
//! the frame's work starting (given, or the frame before done if that was
//! later) to its being done. Until the picture has first been complete
//! nothing is measured: the ground is still coming. The page gives the
//! GPU a frame no sooner than a frame of the level's rate after the
//! last, half a tick early.
//!
//! **Saved.** The level the page settles at is kept in local storage,
//! `flightsim.fidelity.v1`, with the adapter and the canvas's size it
//! was found for; a page on the same adapter at the same size starts
//! there. Storage that cannot be read or written is as if empty.

use render::scale::{self, Input, Level, Sample, State};

/// Versioned: a level saved under another meaning is not read.
pub const KEY: &str = "flightsim.fidelity.v1";

pub struct Fidelity {
    pub state: State,
    /// What the level was last applied as.
    applied: Option<Level>,
    /// The tuning and detail the page's address asked for, which the
    /// rungs are laid over.
    base: render::Tuning,
    base_detail: f64,
    /// What a level is saved under, and the level saved last.
    key: String,
    saved: Option<Level>,
    /// When the last frame's work was done.
    last_done: Option<f64>,
    /// The GPU's time as the controller is told it, times this: a test's
    /// or a timing's slower GPU (`fidelity=slow:K`).
    pub slow: f64,
    /// The canvas's size the bounds are of.
    size: (u32, u32),
    /// The GPU's time of the latest frame whose timestamps came back.
    pub gpu_timed: Option<f64>,
    /// The level the page started at, and whether it was the one saved.
    first: (Level, bool),
}

/// The level saved, as stored.
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    key: String,
    scale: f32,
    rung: usize,
    rate: f64,
}

/// What a level is kept under: the adapter as WebGPU describes it, and
/// the canvas's size in device pixels.
pub fn key(adapter: &str, (width, height): (u32, u32)) -> String {
    format!("{adapter} | {width}x{height}")
}

impl Fidelity {
    pub fn new(now: f64, size: (u32, u32), ratio: f64, adapter: &str, base: render::Tuning, base_detail: f64, slow: f64) -> Fidelity {
        let key = key(adapter, size);
        let saved = load(&key);
        let bounds = scale::bounds(size, ratio);
        let state = State::new(now, bounds, saved);
        let first = (state.level, saved.is_some());
        Fidelity { state, applied: None, base, base_detail, key, saved, last_done: None, slow, size, gpu_timed: None, first }
    }

    /// A call for a frame at `now`; `measuring` false until the picture
    /// has first been complete.
    pub fn tick(&mut self, now: f64, size: (u32, u32), ratio: f64, adapter: &str, measuring: bool) {
        if size != self.size {
            self.size = size;
            self.key = key(adapter, size);
            self.saved = load(&self.key);
            self.step(Input::Resized(now, scale::bounds(size, ratio)));
            self.last_done = None;
        }
        self.step(Input::Tick(now));
        if !measuring {
            self.step(Input::Interrupt(now));
            self.last_done = None;
        }
    }

    /// A frame given at `given`, its work done at `done`, which took the
    /// page `cpu` ms and the GPU `gpu` ms where that is measured.
    pub fn done(&mut self, given: f64, done: f64, cpu: f64, gpu: Option<f64>) {
        let started = self.last_done.map_or(given, |last| last.max(given));
        let gpu = gpu.unwrap_or(done - started).max(0.0) * self.slow;
        let interval = self.last_done.map_or(0.0, |last| done - last);
        self.last_done = Some(done);
        self.step(Input::Frame(Sample { now: done, interval, cpu, gpu: Some(gpu) }));
    }

    fn step(&mut self, input: Input) {
        let bounds = self.state.bounds;
        let state = std::mem::replace(&mut self.state, State::new(0.0, bounds, None));
        self.state = scale::step(state, input);
    }

    /// Whether a frame may be given at `now`, the last having been given
    /// at `given`: a frame of the rate after it, less half a tick.
    pub fn due(&self, now: f64, given: f64) -> bool {
        let tick = 1000.0 / self.state.display;
        now - given >= 1000.0 / self.state.level.rate - tick / 2.0
    }

    /// The level to draw at, if it is not what was last applied.
    pub fn changed(&mut self) -> Option<Level> {
        let level = self.state.level;
        (self.applied != Some(level)).then(|| {
            self.applied = Some(level);
            level
        })
    }

    /// The tuning and the detail of a level.
    pub fn drawn(&self, level: &Level) -> (render::Tuning, f64) {
        let rung = level.rung();
        let large_pixels = match (self.base.large_pixels, rung.large_pixels) {
            (0, r) => r,
            (b, 0) => b,
            (b, r) => b.min(r),
        };
        (render::Tuning { large_pixels, ..self.base }, self.base_detail * rung.detail)
    }

    /// Keeps the level, where it has held and is not what is kept.
    pub fn save(&mut self) {
        if !self.state.settled || self.state.load.is_none() || self.saved == Some(self.state.level) {
            return;
        }
        let level = self.state.level;
        self.saved = Some(level);
        store(&Saved { key: self.key.clone(), scale: level.scale, rung: level.rung, rate: level.rate });
    }

    /// What `data-fidelity` says.
    pub fn describe(&self) -> String {
        let s = &self.state;
        let load = s.load.map(|l| serde_json::json!({"cpu": round(l.cpu), "gpu": round(l.gpu), "interval": round(l.interval)}));
        serde_json::json!({
            "scale": s.level.scale,
            "rung": s.level.rung,
            "rung_name": s.level.rung().name,
            "rate": s.level.rate,
            "display": s.display,
            "least": s.bounds.least,
            "most": s.bounds.most,
            "share": round(s.share),
            "why": format!("{:?}", s.why),
            "settled": s.settled,
            "short": s.short,
            "hold": s.hold,
            "load": load,
            "saved": self.saved.map(|l| serde_json::json!({"scale": l.scale, "rung": l.rung, "rate": l.rate})),
            "slow": self.slow,
            "first": {"scale": self.first.0.scale, "rung": self.first.0.rung, "rate": self.first.0.rate, "saved": self.first.1},
        })
        .to_string()
    }
}

impl Fidelity {
    /// What telemetry sends of it.
    pub fn telemetry(&self) -> telemetry::Fidelity {
        let s = &self.state;
        telemetry::Fidelity {
            rung: s.level.rung().name.to_string(),
            rate: s.level.rate,
            display: s.display,
            cpu_ms: s.load.map(|l| round(l.cpu)),
            gpu_ms: s.load.map(|l| round(l.gpu)),
            interval_ms: s.load.map(|l| round(l.interval)),
            share: round(s.share),
            why: format!("{:?}", s.why),
            short: s.short,
        }
    }
}

fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// The level saved under `key`, if any: storage that throws or holds
/// something else is as if empty.
#[cfg(target_arch = "wasm32")]
fn load(key: &str) -> Option<Level> {
    let json = storage()?.get_item(KEY).ok()??;
    let saved: Saved = serde_json::from_str(&json).ok()?;
    (saved.key == key && saved.scale.is_finite() && saved.rate.is_finite()).then_some(Level { scale: saved.scale, rung: saved.rung, rate: saved.rate })
}

#[cfg(target_arch = "wasm32")]
fn store(saved: &Saved) {
    if let (Some(storage), Ok(json)) = (storage(), serde_json::to_string(saved)) {
        let _ = storage.set_item(KEY, &json);
    }
}

/// The native program keeps nothing: the Steam Deck's level is found
/// again each flight.
#[cfg(not(target_arch = "wasm32"))]
fn load(_: &str) -> Option<Level> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn store(_: &Saved) {}
