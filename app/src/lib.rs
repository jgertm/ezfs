//! Browser entry point: wires input, the simulation, the renderer and the
//! HUD together around one piece of state.

mod airport;
mod assets;
mod flight;
mod hud;
#[cfg(feature = "hot_reload")]
mod reload;
mod scene;

use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, KeyboardEvent, Window};

use airport::Site;
use flight::{Flight, Keys};
use hud::Hud;
use render::Renderer;
use scene::Visual;
use sim::{Aircraft, Earth};
use terrain::Geoid;

/// Longest frame the simulation will try to catch up on, s. A tab that
/// was in the background resumes instead of fast-forwarding.
const MAX_FRAME: f64 = 0.1;

struct App {
    window: Window,
    canvas: HtmlCanvasElement,
    aircraft: Aircraft,
    visual: Visual,
    geoid: Geoid,
    site: Site,
    flight: Flight,
    keys: Keys,
    renderer: Renderer,
    hud: Hud,
    last_frame: Option<f64>,
    frames: hud::FrameCounter,
}

type Shared = Rc<RefCell<App>>;

/// Runs `f` with the earth as it currently is: no terrain yet, so the
/// ground everywhere is the sea.
fn with_earth<R>(geoid: &Geoid, f: impl FnOnce(&Earth) -> R) -> R {
    let sea_level = |lat: f64, lon: f64| geoid.height(lat.to_degrees(), lon.to_degrees());
    f(&Earth {
        ground: &sea_level,
        sea_level: &sea_level,
    })
}

fn error(e: impl ToString) -> JsValue {
    JsValue::from_str(&e.to_string())
}

/// Canvas size in device pixels.
fn pixel_size(window: &Window, canvas: &HtmlCanvasElement) -> (u32, u32) {
    let ratio = window.device_pixel_ratio();
    (
        ((canvas.client_width() as f64 * ratio) as u32).max(1),
        ((canvas.client_height() as f64 * ratio) as u32).max(1),
    )
}

fn frame(app: &mut App, now: f64) {
    let elapsed = app.last_frame.map_or(0.0, |last| (now - last) / 1000.0);
    let dt = elapsed.clamp(0.0, MAX_FRAME);
    app.last_frame = Some(now);

    let (frames, rate) = hud::count_frame(app.frames, elapsed);
    app.frames = frames;
    if let Some(rate) = rate {
        app.hud.set("fps", &format!("{rate:.0}"));
    }

    let size = pixel_size(&app.window, &app.canvas);
    if size != app.renderer.size() {
        app.canvas.set_width(size.0);
        app.canvas.set_height(size.1);
        app.renderer.resize(size.0, size.1);
    }

    let (flight, view, telemetry) = with_earth(&app.geoid, |earth| {
        let flight = flight::tick(&app.aircraft, earth, &app.flight, &app.keys, dt);
        let view = scene::view(&app.visual, earth, &app.site, &flight);
        (flight, view, sim::telemetry(&app.aircraft, earth, &flight.state))
    });
    app.flight = flight;
    app.renderer.render(&view);
    app.hud.show(&hud::readouts(&app.flight, &telemetry));
}

fn animate(app: Shared) {
    let callback: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Rc::new(RefCell::new(None));
    let next = callback.clone();
    let window = app.borrow().window.clone();
    let request = move |window: &Window, callback: &Closure<dyn FnMut(f64)>| {
        let _ = window.request_animation_frame(callback.as_ref().unchecked_ref());
    };
    *callback.borrow_mut() = Some(Closure::new({
        let window = window.clone();
        move |now: f64| {
            frame(&mut app.borrow_mut(), now);
            if let Some(callback) = next.borrow().as_ref() {
                request(&window, callback);
            }
        }
    }));
    if let Some(callback) = callback.borrow().as_ref() {
        request(&window, callback);
    }
}

