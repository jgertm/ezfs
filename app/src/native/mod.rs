//! The simulator driven by a native program (native/): what the page's
//! `animate` and `ezfsFrame`, `ezfsBusy`, `ezfsGpuTimes`,
//! `ezfsCpuLaps` and `ezfsScene` do in a browser, as calls. The
//! program gives it a window or none, its keys and pads, and asks for
//! frames; everything between is the page's own code (`frame`).

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod tape;

use crate::platform::{self, Page, Window};
use crate::{Shared, hud};

pub use crate::platform::{asked, block_on, hold_clock, now, record_asked, skip_clock, utc_ms};
/// A gamepad as the program gives it (`Sim::set_pads`): the browser's standard layout.
pub use input::Pad;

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

/// How the simulator is set up by the program that drives it.
pub struct Options {
    /// A window's surface, or none: frames drawn into a texture.
    pub target: render::NativeTarget,
    /// How a window's frames are shown.
    pub present: wgpu::PresentMode,
    /// The size drawn at, pixels, where the address does not say
    /// (`pixels=`).
    pub size: (u32, u32),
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
        let start = crate::start::parse(query)?;
        platform::set_site(options.site);
        let window: Window = Rc::new(Page::default());
        window.size.set(options.size);
        *window.address.borrow_mut() = query.to_string();
        let unseen = matches!(options.target, render::NativeTarget::Null);
        *window.target.borrow_mut() = Some(options.target);
        window.present.set(Some(options.present));
        let build = crate::BUILD.to_string();
        platform::set_body(&window, "data-build", Some(&build));
        // PulseAudio device discovery and stream startup run their own executor.
        let audio = crate::audio::Audio::new(&window, start.settings.sound, start.volume);
        let app = platform::block_on(crate::begin(window.clone(), (), start, &build, audio, async { Ok(()) }))?;
        if app.borrow().driven {
            app.borrow_mut().renderer.keep_gpu_frame_times();
        }
        app.borrow_mut().unseen = unseen;
        Ok(Sim { app, window, waiting: BTreeMap::new(), kept: 0, watched: None, called: None, refused: 0, gave: true, recording: None, replay_last: None, replay_draws: false })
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
        if self.app.borrow().completed {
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
        if std::env::var_os("EZFS_STREAM_TRACE").is_some() {
            let end = platform::now();
            eprintln!("stream-frame,{began:.3},{:.3},{:.3},{}", now - began, end - now, app.completed);
            for (name, ms) in &app.cpu_laps {
                eprintln!("stream-lap,{began:.3},{name},{ms:.3}");
            }
        }
        self.refused = if app.renderer.surface_gave() { 0 } else { self.refused.saturating_add(1) };
        self.gave = app.rendered;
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
    /// for one of them (`wanted_display`).
    pub fn set_modes(&mut self, modes: &[f64]) {
        if let Some(tape) = self.tape() {
            tape.encoder().modes(modes);
        }
        self.app.borrow_mut().modes = modes.to_vec();
    }

    /// The display rate the fidelity's level asks for, Hz; None where the
    /// flight has no fidelity. The program sets the display to it where
    /// it can and it is not the display's rate.
    pub fn wanted_display(&self) -> Option<f64> {
        self.app.borrow().fidelity.as_ref().map(|f| f.wanted())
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
    /// (`fly`). A frame given waits for nothing: the display's
    /// presentation paces the loop. A call that gave none waits for
    /// what held its frame back, as a page waits for the browser's next
    /// call: a loop that calls again at once makes hundreds of calls a
    /// second, each a whole frame's work but the picture.
    ///
    /// 1. The GPU still at the last two frames: the call blocks until
    ///    the oldest is done, for one tick of the display's at most, in
    ///    real time, and asks for no wait. The next frame then starts
    ///    at once, in time for the next refresh.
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
        match self.refused {
            0 if self.gave => Duration::ZERO,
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
                    return Duration::ZERO;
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

    /// Whether the requested held exposure has taken effect.
    pub fn exposure_held(&self) -> bool {
        self.app.borrow().exposure_held
    }

    /// A key pressed, by its `KeyboardEvent.code` and `.key`: as the
    /// page takes it, including the shared pause UI.
    pub fn key_down(&mut self, code: &str, key: &str, repeat: bool) {
        if let Some(tape) = self.tape() {
            tape.encoder().key_down(code, key, repeat);
        }
        let app = &mut *self.app.borrow_mut();
        // The first Escape lets go of the mouse (`mouse_flies`).
        if crate::mouse::key(app, code, platform::now()).is_some() { return; }
        if crate::pause::key(app, code, key, repeat) { return; }
        if crate::during_setup(app, code) {
            return;
        }
        if !repeat {
            if let Some(command) = input::key_command(code, key) {
                crate::obey(app, command);
            }
        }
        app.keys.insert(code.to_string());
    }

    pub fn pointer(&mut self, x: f32, y: f32) -> bool {
        if let Some(tape) = self.tape() {
            tape.encoder().pointer(x, y);
        }
        crate::pause::pointer(&mut self.app.borrow_mut(), x, y)
    }

    /// The mouse as a yoke (`app/src/mouse.rs`), as in the page: a click
    /// on the picture with no menu open should grab the pointer, and the
    /// grab is then `mouse_captured`. The window lets go of the pointer
    /// when `mouse_flies` turns false: Escape, or a menu opening.
    pub fn mouse_may_capture(&self) -> bool {
        self.app.borrow().pause.is_none()
    }

    pub fn mouse_captured(&mut self) {
        if let Some(tape) = self.tape() {
            tape.encoder().mouse_captured();
        }
        crate::mouse::captured(&mut self.app.borrow_mut(), platform::now());
    }

    pub fn mouse_flies(&self) -> bool {
        self.app.borrow().mouse.state.captured
    }

    /// The grab is gone: the window lost focus, or let go.
    pub fn mouse_lost(&mut self) {
        if let Some(tape) = self.tape() {
            tape.encoder().mouse_lost();
        }
        crate::mouse::lost(&mut self.app.borrow_mut(), platform::now());
    }

    /// Raw movement, the device's counts, right and down positive.
    pub fn mouse_moved(&mut self, dx: f64, dy: f64) {
        if let Some(tape) = self.tape() {
            tape.encoder().mouse_moved(dx, dy);
        }
        let app = &mut *self.app.borrow_mut();
        let shift = app.keys.contains("ShiftLeft") || app.keys.contains("ShiftRight");
        crate::mouse::moved(app, dx, dy, shift, platform::now());
    }

    /// A button by `MouseEvent.button`'s numbers: 0 left, 2 right.
    pub fn mouse_button(&mut self, button: i16, down: bool) {
        if let Some(tape) = self.tape() {
            tape.encoder().mouse_button(button, down);
        }
        crate::mouse::button(&mut self.app.borrow_mut(), button, down, platform::now());
    }

    /// The wheel, as `WheelEvent.deltaY` (down the page positive) and its
    /// `deltaMode`: 0 pixels, 1 lines.
    pub fn mouse_wheel(&mut self, delta: f64, mode: u32) {
        if let Some(tape) = self.tape() {
            tape.encoder().mouse_wheel(delta, mode);
        }
        let app = &mut *self.app.borrow_mut();
        let shift = app.keys.contains("ShiftLeft") || app.keys.contains("ShiftRight");
        crate::mouse::wheel(app, delta, mode, shift, platform::now());
    }

    pub fn key_up(&mut self, code: &str) {
        if let Some(tape) = self.tape() {
            tape.encoder().key_up(code);
        }
        self.app.borrow_mut().keys.remove(code);
    }

    /// The window lost the keyboard: no key is held.
    pub fn keys_lost(&mut self) {
        if let Some(tape) = self.tape() {
            tape.encoder().keys_lost();
        }
        self.app.borrow_mut().keys.clear();
    }

    /// The gamepads as they are now, in the browser's standard layout.
    pub fn set_pads(&mut self, pads: Vec<input::Pad>) {
        self.record_pads(&pads);
        *self.window.pads.borrow_mut() = pads;
    }

    /// Lets a `stepped` simulator take `n` more steps, one a frame: as a
    /// test page's `data-steps`.
    pub fn steps(&mut self, n: u32) {
        platform::set_body(&self.window, "data-steps", Some(&n.to_string()));
    }

    /// A layout the pilot set up for the pad `id` in a run before, as it
    /// is kept: `input::Layout` as JSON.
    pub fn set_layout(&mut self, id: &str, layout: &str) {
        if let Some(tape) = self.tape() {
            tape.encoder().layout(id, layout);
        }
        self.window.layouts.borrow_mut().insert(id.to_string(), layout.to_string());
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

    /// The touch controls laid out as a page `css` pixels in size has
    /// them, so the menus make room for them; `None` hides them. The
    /// window's pixels over `css` are the page's device pixel ratio.
    pub fn show_touch(&mut self, css: Option<(f64, f64)>) {
        self.app.borrow_mut().touch.viewport = css;
    }

    /// A finger down at (`x`, `y`), window pixels, where the touch
    /// controls' page would pass it on: to the pause menu (a tap where
    /// it lifts, or a drag), or a row of the Aircraft Actions list,
    /// tapped. Whether either took it.
    pub fn touch_down(&mut self, id: i32, x: f32, y: f32) -> bool {
        let app = &mut *self.app.borrow_mut();
        crate::pause::touch_down(app, id, x, y) || crate::pause::actions_tap(app, x, y)
    }

    /// The finger moved: a drag of the menu's rows.
    pub fn touch_move(&mut self, id: i32, x: f32, y: f32) -> bool {
        crate::pause::touch_move(&mut self.app.borrow_mut(), id, x, y)
    }

    /// The finger lifted: a tap on the menu where it went down, if it
    /// did not drag.
    pub fn touch_up(&mut self, id: i32) -> bool {
        crate::pause::touch_up(&mut self.app.borrow_mut(), id)
    }

    /// Where the menu's rows, the instruments' strip and the list are
    /// drawn with the touch controls, and what the strip shows, CSS
    /// pixels: the page's `data-touch` `drawn`.
    pub fn touch_drawn(&self) -> serde_json::Value {
        let app = self.app.borrow();
        let css = app.touch.viewport.map_or(0.0, |(w, _)| w);
        crate::pause::drawn(&app, css)
    }

    /// The map alone as the pause menu draws it, with its rectangle,
    /// pixels: none where the menu draws no map.
    pub fn map_frame(&self) -> Option<([f32; 4], render::ui::Frame)> {
        let app = self.app.borrow();
        let p = app.pause.as_ref()?;
        let rect = crate::pause::map_place(&app, p)?;
        let mut frame = render::ui::Frame::new(app.renderer.size(), true);
        crate::map::draw(&app, &mut frame, rect, crate::pause::text_size(&app));
        Some((rect, frame))
    }

    /// The menus and the map as the frame draws them over the picture:
    /// for a test to read or to make a picture of.
    pub fn menu_frame(&self) -> render::ui::Frame {
        let app = self.app.borrow();
        let mut frame = render::ui::Frame::new(app.renderer.size(), app.pause.is_some());
        frame.text_size = crate::pause::text_size(&app);
        crate::pause::draw(&app, &mut frame);
        frame
    }

    /// Where the pause menu draws its map, renderer pixels, and what it
    /// shows: `map::shown`.
    pub fn map(&self) -> serde_json::Value {
        crate::map::shown(&self.app.borrow())
    }

    /// The steady lights of the last frame: how many, how many were
    /// kept from an earlier frame, and how many of those would send
    /// something else now (`lights::Lights::kept`).
    pub fn lamps_kept(&self) -> (usize, usize, usize) {
        self.app.borrow().lights.borrow().kept()
    }

    pub fn renderer(&self) -> std::cell::Ref<'_, render::Renderer> {
        std::cell::Ref::map(self.app.borrow(), |app| &app.renderer)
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
        std::cell::RefMut::map(self.app.borrow_mut(), |app| &mut app.renderer)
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
                let mesh = crate::landmarks::mesh(&landmark::mesh::PlacedLevel::decode(&bytes)?)?;
                Ok((mesh.vertices.len(), mesh.indices.len(), mesh.placements.len()))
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
