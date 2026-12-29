//! The simulator driven by a native program (native/): what the page's
//! `animate` and `ezfsFrame`, `ezfsBusy`, `ezfsGpuTimes`,
//! `ezfsCpuLaps` and `ezfsScene` do in a browser, as calls. The
//! program gives it a window or none, its keys and pads, and asks for
//! frames; everything between is the page's own code (`frame`).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod film;
pub use film::Lap;
#[cfg(not(stage))]
mod handover;
#[cfg(not(stage))]
pub use handover::Handover;
#[cfg(not(stage))]
mod hands;
mod lead;
#[cfg(not(stage))]
mod tape;
#[cfg(stage)]
#[path = "../stage/tape.rs"]
mod tape;

use crate::platform::{self, Page, Window};
use crate::{Shared, hud};

pub use crate::audio::FILM_RATE;
pub use crate::platform::connection::online;
pub use crate::recorded::{Asked, Source, hold as hold_recording, set_source as set_recordings};
pub use crate::platform::{Fault, asked, block_on, clock_held, cut, failures, hold_clock, logged, now, record_asked, skip_clock, utc_ms};
/// A gamepad as the program gives it (`Sim::set_pads`): the browser's standard layout.
pub use input::Pad;

/// Keeps the level the fidelity settles at in this file, and starts the
/// next flight on the same adapter and size there (`fidelity`, "Saved").
pub fn keep_level_in(path: std::path::PathBuf) {
    let _ = crate::fidelity::KEPT_IN.set(path);
}

/// Keeps the gamepads' layouts and tunings and the mouse's in this file,
/// and starts the next flight with them (`gamepad`).
pub fn keep_pads_in(path: std::path::PathBuf) {
    let _ = crate::gamepad::KEPT_IN.set(path);
}

/// The first wait after a frame whose surface gave no texture (`Sim::wait`).
pub const REFUSED_WAIT: Duration = Duration::from_millis(4);

/// How often a call that waits for the GPU's oldest frame asks
/// whether it is done (`Sim::wait`).
pub const GPU_POLL: Duration = Duration::from_micros(500);

/// The longest wait between frames while the surface gives no texture.
/// The loop asks again four times a second: a picture returns within this time.
pub const REFUSED_WAIT_MAX: Duration = Duration::from_millis(250);

/// The frames in a row with a lost surface after which the program makes it again (`Sim::surface_lost`).
pub const LOST_FRAMES: u32 = 3;

/// The build, as `perf::Build` has it: Bazel's compilation mode and
/// Rust's opt-level, as //app:app_native was built.
pub const COMPILATION_MODE: &str = env!("EZFS_COMPILATION_MODE");
pub const OPT_LEVEL: &str = env!("EZFS_OPT_LEVEL");

/// wgpu's major version, as the workspace's Cargo.toml asks for it.
pub const WGPU_VERSION: &str = "30";

/// Has files prepared on the frame thread, as the page has them: for a
/// test that counts frames.
pub fn prepare_inline() {
    platform::worker::prepare_inline();
}

/// Loads as much at once as the machine can take: for a program that draws
/// stills and flies nothing. Call it before the first simulator starts.
pub fn load_wide() {
    let files = 24;
    crate::gate::widen(files);
    platform::worker::widen(4, files as usize);
}

/// The shaders that a simulator with this site draws with.
pub fn shaders(site: site::Site) -> Result<render::Shaders, String> {
    platform::set_site(site);
    platform::block_on(crate::assets::shaders())
}

/// How the simulator is set up by the program that drives it.
pub struct Options {
    /// A window's surface, or none: frames drawn into a texture.
    pub target: render::NativeTarget,
    /// How a window's frames are shown.
    pub present: wgpu::PresentMode,
    /// The size drawn at, pixels, where the address does not say
    /// (`pixels=`).
    pub size: (u32, u32),
    /// A pilot flies it: what the renderer chooses by the GPU's own times
    /// is chosen (`start::Start::times_order`). Else every frame of an
    /// address is drawn the same way each time.
    pub live: bool,
    /// The site the files are read from.
    pub site: site::Site,
}

