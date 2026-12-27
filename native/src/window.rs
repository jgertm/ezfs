//! The winit window supports flight and performance tests. Use `--windowed` or `--size` for a window instead of full screen.
//! Physical keys use the browser codes from W3C UI Events, “code” values.
//!
//! A flight draws a frame, then asks for the next at once: the display's presentation (`fifo`) paces the loop.
//! A surface that gives no texture does not pace it. The loop then waits as `Sim::wait` says, and yields the core.
//! A surface that stays lost is made again. The flight continues while the window is hidden or has no focus.
//! Steam's overlay draws over the game in Gaming Mode, and the overlay expects the game to keep drawing.
//! The program writes its events to the log (`log`). A watchdog reports a frame thread that stops (`watchdog`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use app::native::{Options, Sim};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, PhysicalKey};
#[cfg(test)]
use winit::keyboard::NamedKey;
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::bench::{self, Bench, Step};
use crate::live::Live;
use crate::replay::Replayer;
use crate::pads::Pads;
use crate::scenes::Scene;
use crate::Cli;

enum Mode {
    Fly { query: String, pads: Pads, live: Option<Box<Live>> },
    Bench { scenes: Vec<Scene>, out: PathBuf, bench: Option<Bench> },
    /// A session record replayed at its own pace (`replay`): the
    /// recorded frame times, from the real time of its first frame.
    Replay { replayer: Box<Replayer>, paced: Option<(Instant, f64)> },
}

struct Program {
    cli: Cli,
    root: PathBuf,
    mode: Mode,
    window: Option<Arc<Window>>,
    sim: Option<Sim>,
    /// What stopped the program, if something did.
    failed: Option<String>,
    /// When the title last changed.
    titled: Instant,
    cursor: (f32, f32),
    /// The pointer is grabbed: the mouse flies (`Sim::mouse_flies`).
    grabbed: bool,
    /// When the next frame is asked for, after a frame with no picture (`Sim::wait`).
    next: Option<Instant>,
    /// What the surface last said, for the log, and the frames since the log's last report (`Tally`).
    said: &'static str,
    tally: Tally,
    /// The files that could not be read since the start.
    unread: u32,
    /// The fidelity's level as last written to the log (`data-level`).
    level: Option<String>,
    /// `--frame-log`'s file, the frames finished when it was last
    /// written, and the fidelity as last read.
    frame_log: Option<FrameLog>,
    /// The display's rate as last told to the simulator, Hz (`tell_display`).
    display: Option<f64>,
    /// Gamescope's X server, which says the panel's rate (`gamescope`).
    #[cfg(target_os = "linux")]
    gamescope: Option<crate::gamescope::Gamescope>,
    /// When the program started, for `Cli::stop_after`.
    titled_from: Instant,
    /// The session record, while flying (`record`), and its session.
    recorder: Option<crate::record::Recorder>,
    session: String,
    /// Where another program may ask this one to hand its flight over
    /// (`swap`), and the flight that this one took over, until it is its own.
    old: Option<swap::Old>,
    arrived: Option<swap::Arrived>,
    /// The flight went on in another program: this one ends unseen.
    gone: bool,
}

/// One line for each frame finished: when, the interval, and the
/// fidelity (`Cli::frame_log`).
struct FrameLog {
    out: std::io::BufWriter<std::fs::File>,
    first: Option<Instant>,
    last: Option<Instant>,
    drawn: u64,
    read: Option<Instant>,
    fidelity: String,
    /// Whether the page has no fidelity: the address holds the level
    /// (`scale=`, `detail=`, `reach=`). Each line then gives that
    /// frame's own CPU and GPU times (`Sim::frame_ms`).
    held: bool,
    /// Where the aircraft was as last read: latitude and longitude,
    /// degrees, height over the ground, ft, and heading, degrees.
    place: String,
}

impl FrameLog {
    fn open(path: &std::path::Path) -> Result<FrameLog, String> {
        use std::io::Write;
        let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut out = std::io::BufWriter::new(file);
        writeln!(out, "seconds,interval_ms,frames,reach,rung,scale,rate,cpu_ms,gpu_ms,why,lat,lon,height_ft,heading,passes").map_err(|e| e.to_string())?;
        Ok(FrameLog { out, first: None, last: None, drawn: 0, read: None, fidelity: ",,,,,,".into(), held: false, place: ",,,".into() })
    }

