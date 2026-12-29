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
//! no level is judged: the ground is still coming. But a scale that is far
//! too much for the GPU, by its timestamps, falls (`scale::Input::Starting`).
//! The page gives the GPU a frame no sooner than a frame of the level's
//! rate after the last, half a tick early.
//!
//! **Not measured** either: frames while the picture is incomplete within
//! `LOADING` of a level being applied. A level re-chooses the terrain's,
//! the buildings' and the landmarks' detail by the picture's pixels, and
//! the tiles that then come and are meshed on the page's thread are the
//! change's cost once, not the level's: judged as the level's, a step up
//! on a loaded GPU was taken back again and again (2026-12-04). A scale
//! that the GPU cannot hold still falls at once (`scale::Input::Loading`).
//!
//! **Fed** (`fidelity=fed`, for a test): the page's own ticks and frames
//! are not given to the controller; `window.ezfsFidelityFeed(json)`
//! gives it inputs whose times the test chose, and the page draws at the
//! level they lead to. The controller's dynamics are the unit tests'
//! (`render::scale`); this holds the page's wiring to it.
//!
//! **Display modes.** Where the program can set the display's rate it
//! tells the rates (`modes`); the controller may then choose a rate that
//! only one of them paces, and `wanted` says the display to set.
//!
//! **Saved.** The level the page settles at is kept in local storage,
//! `ezfs.fidelity.v2`, or in the native program's data, with the adapter
//! and the canvas's size it was found for; a page on the same adapter at
//! the same size starts there. Storage that cannot be read or written is as if empty.

use render::scale::{self, Input, Level, Sample, State};

/// Versioned: a level saved under another meaning is not read.
pub const KEY: &str = "ezfs.fidelity.v2";

/// After a level is applied, how long an incomplete picture is the
/// change's loading, ms.
pub const LOADING: f64 = 5000.0;

/// How long the buildings' tiles may go without all those wanted drawn
/// before they are behind the flight (`scale::Input::Behind`), ms: a
/// few times what a tile takes to come and be meshed one piece a frame
/// (`turn`).
pub const BEHIND: f64 = 4000.0;

pub struct Fidelity {
    pub state: State,
    /// What the level was last applied as.
    applied: Option<Level>,
    /// The detail the page's address asked for, which the rungs are
    /// laid over.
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
    /// When a level was last applied, and whether the last frame's
    /// picture was incomplete.
    applied_at: f64,
    pub incomplete: bool,
    /// Whether only `feed` steps the controller (`fidelity=fed`).
    fed: bool,
    /// The program flies nothing yet (`hold`).
    held: bool,
    /// The most the picture may be, as a share of the canvas across: a
    /// device's memory's (`render::memory::plan`); 1 for none.
    most: f32,
    /// The least share of that at which a rate is kept (`scale::Bounds`).
    favoured: f64,
    /// Whether the buildings may reach out (`render::scale`, "Reach"):
    /// the GPU's time measured, and no reach held by the address.
    far: bool,
    /// Since when the buildings have not had all their tiles drawn.
    behind_since: Option<f64>,
    /// The display's rate, Hz, where the program knows it: a window's
    /// monitor's. The ticks told are then the display's own, each
    /// `1000 / display` ms after the last, and not the calls for a
    /// frame: a program's loop calls when it will, a browser at each
    /// tick.
    pub display: Option<f64>,
    /// The rate the ticks told last were of, and the last one's number.
    ticked: Option<(f64, f64)>,
}

/// The fidelity's bounds kept within `most` (`render::memory::Plan`),
/// with the reach only where it may go `far`, and a rate kept down to
/// `favoured` of the most.
pub fn capped(bounds: scale::Bounds, most: f32, favoured: f64, far: bool) -> scale::Bounds {
    let most = bounds.most.min(most);
    scale::Bounds { favoured, least: bounds.least.min(most), most, start: bounds.start.min(most), reach: if far { bounds.reach } else { 0 } }
}

/// An input as a test feeds it (`fidelity=fed`): `{"tick": ms}`,
/// `{"interrupt": ms}`, `{"starting": ms}`, `{"frame": [done ms, interval ms, cpu ms,
/// gpu ms]}`, `{"cost": [ms, share at each step of the reach]}`, or
/// `{"modes": [Hz...]}`, the display rates the program can set.
#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fed {
    Tick(f64),
    Interrupt(f64),
    Starting(f64),
    Frame([f64; 4]),
    Cost(Vec<f64>),
    Modes(Vec<f64>),
}

/// Display rates as the controller is told them: up to `scale::MODES`,
/// 0 for none.
fn modes_input(modes: &[f64]) -> Input {
    let mut told = [0.0; scale::MODES];
    for (t, m) in told.iter_mut().zip(modes) {
        *t = *m;
    }
    Input::Modes(told)
}