/// A GPU time a frame took, as `ezfsGpuTimes` gives it: its place
/// among the frames kept, ms, and each pass's own, ms.
pub type GpuTime = (u32, f64, Vec<(&'static str, f64)>);

pub struct Sim {
    app: Shared,
    window: Window,
    /// The renderer's numbers of the frames kept whose GPU times are
    /// still to be given, each with its place among the frames kept, and
    /// how many have been kept.
    waiting: BTreeMap<u64, u32>,
    kept: u32,
    /// What `busy` watches.
    watched: Option<Arc<AtomicBool>>,
    /// When the frames drawn as flown were last counted (`fly`).
    called: Option<f64>,
    /// The frames in a row whose surface gave no texture to draw into.
    refused: u32,
    /// Whether the last call of `fly` gave the GPU a frame.
    gave: bool,
    /// When the next frame begins, after one given.
    lead: RefCell<lead::Lead>,
    /// The session record's tape, while recording (`record`).
    recording: Option<Box<tape::Recording>>,
    /// A replay's last recorded frame's time on the clock: the next
    /// frame's time step is from it (`replay_frame`).
    replay_last: Option<f64>,
    /// A replay draws the recorded frames, and only those (`replay_draws`).
    replay_draws: bool,
}

impl Drop for Sim {
    fn drop(&mut self) {
        platform::end();
    }
}

impl Sim {
    /// Starts the simulator as the page with `query` as its address
    /// (`start::parse`, `?` and all) would start, and waits until it is
    /// ready to draw.
    pub fn start(options: Options, query: &str) -> Result<Sim, String> {
        let mut start = crate::start::parse(query)?;
        start.tuning.depth_timed |= options.live && start.times_order();
        platform::set_site(options.site);
        let window: Window = Rc::new(Page::default());
        window.size.set(options.size);
        *window.address.borrow_mut() = query.to_string();
        crate::gamepad::load(&window);
        let unseen = matches!(options.target, render::NativeTarget::Null);
        *window.target.borrow_mut() = Some(options.target);
        window.present.set(Some(options.present));
        let build = crate::BUILD.to_string();
        platform::set_body(&window, "data-build", Some(&build));
        // PulseAudio device discovery and stream startup run their own executor.
        let audio = crate::audio::Audio::new(&window, start.settings.sound, start.volume);
        // In a box: the start's future is large for the stack of a thread.
        let app = platform::block_on(Box::pin(crate::begin(window.clone(), (), start, &build, audio, async { Ok(()) })))?;
        if app.borrow().driven {
            app.borrow_mut().renderer.keep_gpu_frame_times();
        }
        app.borrow_mut().unseen = unseen;
        Ok(Sim { app, window, waiting: BTreeMap::new(), kept: 0, watched: None, called: None, refused: 0, gave: true, lead: Default::default(), recording: None, replay_last: None, replay_draws: false })
    }

    /// Lets through what the GPU and the files have sent back.
    fn tend(&self) {
        platform::run_until_stalled();
        self.app.borrow().renderer.poll(false);
    }

    /// Draws one frame of a page that is `driven`, and says whether its
    /// picture is one to keep: `ezfsFrame`.
    pub fn frame(&mut self) -> bool {
        self.tend();
        let mut app = self.app.borrow_mut();
        let number = app.renderer.frame();
        let keep = crate::frame(&mut app, platform::now());
        if keep && app.renderer.frame() > number {
            self.waiting.insert(number, self.kept);
            self.kept += 1;
        }
        keep
    }

    /// Whether the GPU is still drawing what it had been asked for when
    /// this was first called, or first called after it last said no:
    /// `ezfsBusy`.
    pub fn busy(&mut self) -> bool {
        self.tend();
        let drawn = self.watched.take().unwrap_or_else(|| self.app.borrow().renderer.when_drawn());
        let busy = !drawn.load(Ordering::Acquire);
        self.watched = busy.then_some(drawn);
        busy
    }

    /// The GPU times of the frames kept that have arrived since this was
    /// last called; None where the GPU's time is not measured:
    /// `ezfsGpuTimes`.
    pub fn gpu_times(&mut self) -> Option<Vec<GpuTime>> {
        self.tend();
        let mut app = self.app.borrow_mut();
        if !app.renderer.times_passes() {
            return None;
        }
        let times = app.renderer.take_gpu_frame_times();
        Some(times.into_iter().filter_map(|(number, ms, passes)| Some((self.waiting.remove(&number)?, ms, passes))).collect())
    }

    /// What the last frame drawn took of the simulator's own time, ms,
    /// step by step: `ezfsCpuLaps`.
    pub fn cpu_laps(&self) -> Vec<(&'static str, f64)> {
        self.app.borrow().cpu_laps.clone()
    }

    /// Draws a frame of a flight, as the page does at each of the
    /// display's frames (`animate`); says the frame rate when it is new.
    pub fn fly(&mut self) -> Option<f64> {
        let began = platform::now();
        // A stepped flight does all that is ready: its work does not hang on
        // the clock.
        let stepped = self.app.borrow().stepped.is_some();
        if self.app.borrow().completed && !stepped {
            platform::tend_flight();
            self.app.borrow().renderer.poll(false);
        } else {
            self.tend();
        }
        let now = platform::now();
        let mut borrowed = self.app.borrow_mut();
        let app = &mut *borrowed;
        app.counts_drawn = true;
        crate::frame(app, now);
        // A held clock is the test's: nothing goes on while it moves it.
        if platform::clock_held() {
            app.renderer.submitted();
        }
        if std::env::var_os("EZFS_STREAM_TRACE").is_some() {
            let end = platform::now();
            eprintln!("stream-frame,{began:.3},{:.3},{:.3},{}", now - began, end - now, app.completed);
            for (name, ms) in &app.cpu_laps {
                eprintln!("stream-lap,{began:.3},{name},{ms:.3}");
            }
        }
        self.refused = if app.renderer.surface_gave() { 0 } else { self.refused.saturating_add(1) };
        self.gave = app.rendered;
        if self.gave {
            self.lead.get_mut().given(platform::now(), app.renderer.waited(), app.display.map(|hz| 1000.0 / hz));
        }
        let drawn = std::mem::take(&mut app.finished);
        let (frames, rate) = hud::count_drawn(app.frames, drawn, self.called.map_or(0.0, |last| (now - last) / 1000.0));
        self.called = Some(now);
        app.frames = frames;
        app.counted += u64::from(drawn);
        let rate = rate.filter(|rate| *rate > 0.0);
        if let Some(rate) = rate {
            app.hud.set("fps", &format!("{rate:.0}"));
            app.hud.set("frame-ms", &format!("{:.1}", 1000.0 / rate));
        }
        drop(borrowed);
        self.record_frame(now);
        rate
    }

    /// How many frames the GPU has finished since the start.
    pub fn drawn(&self) -> u64 {
        self.app.borrow().counted
    }

    /// Whether the scene's first complete picture has been drawn: all
    /// of the scene is loaded. The picture settles some frames later.
    pub fn completed(&self) -> bool {
        self.app.borrow().completed
    }

    /// What the last frame's picture still waited for, by name; empty
    /// once all is there and the picture has only to settle.
    pub fn unfinished(&self) -> Vec<&'static str> {
        self.app.borrow().lacks.into_iter().filter(|part| !part.is_empty()).collect()
    }

    /// Whether the start has passed the mark `name`, as `ready`
    /// (`platform::mark`).
    pub fn marked(&self, name: &str) -> bool {
        self.window.marks.borrow().iter().any(|(mark, _)| mark == name)
    }

    /// The bytes each kind of file has fetched since the start, by the
    /// kind's name (`gate::Kind`). The native program sends no telemetry,
    /// so nothing else takes the counts.
    pub fn fetched(&self) -> std::collections::BTreeMap<String, u64> {
        crate::gate::take().into_iter().map(|(kind, counts)| (kind, counts.bytes)).collect()
    }

    /// What the frames of the flight flown have done of the work that is
    /// given out a little at a time (`turn::Tally`).
    pub fn work(&self) -> crate::turn::Tally {
        crate::turn::tally()
    }

    /// The GPU time of each pass of the latest frame whose timestamps
    /// came back, ms, by the pass's name; empty where the GPU's time is
    /// not measured.
    pub fn pass_gpu_ms(&self) -> Vec<(&'static str, f64)> {
        self.app.borrow().pass_gpu_ms.clone()
    }

    /// The page's own time for the last frame drawn, and the GPU's time
    /// of the latest frame timed (None where it is not measured), ms:
    /// what a frame log writes where no fidelity measures the frames.
    pub fn frame_ms(&self) -> (f64, Option<f64>) {
        self.app.borrow().frame_ms
    }

    /// The ground at a place, degrees, as the loaded terrain tiles know
    /// it: the height above mean sea level, m, and the share of water,
    /// 0 to 1. None where no tile or geoid tile is loaded there.
    pub fn ground(&self, lat: f64, lon: f64) -> Option<(f64, f64)> {
        let app = self.app.borrow();
        let cache = app.terrain.borrow();
        let height = cache.tiles.height(lat, lon)?;
        let sea = app.geoid.height_if_there(lat, lon)?;
        Some((height - sea, cache.tiles.water(lat, lon).unwrap_or(0.0)))
    }

    /// Draws every frame, as a window does, with a picture that goes to
    /// no screen (`render::NativeTarget::Null`): for a test of what a
    /// frame does with its surface.
    pub fn draw_every_frame(&mut self) {
        self.app.borrow_mut().unseen = false;
    }

    /// Keeps the frames given on the GPU, done or not, while `held`: a
    /// GPU behind the display, for a test of the loop (`wait`).
    pub fn hold_frames(&mut self, held: bool) {
        self.app.borrow_mut().frames_held = held;
    }

    /// Tells the display's rate, Hz: the monitor's, as the window has
    /// it. The fidelity's ticks are then the display's, and a call that
    /// gives no frame waits for the next (`wait`).
    pub fn set_display(&mut self, hz: f64) {
        if let Some(tape) = self.tape() {
            tape.encoder().display(hz);
        }
        self.app.borrow_mut().display = Some(hz);
    }

    /// Tells the display rates the program can set, Hz: none where it
    /// cannot (`render::scale::Input::Modes`). The fidelity may then ask
    /// for one of them (`render::scale::State::wanted`).
    pub fn set_modes(&mut self, modes: &[f64]) {
        if let Some(tape) = self.tape() {
            tape.encoder().modes(modes);
        }
        self.app.borrow_mut().modes = modes.to_vec();
    }

    /// Steps the fidelity with inputs a test chose, as JSON
    /// (`fidelity=fed`, `fidelity::Fed`): what `data-fidelity` then says,
    /// or None where the flight has no fidelity or the inputs are not
    /// inputs. The browser's is `window.ezfsFidelityFeed`.
    pub fn feed_fidelity(&mut self, json: &str) -> Option<String> {
        let inputs: Vec<crate::fidelity::Fed> = serde_json::from_str(json).ok()?;
        let mut app = self.app.borrow_mut();
        let fidelity = app.fidelity.as_mut()?;
        fidelity.feed(&inputs);
        Some(fidelity.describe())
    }

    /// The display's rate as the fidelity's controller has it, Hz; None
    /// where the flight has no fidelity.
    pub fn display(&self) -> Option<f64> {
        self.app.borrow().fidelity.as_ref().map(|f| f.state.display)
    }

    /// The fidelity's level and what it was chosen from, as the log
    /// says it (`fidelity::Fidelity::line`).
    pub fn level(&self) -> Option<String> {
        self.app.borrow().fidelity.as_ref().map(|f| f.line())
    }

    /// How long the program waits before it asks for the next frame
    /// (`fly`). A frame given waits for no more than the next has to spare
    /// (`lead::Lead`): the display's presentation paces the loop. A call
    /// that gave none waits for what held its frame back, as a page waits
    /// for the browser's next call: a loop that calls again at once makes
    /// hundreds of calls a second, each a whole frame's work but the picture.
    ///
    /// 1. The GPU still at the last two frames: the call blocks until
    ///    the oldest is done, for one tick of the display's at most, in
    ///    real time, and then asks for no more than after a frame given.
    /// 2. Anything else, with the display's rate known (`set_display`):
    ///    the wait ends on the display's first refresh at which the
    ///    next frame is due (`fidelity::Fidelity::due_at`). The
    ///    refreshes are a tick apart, in step with the last that the
    ///    surface waited for (`render::Renderer::refreshed`); with no
    ///    such wait, in step with the clock.
    ///
    /// A wait to a tick of the clock out of step with the display's
    /// refreshes lost about one frame in two at 60 Hz on a Steam Deck.
    ///
    /// A surface that gives no texture (minimised, hidden, lost) returns
    /// at once, so the loop waits: `REFUSED_WAIT`, doubled at each
    /// refusal, to `REFUSED_WAIT_MAX`. The flight goes on meanwhile, at
    /// the clock's pace.
    pub fn wait(&self) -> Duration {
        let ms = |ms: f64| Duration::from_secs_f64(ms.max(0.0) / 1000.0);
        let begin = || ms(self.lead.borrow_mut().ask());
        self.lead.borrow_mut().skip();
        match self.refused {
            0 if self.gave => begin(),
            0 => {
                let app = self.app.borrow();
                let Some(hz) = app.display else { return Duration::ZERO };
                let (tick, now) = (1000.0 / hz, platform::now());
                if !hud::draw_now(app.drawing.len(), app.still, now - app.given) {
                    let until = std::time::Instant::now() + ms(tick);
                    while (app.frames_held || app.drawing.first().is_some_and(|frame| frame.done().is_none())) && std::time::Instant::now() < until {
                        app.renderer.poll(false);
                        std::thread::sleep(GPU_POLL);
                    }
                    return begin();
                }
                let due = app.fidelity.as_ref().filter(|f| !f.due(now, app.given)).map_or(now, |f| f.due_at(app.given));
                let phase = app.renderer.refreshed().unwrap_or(0.0);
                // The first refresh at or after `due`; with nothing due
                // later, the first after `now`.
                let refresh = match due > now {
                    true => phase + ((due - phase) / tick).ceil() * tick,
                    false => phase + (((now - phase) / tick).floor() + 1.0) * tick,
                };
                ms(refresh - now)
            }
            n => (REFUSED_WAIT * 2u32.saturating_pow(n.min(16) - 1)).min(REFUSED_WAIT_MAX),
        }
    }

    /// The months that the land's colour on the GPU is blended for, and
    /// the share of the way between them (`land::Land::blended`).
    pub fn land_blended(&self) -> Option<(usize, usize, f32)> {
        self.app.borrow().land.borrow().blended()
    }

    /// The traffic's rows the renderer sent with its last frame: the
    /// odometers that place every vehicle, and the hour's share.
    pub fn traffic_sent(&self) -> [u32; 36] {
        self.app.borrow().renderer.traffic_sent()
    }

    /// What the surface said at the last frame: `success`, `timeout`,
    /// `occluded`, `outdated`, `lost`, `offscreen`...
    pub fn surface_said(&self) -> &'static str {
        self.app.borrow().renderer.surface_said()
    }

    /// Whether the last call of `fly` gave the GPU a frame.
    pub fn gave(&self) -> bool {
        self.gave
    }

    /// Whether the surface has been lost for `LOST_FRAMES` frames in a
    /// row: the program then makes it again (`render::Renderer::replace_surface`).
    pub fn surface_lost(&self) -> bool {
        self.refused >= LOST_FRAMES && self.surface_said() == "lost"
    }

    /// Sets another scene in the simulator that is running, as
    /// `ezfsScene` does: the query as an address's.
    pub fn set_scene(&mut self, query: &str) -> Result<(), String> {
        if let Some(tape) = self.tape() {
            tape.encoder().scene(query);
        }
        platform::block_on(crate::rescene(&self.app, query))
    }

    /// An attribute the page's `<body>` would have: `data-settled`,
    /// `data-stats` and the rest.
    pub fn body(&self, name: &str) -> Option<String> {
        platform::body(&self.window, name)
    }

    /// The address the page would have now: the query it started with,
    /// with the session's settings as the menu has changed them.
    pub fn address(&self) -> String {
        self.window.address.borrow().clone()
    }

    /// The links the pilot has followed since the last call, for the
    /// program to open.
    pub fn take_links(&mut self) -> Vec<String> {
        std::mem::take(&mut *self.window.links.borrow_mut())
    }

    /// Whether the pilot has chosen Exit, which the program obeys.
    pub fn ended(&self) -> bool {
        self.window.ended.get()
    }

    /// Sets an attribute of the page's `<body>`, as a test of the page
    /// does: `data-steps`, the steps a `stepped` flight is to take.
    pub fn set_body(&mut self, name: &str, value: &str) {
        platform::set_body(&self.window, name, Some(value));
    }

    /// The text of a panel or readout the page would show, by its id.
    pub fn text(&self, id: &str) -> Option<String> {
        self.window.texts.borrow().get(id).cloned()
    }

    /// Exposure that will be used to draw the next frame, EV at ISO 100.
    pub fn exposure_ev100(&self) -> f32 {
        self.app.borrow().exposure.ev100
    }

    /// Whether that exposure is one the meter asked for, of a frame of this
    /// picture; else it is the start's, for daylight.
    pub fn exposure_metered(&self) -> bool {
        self.app.borrow().exposure.metered
    }

    /// Whether the requested held exposure has taken effect.
    pub fn exposure_held(&self) -> bool {
        self.app.borrow().exposure_held
    }

    /// Lets a `stepped` simulator take `n` more steps, one a frame: as a
    /// test page's `data-steps`.
    pub fn steps(&mut self, n: u32) {
        platform::set_body(&self.window, "data-steps", Some(&n.to_string()));
    }

    /// A layout the pilot set up for the pad `id` in a run before, as it
    /// is kept: `input::Layout` as JSON; or a tuning, as `gamepad` names
    /// them.
    pub fn set_layout(&mut self, id: &str, layout: &str) {
        if let Some(tape) = self.tape() {
            tape.encoder().layout(id, layout);
        }
        self.window.layouts.borrow_mut().insert(id.to_string(), layout.to_string());
        if id == "mouse"
            && let Some(tuning) = crate::gamepad::saved_mouse(&self.window)
        {
            self.app.borrow_mut().mouse.tuning = tuning;
        }
    }

    /// The layout kept for the pad `id`, as `set_layout` takes it.
    pub fn layout(&self, id: &str) -> Option<String> {
        self.window.layouts.borrow().get(id).cloned()
    }

    /// The window's size, pixels.
    pub fn resize(&mut self, width: u32, height: u32) {
        if let Some(tape) = self.tape() {
            tape.encoder().resize(width, height);
        }
        self.window.size.set((width, height));
    }

    /// The steady lights of the last frame, and what they keep from the
    /// frames before it.
    pub fn lamps_kept(&self) -> crate::lights::KeptLights {
        self.app.borrow().lights.borrow().kept()
    }

    /// Where the lights near enough are drawn, ECEF, in the order they
    /// are drawn in.
    pub fn lamps_drawn(&self) -> Vec<glam::DVec3> {
        self.app.borrow().lights.borrow().at()
    }

    /// The aircraft's own lights, as `scene::view` gives them to the
    /// renderer for the flight as it is now.
    pub fn own_lamps(&self) -> Vec<render::Lamp> {
        let app = self.app.borrow();
        let cache = app.terrain.borrow();
        crate::with_earth_for_now(&app.geoid, &cache.tiles, crate::air(&app.flight), |earth| {
            crate::scene::view(&app.visual, &app.aircraft, earth, &app.site, &app.flight, app.sun_illuminance, 0.0, app.renderer.picture_size()).lamps
        })
    }

    pub fn renderer(&self) -> std::cell::Ref<'_, render::Renderer> {
        std::cell::Ref::map(self.app.borrow(), |app| &*app.renderer)
    }

    /// The file of a landmark's finest level, by its number in the list
    /// (`landmarks::key`, above the level's eight bits).
    pub fn landmark_path(&self, n: usize) -> Option<String> {
        self.app.borrow().landmarks.borrow().index.landmarks.get(n).map(|entry| entry.levels[0].path.clone())
    }

    /// Whether a landmark, by its number in the list, casts into a
    /// cascade at all (`landmarks::Landmarks::casts_in`).
    pub fn landmark_casts_in(&self, n: usize, k: usize) -> bool {
        let app = self.app.borrow();
        let texel = 2.0 * render::shadow::CASCADE_REACH[k] / app.renderer.tuning().cascade_size as f64;
        let landmarks = app.landmarks.borrow();
        landmarks.casts_in(n, k, texel)
    }

    /// Whether the tile of renderer key `coarse` stands in for the tile
    /// of key `fine` in a shadow map (`bridges::ancestor`).
    pub fn tile_ancestor(coarse: u64, fine: u64) -> bool {
        crate::bridges::ancestor(coarse, fine)
    }

    /// Whether renderer key `key` is the far casters of a held tile of
    /// buildings that has some (`buildings::far_key`).
    pub fn far_casters(&self, key: u64) -> bool {
        key >> 62 == 0b11 && self.app.borrow().buildings.borrow().has_far(crate::bridges::tile_of(key))
    }

    /// The cascades the decks cast into (`bridges::DECK_CASCADES`).
    pub const DECK_CASCADES: usize = crate::bridges::DECK_CASCADES;

    pub fn renderer_mut(&self) -> std::cell::RefMut<'_, render::Renderer> {
        std::cell::RefMut::map(self.app.borrow_mut(), |app| &mut *app.renderer)
    }
}