    fn frame(&mut self, sim: &Sim, now: Instant) {
        use std::io::Write;
        let drawn = sim.drawn();
        if drawn == self.drawn {
            return;
        }
        if self.read.is_none_or(|read| now - read >= Duration::from_secs(1)) {
            self.read = Some(now);
            let said = sim.body("data-fidelity");
            self.held = said.is_none();
            let f: serde_json::Value = said.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
            let n = |v: &serde_json::Value| v.as_f64().map_or(String::new(), |x| format!("{x}"));
            self.fidelity = format!("{},{},{},{},{},{},{}", n(&f["reach"]), n(&f["rung"]), n(&f["scale"]), n(&f["rate"]), n(&f["load"]["cpu"]), n(&f["load"]["gpu"]), f["why"].as_str().unwrap_or("").replace(',', ";"));
            let p: serde_json::Value = sim.body("data-flight").and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
            self.place = format!("{},{},{},{}", n(&p["lat"]), n(&p["lon"]), n(&p["height"]), n(&p["heading"]));
        }
        // Each pass's GPU time in the latest frame timed: name:ms, by semicolons.
        if self.held {
            let (cpu, gpu) = sim.frame_ms();
            self.fidelity = format!(",,,,{cpu:.3},{},", gpu.map_or(String::new(), |g| format!("{g:.3}")));
        }
        let passes = sim.pass_gpu_ms().iter().map(|(name, ms)| format!("{name}:{ms:.3}")).collect::<Vec<_>>().join(";");
        let first = *self.first.get_or_insert(now);
        let interval = self.last.map_or(0.0, |last| (now - last).as_secs_f64() * 1000.0);
        let _ = writeln!(self.out, "{:.4},{interval:.2},{},{},{},{passes}", (now - first).as_secs_f64(), drawn - self.drawn, self.fidelity, self.place);
        self.last = Some(now);
        self.drawn = drawn;
    }
}

/// The frames of a flight since the last report to the log: how many, how many had no picture, and the longest.
#[derive(Default)]
struct Tally {
    since: Option<Instant>,
    frames: u32,
    refused: u32,
    longest: Duration,
    last: Option<Instant>,
    /// Changes of what the surface said since the report; more than `CHANGES` are counted, not written.
    changes: u32,
    /// Changes of the fidelity's level since the report; more than `LEVELS` are counted, not written.
    levels: u32,
}

/// The time between the log's reports of the frames.
const REPORT: Duration = Duration::from_secs(300);

/// The changes of the surface written to the log between two reports.
const CHANGES: u32 = 20;

/// The files that could not be read written to the log in one run; the reports count them all.
const UNREAD: u32 = 40;

/// The changes of the fidelity's level written to the log between two reports.
const LEVELS: u32 = 60;
/// The display's rate where the monitor says none, Hz, and the slowest a monitor is believed to have.
const ASSUMED: f64 = 60.0;
const SLOWEST: f64 = 20.0;

impl Tally {
    /// Counts a frame at `now`; returns a report when one is due.
    fn frame(&mut self, now: Instant, picture: bool) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        if let Some(last) = self.last {
            self.longest = self.longest.max(now - last);
        }
        self.last = Some(now);
        self.frames += 1;
        self.refused += u32::from(!picture);
        if now - since < REPORT {
            return None;
        }
        let seconds = (now - since).as_secs_f64();
        let report = format!(
            "frames: {} in {seconds:.0} s ({:.1}/s), {} with no picture, longest {:.0} ms, {} surface changes, {} level changes",
            self.frames,
            f64::from(self.frames) / seconds,
            self.refused,
            self.longest.as_secs_f64() * 1000.0,
            self.changes,
            self.levels
        );
        *self = Tally { since: Some(now), last: Some(now), ..Tally::default() };
        Some(report)
    }
}


/// A key's code as the page's `KeyboardEvent.code` has it, and its
/// `.key` (the character it types, or its name).
fn codes(physical: &PhysicalKey, logical: &Key) -> Option<(String, String)> {
    let PhysicalKey::Code(code) = physical else { return None };
    let key = match logical {
        Key::Character(text) => text.to_string(),
        Key::Named(named) => format!("{named:?}"),
        _ => String::new(),
    };
    Some((format!("{code:?}"), key))
}