/// The level saved, as stored.
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    key: String,
    scale: f32,
    rung: usize,
    rate: f64,
    /// Absent from levels saved before the reach: none.
    #[serde(default)]
    reach: usize,
}

/// What a level is kept under: the adapter as WebGPU describes it, and
/// the canvas's size in device pixels.
pub fn key(adapter: &str, (width, height): (u32, u32)) -> String {
    format!("{adapter} | {width}x{height}")
}

impl Fidelity {
    #[allow(clippy::too_many_arguments)]
    pub fn new(now: f64, size: (u32, u32), ratio: f64, adapter: &str, base_detail: f64, slow: f64, fed: bool, most: f32, favoured: f64, far: bool) -> Fidelity {
        let key = key(adapter, size);
        let saved = load(&key);
        let bounds = capped(scale::bounds(size, ratio), most, favoured, far);
        let state = State::new(now, bounds, saved);
        let first = (state.level, saved.is_some());
        Fidelity { state, applied: None, base_detail, key, saved, last_done: None, slow, size, gpu_timed: None, first, applied_at: now, incomplete: false, fed, held: false, most, favoured, far, behind_since: None, display: None, ticked: None }
    }

    /// A call for a frame at `now`; `measuring` false until the picture
    /// has first been complete.
    pub fn tick(&mut self, now: f64, size: (u32, u32), ratio: f64, adapter: &str, measuring: bool) {
        if size != self.size {
            self.size = size;
            self.key = key(adapter, size);
            self.saved = load(&self.key);
            let bounds = capped(scale::bounds(size, ratio), self.most, self.favoured, self.far);
            self.step(Input::Resized(now, bounds));
            // A window that comes to its size only after it opened: the
            // level saved for that size, where none was found before.
            if self.saved.is_some() && self.state.load.is_none() {
                let mut state = State::new(now, bounds, self.saved);
                (state.display, state.modes) = (self.state.display, std::mem::take(&mut self.state.modes));
                self.state = state;
                self.first = (self.state.level, true);
            }
            self.last_done = None;
        }
        if self.fed || self.held {
            return;
        }
        match self.display {
            None => self.step(Input::Tick(now)),
            Some(hz) => self.display_ticks(now, hz),
        }
        if !measuring {
            // Without timestamps a frame's time has the page's work in it,
            // which a start has much of.
            self.step(if self.gpu_timed.is_some() { Input::Starting(now) } else { Input::Interrupt(now) });
            self.last_done = None;
        } else if self.incomplete && now - self.applied_at < LOADING {
            self.step(Input::Loading(now));
        }
    }

    /// Whether the buildings had every tile they want drawn at `now`:
    /// where they have not for `BEHIND`, the controller is told, and
    /// again each `BEHIND` after. Within `LOADING` of a level applied
    /// the tiles it asks for are coming, and nothing is counted.
    pub fn buildings(&mut self, now: f64, kept_up: bool) {
        if self.fed || self.held || kept_up || now - self.applied_at < LOADING {
            self.behind_since = None;
            return;
        }
        let since = *self.behind_since.get_or_insert(now);
        if now - since >= BEHIND {
            self.step(Input::Behind(now));
            self.behind_since = Some(now);
        }
    }

    /// Tells the controller the display rates the program can set, where
    /// they are not what it was told last. A fed flight's are the test's.
    pub fn modes(&mut self, modes: &[f64]) {
        let known: Vec<f64> = modes.iter().copied().filter(|m| m.is_finite() && *m >= 29.5).take(scale::MODES).collect();
        if !self.fed && self.state.modes != known {
            self.step(modes_input(&known));
        }
    }

    /// Holds the level at `level`, whatever the frames take, while the
    /// program loads behind another (`native::handover`); let go, the
    /// controller starts afresh there.
    #[cfg(not(any(target_arch = "wasm32", stage)))]
    pub fn hold(&mut self, now: f64, level: Option<Level>, held: bool) {
        let known = |l: &Level| l.scale.is_finite() && l.rate.is_finite();
        let mut state = State::new(now, self.state.bounds, level.filter(known).or(Some(self.state.level)));
        (state.display, state.modes) = (self.state.display, std::mem::take(&mut self.state.modes));
        (self.state, self.held, self.last_done, self.ticked) = (state, held, None, None);
    }

    /// Whether the buildings may reach out: the page then measures what
    /// each step would cost (`crate::reach`).
    pub fn reaches(&self) -> bool {
        self.state.bounds.reach > 0
    }

    /// The share of the budget each step of the reach would take at
    /// `now` (`scale::Input::Cost`).
    pub fn cost(&mut self, now: f64, shares: [f64; scale::REACH.len()]) {
        if !self.fed {
            self.step(Input::Cost(now, shares));
        }
    }