/// Replay a recorded list of landmark requests with the real loader and mesh
/// preparation, without a GPU or wall-clock flight state. Results retain only
/// counts, not meshes; outstanding preparation is bounded by the fetch gate.
/// Returns (elapsed ms, longest executor turn ms, geometry counts in input order).
pub fn profile_stream(site: site::Site, paths: &[String]) -> Result<(f64, f64, Vec<(usize, usize, usize)>), String> {
    platform::set_site(site);
    let results = Rc::new(std::cell::RefCell::new(vec![None; paths.len()]));
    for (n, path) in paths.iter().cloned().enumerate() {
        let results = results.clone();
        platform::spawn(async move {
            let result = crate::assets::load_decoded(&path, |bytes| {
                Ok(crate::landmarks::prepared(&bytes, None, false, 0.0)?.counts())
            }).await;
            results.borrow_mut()[n] = Some(result);
        });
    }
    let start = std::time::Instant::now();
    let mut longest = 0.0f64;
    while results.borrow().iter().any(Option::is_none) {
        let turn = std::time::Instant::now();
        platform::run_until_stalled();
        longest = longest.max(turn.elapsed().as_secs_f64() * 1000.0);
        if results.borrow().iter().any(Option::is_none) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    let counts = results.borrow_mut().iter_mut().map(|result| result.take().unwrap()).collect::<Result<Vec<_>, _>>()?;
    Ok((start.elapsed().as_secs_f64() * 1000.0, longest, counts))
}