/// The window's icon: the logo, drawn by the build (//brand:window_icon).
fn icon() -> Option<winit::window::Icon> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!(env!("EZFS_WINDOW_ICON"))));
    let mut reader = decoder.read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut rgba).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    rgba.truncate(info.buffer_size());
    winit::window::Icon::from_rgba(rgba, info.width, info.height).ok()
}

/// The window's size, pixels, at least one each way.
fn inner(window: &Window) -> (u32, u32) {
    let size = window.inner_size();
    (size.width.max(1), size.height.max(1))
}

impl Program {
    fn present(&self) -> wgpu::PresentMode {
        match (self.cli.present_mode, &self.mode) {
            (Some(present), _) => present.mode(),
            // As fast as frames come: Immediate, or Mailbox, or Fifo
            // where neither is had.
            (None, Mode::Bench { .. }) => wgpu::PresentMode::AutoNoVsync,
            (None, Mode::Fly { .. } | Mode::Replay { .. }) => wgpu::PresentMode::AutoVsync,
        }
    }

    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let mut attributes = Window::default_attributes().with_title("EZFS").with_window_icon(icon());
        // The class X11 and Wayland know it by: the menu entry the Deck's
        // installer writes, ezfs.desktop, names it (StartupWMClass).
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            attributes = WindowAttributesExtX11::with_name(attributes, "ezfs", "ezfs");
            attributes = WindowAttributesExtWayland::with_name(attributes, "ezfs", "ezfs");
        }
        // A size asked for is a window of that size, in pixels; with
        // none, the whole screen unless a window is asked for.
        match (self.cli.size, self.cli.windowed) {
            (Some((width, height)), _) => attributes = attributes.with_inner_size(PhysicalSize::new(width, height)).with_resizable(false),
            (None, false) => {
                attributes = attributes.with_fullscreen(Some(Fullscreen::Borderless(None)));
                // The size that the full screen had: no change of it follows.
                if let Some(arrived) = &self.arrived {
                    let (width, height) = arrived.about().size;
                    attributes = attributes.with_inner_size(PhysicalSize::new(width, height));
                }
            }
            (None, true) => {}
        }
        let window = Arc::new(event_loop.create_window(attributes).map_err(|e| format!("a window: {e}"))?);
        let size = self.cli.size.unwrap_or_else(|| inner(&window));
        let query = match &self.mode {
            Mode::Fly { query, .. } => query.clone(),
            Mode::Bench { scenes, .. } => Bench::first_query(scenes, size),
            Mode::Replay { replayer, .. } => replayer.query(),
        };
        let surface = wgpu::SurfaceTarget::from(window.clone());
        let sim = match self.sim.take() {
            // A flight taken over: loaded before there was a window.
            Some(mut sim) => {
                sim.resize(size.0, size.1);
                sim.show(surface)?;
                sim
            }
            None => {
                let options = Options {
                    target: render::NativeTarget::Window(surface),
                    present: self.present(),
                    size,
                    live: matches!(self.mode, Mode::Fly { .. }),
                    site: crate::open_site(&self.root)?,
                };
                Sim::start(options, &query)?
            }
        };
        let backend = sim.renderer().backend();
        let info = sim.renderer().adapter_info().clone();
        crate::log::line(&format!("gpu: {} on {backend}, {} {}, {}x{}, {:?}", info.name, info.driver, info.driver_info, size.0, size.1, sim.renderer().output().0));
        let mut sim = sim;
        match &mut self.mode {
            Mode::Bench { scenes, bench, .. } => *bench = Some(Bench::new(scenes.clone(), size, self.cli.frames, Duration::from_secs(self.cli.timeout))),
            Mode::Replay { replayer, .. } => {
                app::native::hold_clock();
                replayer.begin(&mut sim)?;
            }
            Mode::Fly { .. } => {}
        }
        self.sim = Some(sim);
        self.window = Some(window);
        #[cfg(target_os = "linux")]
        {
            self.gamescope = crate::gamescope::Gamescope::open();
        }
        self.tell_display();
        if self.arrived.is_none() && matches!(self.mode, Mode::Fly { .. }) {
            self.own(query, String::new());
        }
        Ok(())
    }

    /// The flight is this program's alone: its session record begins, of a
    /// flight that `follows` another session's, and it can be asked to hand
    /// the flight over.
    fn own(&mut self, query: String, follows: String) {
        let (Some(sim), Some(window)) = (self.sim.as_mut(), &self.window) else { return };
        if !self.cli.no_record {
            let records = self.cli.record_dir.clone().unwrap_or_else(crate::record::root);
            let size = self.cli.size.unwrap_or_else(|| inner(window));
            let header = record::Header { follows, ..header(sim, &self.cli, &query, size) };
            let session = header.session.clone();
            match crate::record::Recorder::start(sim, &records, header) {
                Ok(recorder) => {
                    crate::log::line(&format!("record: session {session}"));
                    (self.recorder, self.session) = (Some(recorder), session);
                    if !self.cli.no_upload {
                        crate::record::upload(records.clone());
                    }
                    crate::record::keep_build(records);
                }
                Err(e) => crate::log::line(&format!("record: none: {e}")),
            }
        }
        // A flight of now, not a recorded one or a timed one.
        #[cfg(target_os = "linux")]
        if matches!(self.mode, Mode::Fly { live: None, .. }) && self.cli.stop_after.is_none() {
            match swap::Old::listen(&crate::data_dir().join(swap::SOCKET), std::env::args_os().skip(1).collect()) {
                Ok(old) => self.old = Some(old),
                Err(e) => crate::log::line(&format!("swap: cannot be asked: {e}")),
            }
        }
    }

    /// After a frame of a flight: a step of taking it over, or of handing it
    /// over. Whether another program flies it now.
    fn swap(&mut self) -> bool {
        let Some(sim) = self.sim.as_mut() else { return false };
        if let Some(arrived) = self.arrived.as_mut() {
            let more = arrived.frame(sim);
            // The old program ends its record first: this one's start would
            // take the chunk it writes for one that a crash left.
            if self.recorder.is_none() && self.old.is_none() && arrived.flies() && arrived.alone(Duration::ZERO) {
                let (query, follows) = (sim.address(), arrived.about().session.clone());
                crate::log::line("swap: the flight is this program's");
                self.own(query, follows);
            } else if !more && self.old.is_some() {
                self.arrived = None;
            }
            return false;
        }
        let (Some(old), Some(window)) = (self.old.as_mut(), &self.window) else { return false };
        let (display, session) = (self.display, &self.session);
        let about = |sim: &Sim| {
            let format = sim.renderer().output().1;
            swap::About { size: inner(window), format: format!("{format:?}"), display, session: session.clone() }
        };
        old.frame(sim, about, crate::log::line) == swap::Step::Gone
    }

    /// The panel's rate where gamescope says it (`gamescope`), Hz.
    fn panel(&self) -> Option<f64> {
        #[cfg(target_os = "linux")]
        return self.gamescope.as_ref().and_then(|g| g.hz());
        #[cfg(not(target_os = "linux"))]
        None
    }

    /// Tells the simulator the display's rate: the panel's under gamescope, else the rate of the monitor the window
    /// is on, or `ASSUMED` where the monitor says none. The fidelity's ticks and the wait of a call with no frame are
    /// the display's (`Sim::wait`). The program sets no display rate: it tells the simulator no modes.
    fn tell_display(&mut self) {
        let panel = self.panel();
        let (Some(sim), Some(window)) = (self.sim.as_mut(), &self.window) else { return };
        let said = window.current_monitor().and_then(|monitor| monitor.refresh_rate_millihertz()).map(|mhz| f64::from(mhz) / 1000.0);
        let hz = panel.filter(|hz| *hz >= SLOWEST).or(said.filter(|hz| *hz >= SLOWEST)).unwrap_or(ASSUMED);
        if self.display != Some(hz) {
            crate::log::line(&match (panel, said) {
                (Some(panel), said) if panel == hz => format!("display: {hz:.2} Hz, the panel's as gamescope says; the monitor says {}", said.map_or("none".to_string(), |s| format!("{s:.2} Hz"))),
                (_, Some(said)) if said == hz => format!("display: {hz:.2} Hz"),
                (_, Some(said)) => format!("display: {hz:.0} Hz assumed; the monitor says {said:.2} Hz"),
                (_, None) => format!("display: {hz:.0} Hz assumed; the monitor says none"),
            });
            self.display = Some(hz);
            sim.set_display(hz);
        }
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, e: String) {
        self.failed = Some(e);
        event_loop.exit();
    }
}