    /// Tells the controller the ticks of a display of `hz` that have
    /// come by `now` since the last call: every one, so that the gaps
    /// it sees are the display's, however far apart the calls are. A
    /// call after `scale::GAP` tells one tick, and the controller takes
    /// the gap as its interruption.
    fn display_ticks(&mut self, now: f64, hz: f64) {
        let period = 1000.0 / hz;
        let tick = (now / period).floor();
        let from = match self.ticked {
            Some((of, last)) if of == hz && (tick - last) * period <= scale::GAP => last + 1.0,
            _ => tick,
        };
        self.ticked = Some((hz, tick));
        let mut n = from;
        while n <= tick {
            self.step(Input::Tick(n * period));
            n += 1.0;
        }
    }

    /// Steps the controller with inputs a test chose (`fidelity=fed`),
    /// and keeps the level it leads to as `done` would.
    pub fn feed(&mut self, inputs: &[Fed]) {
        for input in inputs {
            self.step(match *input {
                Fed::Tick(t) => Input::Tick(t),
                Fed::Interrupt(t) => Input::Interrupt(t),
                Fed::Starting(t) => Input::Starting(t),
                Fed::Frame([now, interval, cpu, gpu]) => Input::Frame(Sample { now, interval, cpu, gpu: Some(gpu) }),
                Fed::Cost(ref fed) => {
                    let mut shares = [f64::INFINITY; scale::REACH.len()];
                    for (share, fed) in shares.iter_mut().zip(fed.iter().skip(1)) {
                        *share = *fed;
                    }
                    Input::Cost(fed.first().copied().unwrap_or(0.0), shares)
                }
                Fed::Modes(ref modes) => modes_input(modes),
            });
        }
        self.save();
    }

    /// A frame given at `given`, its work done at `done`, which took the
    /// page `cpu` ms and the GPU `gpu` ms where that is measured.
    pub fn done(&mut self, given: f64, done: f64, cpu: f64, gpu: Option<f64>) {
        if self.fed || self.held {
            return;
        }
        let started = self.last_done.map_or(given, |last| last.max(given));
        let gpu = gpu.unwrap_or(done - started).max(0.0) * self.slow;
        // A GPU told slower than it is would have held the frames up
        // as long.
        let interval = self.last_done.map_or(0.0, |last| done - last);
        let interval = if self.slow != 1.0 { interval.max(gpu) } else { interval };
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
        now >= self.due_at(given)
    }

    /// When a frame is due after one given at `given`, ms (`due`).
    pub fn due_at(&self, given: f64) -> f64 {
        let tick = 1000.0 / self.state.display;
        given + 1000.0 / self.state.level.rate - tick / 2.0
    }

    /// The level to draw at, if it is not what was last applied, at
    /// `now`.
    pub fn changed(&mut self, now: f64) -> Option<Level> {
        let level = self.state.level;
        (self.applied != Some(level)).then(|| {
            self.applied = Some(level);
            self.applied_at = now;
            level
        })
    }

    /// The detail of a level.
    pub fn detail(&self, level: &Level) -> f64 {
        self.base_detail * level.rung().detail
    }

    /// Keeps the level, where it has held and is not what is kept.
    pub fn save(&mut self) {
        if !self.state.settled || self.state.load.is_none() || self.saved == Some(self.state.level) {
            return;
        }
        let level = self.state.level;
        self.saved = Some(level);
        store(&Saved { key: self.key.clone(), scale: level.scale, rung: level.rung, rate: level.rate, reach: level.reach });
    }

    /// What `data-fidelity` says.
    pub fn describe(&self) -> String {
        let s = &self.state;
        let load = s.load.map(|l| serde_json::json!({"cpu": round(l.cpu), "gpu": round(l.gpu), "interval": round(l.interval)}));
        serde_json::json!({
            "scale": s.level.scale,
            "rung": s.level.rung,
            "rung_name": s.level.rung().name,
            "reach": s.level.reach,
            "most_reach": s.bounds.reach,
            "reach_factor": round(s.level.reach()),
            "reach_cost": s.cost.iter().map(|&c| if c.is_finite() { serde_json::json!(round(c)) } else { serde_json::Value::Null }).collect::<Vec<_>>(),
            "rate": s.level.rate,
            "display": s.display,
            "modes": s.modes,
            "wanted": s.wanted(),
            "least": s.bounds.least,
            "most": s.bounds.most,
            "share": round(s.share),
            "why": format!("{:?}", s.why),
            "settled": s.settled,
            "short": s.short,
            "hold": s.hold,
            "load": load,
            "saved": self.saved.map(|l| serde_json::json!({"scale": l.scale, "rung": l.rung, "rate": l.rate, "reach": l.reach})),
            "slow": self.slow,
            "first": {"scale": self.first.0.scale, "rung": self.first.0.rung, "rate": self.first.0.rate, "saved": self.first.1},
        })
        .to_string()
    }
}

