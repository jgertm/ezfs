//! The winit window supports flight and performance tests. Use `--windowed` or `--size` for a window instead of full screen.
//! Physical keys use the browser codes from W3C UI Events, “code” values.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use app::native::{Options, Sim};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, PhysicalKey};
#[cfg(test)]
use winit::keyboard::NamedKey;
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::bench::{self, Bench, Step};
use crate::pads::Pads;
use crate::scenes::Scene;
use crate::Cli;

enum Mode {
    Fly { query: String, pads: Pads },
    Bench { scenes: Vec<Scene>, out: PathBuf, bench: Option<Bench> },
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

impl Program {
    fn present(&self) -> wgpu::PresentMode {
        match (self.cli.present_mode, &self.mode) {
            (Some(present), _) => present.mode(),
            // As fast as frames come: Immediate, or Mailbox, or Fifo
            // where neither is had.
            (None, Mode::Bench { .. }) => wgpu::PresentMode::AutoNoVsync,
            (None, Mode::Fly { .. }) => wgpu::PresentMode::AutoVsync,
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
            (None, false) => attributes = attributes.with_fullscreen(Some(Fullscreen::Borderless(None))),
            (None, true) => {}
        }
        let window = Arc::new(event_loop.create_window(attributes).map_err(|e| format!("a window: {e}"))?);
        let size = self.cli.size.unwrap_or_else(|| {
            let size = window.inner_size();
            (size.width.max(1), size.height.max(1))
        });
        let query = match &self.mode {
            Mode::Fly { query, .. } => query.clone(),
            Mode::Bench { scenes, .. } => Bench::first_query(scenes, size),
        };
        let options = Options {
            target: render::NativeTarget::Window(wgpu::SurfaceTarget::from(window.clone())),
            present: self.present(),
            size,
            site: crate::open_site(&self.root)?,
        };
        let sim = Sim::start(options, &query)?;
        let backend = sim.renderer().backend();
        eprintln!("ezfs: {} on {backend}, {}x{}, {:?}", sim.renderer().adapter_info().name, size.0, size.1, sim.renderer().output().0);
        if let Mode::Bench { scenes, bench, .. } = &mut self.mode {
            *bench = Some(Bench::new(scenes.clone(), size, self.cli.frames, Duration::from_secs(self.cli.timeout)));
        }
        self.sim = Some(sim);
        self.window = Some(window);
        Ok(())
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

impl ApplicationHandler for Program {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            if let Err(e) = self.start(event_loop) {
                self.fail(event_loop, e);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(sim) = self.sim.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => sim.resize(size.width.max(1), size.height.max(1)),
            WindowEvent::Focused(false) => {
                sim.keys_lost();
                sim.mouse_lost();
            }
            WindowEvent::CursorMoved { position, .. } => self.cursor = (position.x as f32, position.y as f32),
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
            WindowEvent::Touch(touch) if touch.phase == winit::event::TouchPhase::Started => { sim.pointer(touch.location.x as f32, touch.location.y as f32); },
            WindowEvent::KeyboardInput { event, .. } => {
                let Some((code, key)) = codes(&event.physical_key, &event.logical_key) else { return };
                match event.state {
                    ElementState::Pressed => sim.key_down(&code, &key, event.repeat),
                    ElementState::Released => sim.key_up(&code),
                }
            }
            WindowEvent::RedrawRequested => {
                if let Mode::Fly { pads, .. } = &mut self.mode {
                    sim.set_pads(pads.read(app::native::now()));
                    sim.fly();
                    // A link the pilot followed: the desktop's browser.
                    for url in sim.take_links() {
                        let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
                        if let Err(e) = std::process::Command::new(program).arg(&url).spawn() {
                            eprintln!("ezfs: could not open {url}: {e}");
                        }
                    }
                    if let Some(window) = &self.window {
                        if self.titled.elapsed() > Duration::from_secs(1) {
                            self.titled = Instant::now();
                            let fps = sim.text("fps").unwrap_or_default();
                            let gpu = sim.text("gpu-ms").map(|ms| format!(", GPU {ms} MS")).unwrap_or_default();
                            window.set_title(&format!("EZFS: {fps} FPS{gpu}"));
                        }
                        window.request_redraw();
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

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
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
    let event_loop = EventLoop::new().map_err(|e| format!("no windows here: {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut program = program;
    event_loop.run_app(&mut program).map_err(|e| e.to_string())?;
    program.failed.map_or(Ok(()), Err)
}

fn program(cli: Cli, root: PathBuf, mode: Mode) -> Program {
    Program { cli, root, mode, window: None, sim: None, failed: None, titled: Instant::now(), cursor: (0.0, 0.0), grabbed: false }
}

/// Flies from the page's address's `query`.
pub fn fly(cli: Cli, root: PathBuf, query: String) -> Result<(), String> {
    run(program(cli, root, Mode::Fly { query, pads: Pads::new() }))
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