impl Program {
    /// Escape, a menu or lost focus let go of the mouse: the window lets
    /// go of the pointer.
    fn let_go_unless_flying(&mut self) {
        let flies = self.sim.as_ref().is_some_and(|sim| sim.mouse_flies());
        if self.grabbed && !flies {
            if let Some(window) = &self.window {
                let _ = window.set_cursor_grab(CursorGrabMode::None);
                window.set_cursor_visible(true);
            }
            self.grabbed = false;
        }
    }
}

impl Program {
    /// After a frame of a flight: the log, the watchdog, and when the next frame is asked for.
    fn after_frame(&mut self) {
        let (Some(sim), Some(window)) = (self.sim.as_mut(), &self.window) else { return };
        let now = Instant::now();
        crate::watchdog::beat(app::native::now());
        let said = sim.surface_said();
        if said != self.said {
            self.tally.changes += 1;
            if self.tally.changes <= CHANGES {
                crate::log::line(&format!("surface: {said}"));
            }
            self.said = said;
        }
        // The fidelity's level at each change: what the picture's size,
        // its detail and the rate held were chosen from.
        let level = sim.body("data-level");
        if level != self.level {
            self.tally.levels += 1;
            if let (Some(level), true) = (&level, self.tally.levels <= LEVELS) {
                crate::log::line(&format!("level: {level}"));
            }
            self.level = level;
        }
        // A picture without a file that could not be read looks whole: the
        // log and the session's record say which file, and why.
        for failure in app::native::failures() {
            self.unread += 1;
            if self.unread <= UNREAD {
                crate::log::line(&format!("could not read {failure}"));
                sim.note(&format!("could not read {failure}"));
            }
        }
        if let Some(log) = self.frame_log.as_mut() {
            log.frame(sim, now);
        }
        if let Some(recorder) = self.recorder.as_mut() {
            recorder.after_frame(sim);
        }
        if let Some(report) = self.tally.frame(now, sim.renderer().surface_gave()) {
            let unread = if self.unread > 0 { format!(", {} files not read", self.unread) } else { String::new() };
            crate::log::line(&match sim.level() {
                Some(level) => format!("{report}{unread}; {level}"),
                None => format!("{report}{unread}"),
            });
        }
        if sim.surface_lost() {
            crate::log::line("surface: lost; made again");
            if let Err(e) = sim.renderer_mut().replace_surface(wgpu::SurfaceTarget::from(window.clone())) {
                crate::log::line(&format!("surface: not made again: {e}"));
            }
        }
        let titles = self.titled.elapsed() > Duration::from_secs(1);
        if titles {
            self.titled = now;
            let fps = sim.text("fps").unwrap_or_default();
            let gpu = sim.text("gpu-ms").map(|ms| format!(", GPU {ms} MS")).unwrap_or_default();
            window.set_title(&format!("EZFS: {fps} FPS{gpu}"));
        }
        match sim.wait() {
            Duration::ZERO => {
                self.next = None;
                window.request_redraw();
            }
            wait => self.next = Some(now + wait),
        }
        // The window may be on another monitor now, or the monitor at another rate.
        if titles {
            self.tell_display();
        }
    }
}