impl Fidelity {
    /// The level and what it was judged by, as a line for a log: the
    /// native program writes it at each change (`data-level`).
    pub fn line(&self) -> String {
        let s = &self.state;
        let load = s.load.map_or("not measured".to_string(), |l| format!("cpu {:.1} ms, gpu {:.1} ms, between frames {:.1} ms", l.cpu, l.gpu, l.interval));
        format!(
            "scale {:.4} of {:.4} to {:.4}, detail {}, {:.0} frames/s of {:.0} Hz, {load}, pixels' share {:.2}, {:?}{}",
            s.level.scale,
            s.bounds.least,
            s.bounds.most,
            s.level.rung().name,
            s.level.rate,
            s.display,
            s.share,
            s.why,
            if s.short { ", short of the lowest rate" } else { "" }
        )
    }

    /// What telemetry sends of it.
    pub fn telemetry(&self) -> telemetry::Fidelity {
        let s = &self.state;
        telemetry::Fidelity {
            rung: s.level.rung().name.to_string(),
            reach: s.level.reach(),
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
    (saved.key == key && saved.scale.is_finite() && saved.rate.is_finite()).then_some(Level { scale: saved.scale, rung: saved.rung, rate: saved.rate, reach: saved.reach })
}

#[cfg(target_arch = "wasm32")]
fn store(saved: &Saved) {
    if let (Some(storage), Ok(json)) = (storage(), serde_json::to_string(saved)) {
        let _ = storage.set_item(KEY, &json);
    }
}

/// Where the native program keeps the level, if it told one
/// (`native::keep_level_in`): a flight with no window keeps none.
#[cfg(not(target_arch = "wasm32"))]
pub static KEPT_IN: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

#[cfg(not(target_arch = "wasm32"))]
fn load(key: &str) -> Option<Level> {
    let saved: Saved = serde_json::from_slice(&std::fs::read(KEPT_IN.get()?).ok()?).ok()?;
    (saved.key == key && saved.scale.is_finite() && saved.rate.is_finite()).then_some(Level { scale: saved.scale, rung: saved.rung, rate: saved.rate, reach: saved.reach })
}

/// On a thread of its own: a disk may take longer than a frame has.
#[cfg(not(target_arch = "wasm32"))]
fn store(saved: &Saved) {
    let (Some(path), Ok(json)) = (KEPT_IN.get(), serde_json::to_vec(saved)) else { return };
    std::thread::spawn(move || {
        let part = path.with_extension("part");
        let _ = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&part, json)).and_then(|()| std::fs::rename(&part, path));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rise of the scale that was too much, as the Steam Deck flew it on
    /// 2026-12-25 at 256 s of the record: at 0.75 the GPU took 6.5 ms; the
    /// picture grew to full size; the city came into view 0.6 s later and
    /// the GPU then took 28 ms; the tiles that the larger picture asked for
    /// were on their way for more than 5 s. How long the picture stays too
    /// large, ms, and the frames that are late meanwhile.
    #[test]
    fn a_picture_that_grew_too_large_does_not_wait_for_its_tiles() {
        let size = (1280, 800);
        let mut f = Fidelity::new(0.0, size, 1.0, "a Deck", 1.0, 1.0, false, 1.0, scale::FAVOURED, false);
        f.state.level.scale = 0.75;
        f.display = Some(60.0);
        let (mut now, mut n, mut grown, mut late) = (0.0, 0u32, None, 0);
        while now < 60_000.0 {
            f.tick(now, size, 1.0, "a Deck", true);
            if let Some(level) = f.changed(now) {
                if grown.is_none() && level.scale == 1.0 {
                    grown = Some(now);
                } else if grown.is_some() {
                    break;
                }
            }
            f.incomplete = grown.is_some_and(|at| now - at < 8000.0);
            let city = grown.is_some_and(|at| now - at > 600.0);
            // Each time a little different, as measured times are.
            let gpu = (if city { 28.0 } else { 11.5 }) * (f.state.level.scale as f64).powi(2) + f64::from(n % 7) * 0.01;
            // The next frame starts at the display's next tick after this one is done.
            let interval = (gpu / (1000.0 / 60.0)).ceil() * 1000.0 / 60.0;
            late += u32::from(interval > 25.0);
            f.done(now, now + gpu, 11.0, Some(gpu));
            now += interval;
            n += 1;
        }
        let grown = grown.expect("the scale rises where the GPU has room");
        println!("full size for {:.0} ms, {late} late frames, then {}", now - grown, f.state.level.scale);
        assert!(f.state.level.scale < 1.0);
        assert!(now - grown < 1000.0 && late <= 5, "full size for {:.0} ms, {late} late frames", now - grown);
    }
}