fn listen<E>(window: &Window, event: &str, handler: impl Fn(E) + 'static)
where
    E: wasm_bindgen::convert::FromWasmAbi + 'static,
{
    let closure = Closure::<dyn Fn(E)>::new(handler);
    let _ = window.add_event_listener_with_callback(event, closure.as_ref().unchecked_ref());
    closure.forget();
}

fn watch_keyboard(app: &Shared) {
    let window = app.borrow().window.clone();
    listen(&window, "keydown", {
        let app = app.clone();
        move |event: KeyboardEvent| {
            if event.ctrl_key() || event.meta_key() || event.alt_key() {
                return;
            }
            let code = event.code();
            let app = &mut *app.borrow_mut();
            if !event.repeat() {
                if let Some(command) = flight::command(&code) {
                    app.flight = with_earth(&app.geoid, |earth| {
                        flight::apply(&app.aircraft, earth, &app.site, &app.flight, command)
                    });
                }
                if code == "KeyH" {
                    toggle_help(&app.window);
                }
            }
            // Keep the browser from scrolling or navigating on flight keys.
            if code.starts_with("Arrow") || code.starts_with("Page") || code == "Space" || code == "Backspace" {
                event.prevent_default();
            }
            app.keys.insert(code);
        }
    });
    listen(&window, "keyup", {
        let app = app.clone();
        move |event: KeyboardEvent| {
            app.borrow_mut().keys.remove(&event.code());
        }
    });
    listen(&window, "blur", {
        let app = app.clone();
        move |_: web_sys::Event| app.borrow_mut().keys.clear()
    });
}

fn toggle_help(window: &Window) {
    if let Some(help) = window.document().and_then(|d| d.get_element_by_id("help")) {
        let _ = help.class_list().toggle("hidden");
    }
}

/// Applies a hot reload notification from the dev server.
#[cfg(feature = "hot_reload")]
fn on_change(app: &Shared, paths: Vec<String>) {
    let changed = move |suffix: &str| paths.iter().any(|p| p.ends_with(suffix));
    if changed(".wasm") || changed(".js") || changed(".html") || changed(".geoid") {
        reload::reload_page(&app.borrow().flight);
        return;
    }
    let app = app.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let mut notes = Vec::new();
        if changed(".toml") {
            notes.push(match reload_aircraft(&app).await {
                Ok(()) => "aircraft reloaded".to_string(),
                Err(e) => e.as_string().unwrap_or_default(),
            });
        }
        if changed(".wgsl") {
            notes.push(match reload_shaders(&app).await {
                Ok(()) => "shaders reloaded".to_string(),
                Err(e) => e.as_string().unwrap_or_default(),
            });
        }
        app.borrow_mut().hud.set("status", &notes.join("\n"));
    });
}

#[cfg(feature = "hot_reload")]
async fn reload_aircraft(app: &Shared) -> Result<(), JsValue> {
    let text = assets::load(assets::AIRCRAFT).await?;
    let aircraft = Aircraft::from_toml(&text).map_err(error)?;
    let visual = Visual::from_toml(&text).map_err(error)?;
    let app = &mut *app.borrow_mut();
    app.renderer.set_cuboids(&scene::cuboids(&visual));
    app.aircraft = aircraft;
    app.visual = visual;
    Ok(())
}

#[cfg(feature = "hot_reload")]
async fn reload_shaders(app: &Shared) -> Result<(), JsValue> {
    let shaders = assets::shaders().await?;
    app.borrow_mut().renderer.set_shaders(&shaders).map_err(error)
}

/// Swaps the loading indicator for the HUD panels.
fn show_page(document: &web_sys::Document) {
    if let Some(body) = document.body() {
        let _ = body.class_list().remove_1("loading");
    }
}

async fn run() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let canvas: HtmlCanvasElement = document
        .get_element_by_id("view")
        .ok_or("no #view canvas")?
        .dyn_into()?;

    let text = assets::load(assets::AIRCRAFT).await?;
    let aircraft = Aircraft::from_toml(&text).map_err(error)?;
    let visual = Visual::from_toml(&text).map_err(error)?;
    let shaders = assets::shaders().await?;
    let geoid = Geoid::decode(&assets::load_bytes(assets::GEOID).await?).map_err(error)?;

    let (width, height) = pixel_size(&window, &canvas);
    canvas.set_width(width);
    canvas.set_height(height);
    let renderer = Renderer::new(
        wgpu::SurfaceTarget::Canvas(canvas.clone()),
        width,
        height,
        &shaders,
        &scene::cuboids(&visual),
    )
    .await
    .map_err(error)?;

    show_page(&document);

    #[cfg(feature = "hot_reload")]
    let restored = reload::take_snapshot();
    #[cfg(not(feature = "hot_reload"))]
    let restored = None;

    let site = airport::site(&airport::KPAO);
    let app = Rc::new(RefCell::new(App {
        flight: restored.unwrap_or_else(|| {
            with_earth(&geoid, |earth| Flight::on_runway(&aircraft, earth, &site))
        }),
        geoid,
        site,
        window,
        canvas,
        aircraft,
        visual,
        keys: Keys::new(),
        renderer,
        hud: Hud::new(document),
        last_frame: None,
        frames: hud::FrameCounter::default(),
    }));
    {
        let app = &mut *app.borrow_mut();
        app.hud.set("backend", app.renderer.backend());
    }
    watch_keyboard(&app);
    #[cfg(feature = "hot_reload")]
    reload::listen({
        let app = app.clone();
        move |paths| on_change(&app, paths)
    });
    animate(app);
    Ok(())
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    wasm_bindgen_futures::spawn_local(async {
        if let Err(e) = run().await {
            let message = e.as_string().unwrap_or_else(|| format!("{e:?}"));
            if let Some(document) = web_sys::window().and_then(|w| w.document()) {
                show_page(&document);
                if let Some(status) = document.get_element_by_id("status") {
                    status.set_text_content(Some(&message));
                }
            }
        }
    });
}