impl ApplicationHandler for Program {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        crate::log::line("window: resumed");
        if self.window.is_none() {
            if let Err(e) = self.start(event_loop) {
                self.fail(event_loop, e);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(sim) = self.sim.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => {
                crate::log::line("window: close requested");
                event_loop.exit()
            }
            WindowEvent::Resized(size) => {
                crate::log::line(&format!("window: {}x{}", size.width, size.height));
                sim.resize(size.width.max(1), size.height.max(1))
            }
            WindowEvent::Occluded(hidden) => crate::log::line(&format!("window: {}", if hidden { "hidden" } else { "shown" })),
            WindowEvent::Focused(true) => crate::log::line("window: focus"),
            WindowEvent::Focused(false) => {
                crate::log::line("window: no focus");
                sim.keys_lost();
                sim.mouse_lost();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as f32, position.y as f32);
                if !self.grabbed {
                    sim.pointer_moved(self.cursor.0, self.cursor.1);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } if !self.grabbed => sim.pointer_up(),
            WindowEvent::PinchGesture { delta, .. } => sim.pinch(delta),
            WindowEvent::MouseInput { state, button, .. } if self.grabbed => {
                let button = match button {
                    MouseButton::Left => 0,
                    MouseButton::Middle => 1,
                    MouseButton::Right => 2,
                    _ => return,
                };
                sim.mouse_button(button, state == ElementState::Pressed);
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                // A click the menus do not take, on the picture: the
                // mouse flies, as in the page.
                if !sim.pointer(self.cursor.0, self.cursor.1) && sim.mouse_may_capture() {
                    if let Some(window) = &self.window {
                        let grabbed = window.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
                        if grabbed.is_ok() {
                            window.set_cursor_visible(false);
                            sim.mouse_captured();
                            self.grabbed = true;
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => match delta {
                // winit's up is the page's negative.
                MouseScrollDelta::LineDelta(_, y) => sim.mouse_wheel(-y as f64, 1),
                MouseScrollDelta::PixelDelta(p) => sim.mouse_wheel(-p.y, 0),
            },
            WindowEvent::Touch(touch) => {
                let phase = match touch.phase {
                    TouchPhase::Started => record::Phase::Down,
                    TouchPhase::Moved => record::Phase::Move,
                    TouchPhase::Ended => record::Phase::Up,
                    TouchPhase::Cancelled => record::Phase::Lost,
                };
                sim.finger(touch.id as u32, phase, touch.location.x as f32, touch.location.y as f32)
            }
            // A key that was down before the window had the focus was pressed
            // for another window, or for the program before (`swap`).
            WindowEvent::KeyboardInput { event, is_synthetic: true, .. } if event.state == ElementState::Pressed => {}
            WindowEvent::KeyboardInput { event, .. } => {
                let Some((code, key)) = codes(&event.physical_key, &event.logical_key) else { return };
                match event.state {
                    ElementState::Pressed => sim.key_down(&code, &key, event.repeat),
                    ElementState::Released => sim.key_up(&code),
                }
            }
            WindowEvent::RedrawRequested => {
                if let Mode::Replay { replayer, paced } = &mut self.mode {
                    // The next recorded frame at its time after the first.
                    if let (Some((began, first)), Some(next)) = (*paced, replayer.next_now()) {
                        let due = began + Duration::from_secs_f64(((next - first) / 1000.0).max(0.0));
                        if Instant::now() < due {
                            self.next = Some(due);
                            return;
                        }
                    }
                    match replayer.step(sim) {
                        crate::replay::Step::Done => event_loop.exit(),
                        crate::replay::Step::Waited => {}
                        crate::replay::Step::Flew => {
                            if paced.is_none() {
                                *paced = replayer.last_now().map(|now| (Instant::now(), now));
                            }
                        }
                    }
                    self.next = None;
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    return;
                }
                if let Mode::Fly { pads, live, .. } = &mut self.mode {
                    render::stage("pads");
                    match live {
                        None => sim.set_pads(pads.read(app::native::now())),
                        Some(live) => match live.give(sim) {
                            Ok(true) => {}
                            Ok(false) => return event_loop.exit(),
                            Err(e) => return self.fail(event_loop, e),
                        },
                    }
                    render::stage("fly");
                    sim.fly();
                    // A link the pilot followed: the desktop's browser.
                    for url in sim.take_links() {
                        let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
                        if let Err(e) = std::process::Command::new(program).arg(&url).spawn() {
                            eprintln!("ezfs: could not open {url}: {e}");
                        }
                    }
                    if sim.ended() {
                        crate::log::line("exit: chosen in the pause menu");
                        return event_loop.exit();
                    }
                    render::stage("after the frame");
                    self.after_frame();
                    render::stage("swap");
                    if self.swap() {
                        self.gone = true;
                        if let Some(window) = &self.window {
                            window.set_visible(false);
                        }
                        return event_loop.exit();
                    }
                    render::stage("events");
                    if let Some(seconds) = self.cli.stop_after
                        && self.titled_from.elapsed().as_secs_f64() >= seconds
                    {
                        crate::log::line(&format!("stop: after {seconds} s"));
                        event_loop.exit();
                    }
                }
            }
            _ => {}
        }
        self.let_go_unless_flying();
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let (true, Some(sim), DeviceEvent::MouseMotion { delta: (dx, dy) }) = (self.grabbed, self.sim.as_mut(), event) {
            sim.mouse_moved(dx, dy);
        }
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        crate::log::line("window: suspended");
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Mode::Fly { .. } | Mode::Replay { .. } = self.mode {
            // A frame that waits (`after_frame`): asked for when its time comes, and the loop sleeps until then.
            match self.next {
                Some(next) if Instant::now() >= next => {
                    self.next = None;
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                    event_loop.set_control_flow(ControlFlow::Wait);
                }
                Some(next) => event_loop.set_control_flow(ControlFlow::WaitUntil(next)),
                None => event_loop.set_control_flow(ControlFlow::Wait),
            }
            return;
        }
        let Mode::Bench { bench: Some(bench), out, .. } = &mut self.mode else { return };
        let Some(sim) = self.sim.as_mut() else { return };
        // Frames for a sixtieth of a second, then the window's events.
        let from = Instant::now();
        while from.elapsed() < Duration::from_millis(16) {
            match bench.step(sim) {
                Ok(Step::Going) => {}
                Ok(Step::Done(runs)) => {
                    let windowed = self.cli.windowed || self.cli.size.is_some();
                    if let Err(e) = bench::finish(sim, runs, windowed, out) {
                        self.failed = Some(e);
                    }
                    return event_loop.exit();
                }
                Err(e) => return self.fail(event_loop, e),
            }
        }
    }
}

fn run(program: Program) -> Result<(), String> {
    crate::log::open(&crate::log::path());
    crate::log::line(&format!("start: {}", crate::describe()));
    crate::watchdog::start();
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        crate::log::line(&format!("panic: {info}, last stage {}", render::last_stage()));
        report(info);
    }));
    let event_loop = EventLoop::new().map_err(|e| format!("no windows here: {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut program = program;
    let ran = event_loop.run_app(&mut program).map_err(|e| e.to_string());
    if let (Some(recorder), Some(sim)) = (program.recorder.take(), program.sim.as_mut()) {
        recorder.finish(sim);
        // The program that flies on sends it.
        if !program.cli.no_upload && !program.gone {
            crate::record::send_at_end(&program.cli.record_dir.clone().unwrap_or_else(crate::record::root));
        }
    }
    let ran = match (std::mem::replace(&mut program.mode, Mode::Fly { query: String::new(), pads: Pads::none(), live: None }), &program.sim) {
        (Mode::Replay { replayer, .. }, Some(sim)) => ran.and_then(|()| replayer.finish(sim).map(|said| println!("{said}"))),
        _ => ran,
    };
    let result = ran.and(program.failed.map_or(Ok(()), Err));
    crate::log::line(&match &result {
        Ok(()) => "end".to_string(),
        Err(e) => format!("end: {e}"),
    });
    result
}

fn program(cli: Cli, root: PathBuf, mode: Mode) -> Program {
    Program { cli, root, mode, window: None, sim: None, failed: None, titled: Instant::now(), cursor: (0.0, 0.0), grabbed: false, next: None, said: "", tally: Tally::default(), unread: 0, level: None, frame_log: None, display: None, titled_from: Instant::now(), recorder: None, session: String::new(), old: None, arrived: None, gone: false, #[cfg(target_os = "linux")] gamescope: None }
}

/// Flies from the page's address's `query`.
pub fn fly(cli: Cli, root: PathBuf, query: String) -> Result<(), String> {
    app::native::keep_level_in(crate::data_dir().join("fidelity.json"));
    app::native::keep_pads_in(crate::data_dir().join("controls.json"));
    // The program before still writes its own.
    let of = |path: &PathBuf| if cli.take_over { path.with_extension(format!("{}.csv", std::process::id())) } else { path.clone() };
    let frame_log = cli.frame_log.as_ref().map(of).map(|path| FrameLog::open(&path)).transpose()?;
    if cli.take_over {
        crate::log::open(&crate::log::path());
        crate::log::line(&format!("swap: loads behind the program that flies: {}", crate::describe()));
        let Some((sim, arrived)) = swap::arrive(|about| hidden(&root, about)).inspect_err(|e| crate::log::line(&format!("swap: {e}")))? else { return Ok(()) };
        crate::log::line("swap: takes the flight over");
        return run(Program { frame_log, sim: Some(sim), arrived: Some(arrived), ..program(cli, root, Mode::Fly { query, pads: Pads::new(), live: None }) });
    }
    run(Program { frame_log, ..program(cli, root, Mode::Fly { query, pads: Pads::new(), live: None }) })
}

/// How the simulator starts that a window as `about` says shall show later.
fn hidden(root: &std::path::Path, about: &swap::About) -> Result<Options, String> {
    use wgpu::TextureFormat::{Bgra8Unorm, Rgb10a2Unorm, Rgba8Unorm, Rgba16Float};
    let format = [Bgra8Unorm, Rgba8Unorm, Rgb10a2Unorm, Rgba16Float].into_iter().find(|format| format!("{format:?}") == about.format);
    Ok(Options {
        target: render::NativeTarget::Hidden(format.ok_or_else(|| format!("a window's format that is not known: {}", about.format))?),
        present: wgpu::PresentMode::AutoVsync,
        size: about.size,
        live: true,
        site: crate::open_site(root)?,
    })
}

/// Replays a session record in a window at its recorded pace
/// (`replay::Replayer`): for the frame times of this machine. With
/// `--live`, its inputs flown at this machine's own pace (`live::Live`).
pub fn replay(mut cli: Cli, root: PathBuf, path: PathBuf) -> Result<(), String> {
    let out = cli.out.clone().unwrap_or_else(|| PathBuf::from("replay"));
    let replayer = Box::new(Replayer::load(&cli, &path, &out)?);
    if cli.live {
        let (key, items, query) = replayer.into_live();
        cli.no_record = true;
        let frame_log = cli.frame_log.as_deref().map(FrameLog::open).transpose()?;
        return run(Program { frame_log, ..program(cli, root, Mode::Fly { query, pads: Pads::none(), live: Some(Box::new(Live::new(key, items))) }) });
    }
    if replayer.pictures() {
        return Err("stills and clips need --headless: a window's picture is not read back".into());
    }
    run(program(cli, root, Mode::Replay { replayer, paced: None }))
}

/// What a session record's chunks say of the session (`record::Header`).
pub fn header(sim: &Sim, cli: &Cli, query: &str, size: (u32, u32)) -> record::Header {
    let utc = app::native::utc_ms();
    let info = sim.renderer().adapter_info().clone();
    record::Header {
        format: record::FORMAT,
        session: crate::record::session_name(utc),
        chunk: 0,
        started: utc,
        from: utc,
        build: sim.body("data-build").unwrap_or_default(),
        release: crate::record::release().map(|(name, _)| name).unwrap_or_default(),
        seed: noise::WORLD_SEED,
        query: query.to_string(),
        size: [size.0, size.1],
        present: match cli.present_mode {
            Some(present) => format!("{present:?}").to_lowercase(),
            None => "fifo".into(),
        },
        gpu: format!("{} {} {}", info.name, info.driver, info.driver_info),
        follows: String::new(),
    }
}

/// Times `scenes` in a window, and writes the report to `out`.
pub fn bench(cli: Cli, root: PathBuf, scenes: Vec<Scene>, out: PathBuf) -> Result<(), String> {
    run(program(cli, root, Mode::Bench { scenes, out, bench: None }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::KeyCode;

    /// winit's names for keys are the page's: the bindings' table reads
    /// them unchanged.
    #[test]
    fn keys_have_the_page_s_codes() {
        for (code, page) in [(KeyCode::KeyW, "KeyW"), (KeyCode::ArrowUp, "ArrowUp"), (KeyCode::Space, "Space"), (KeyCode::BracketLeft, "BracketLeft"), (KeyCode::Comma, "Comma"), (KeyCode::Digit1, "Digit1")] {
            assert_eq!(codes(&PhysicalKey::Code(code), &Key::Character("w".into())).unwrap().0, page);
        }
        assert_eq!(codes(&PhysicalKey::Code(KeyCode::Escape), &Key::Named(NamedKey::Escape)).unwrap().1, "Escape");
    }
}
