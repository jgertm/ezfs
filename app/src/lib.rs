//! Browser entry point: wires input, the simulation, the renderer and the
//! HUD together around one piece of state.

mod airport;
mod assets;
mod flight;
mod gamepad;
mod heightfield;
mod hud;
mod measure;
#[cfg(feature = "hot_reload")]
mod reload;
mod scene;
mod start;
mod terrain_view;
mod tiles;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, KeyboardEvent, Window};

use airport::Site;
use flight::Flight;
use hud::Hud;
use input::{Command, Inputs, Keys};
use render::{DrawStats, Renderer, View};
use scene::Visual;
use sim::{Aircraft, Earth};
use terrain::{Geoid, TileId, Tiles};
use tiles::SharedTiles;

/// Longest frame the simulation will try to catch up on, s. A tab that
/// was in the background resumes instead of fast-forwarding.
const MAX_FRAME: f64 = 0.1;

struct App {
    window: Window,
    canvas: HtmlCanvasElement,
    aircraft: Aircraft,
    visual: Visual,
    geoid: Geoid,
    /// The sun's illuminance at one astronomical unit outside the air,
    /// lx, as linear sRGB: from the atmosphere the build worked out.
    sun_illuminance: glam::Vec3,
    terrain: SharedTiles,
    /// The bounds of every tile that has a mesh in the renderer.
    meshes: HashMap<TileId, terrain_view::Bounds>,
    /// When each loaded tile was last of use, as a frame count.
    last_used: HashMap<TileId, u64>,
    frame: u64,
    site: Site,
    flight: Flight,
    keys: Keys,
    /// The gamepad that flies, this frame and the one before.
    pads: input::Tracking,
    /// Every gamepad as the browser reported it this frame.
    raw_pads: Vec<input::Pad>,
    /// The layouts the user has set up, of the pads seen so far, and the
    /// ids of the pads whose layout has been looked for in storage.
    saved: input::Saved,
    looked_up: HashSet<String>,
    /// The gamepad setup, while one is under way, and what the page
    /// says in its place when it could not begin.
    setup: Option<input::Setup>,
    setup_note: &'static str,
    /// Show every gamepad as the browser reports it.
    pad_readout: bool,
    /// The controls as last written to the page: see `frame`.
    controls_shown: Option<sim::Controls>,
    renderer: Renderer,
    hud: Hud,
    last_frame: Option<f64>,
    frames: hud::FrameCounter,
    /// Whether the page has been told that the picture is complete.
    settled: bool,
    /// Where the heightfield for the terrain's shadows was made around,
    /// and whether the terrain was complete then.
    field: Option<(glam::DVec3, bool)>,
    /// The camera's exposure, which follows the scene's light.
    exposure: render::metering::Exposure,
    /// Draw nothing until the picture is complete.
    still: bool,
    /// The canvas's size in device pixels, where the page's address
    /// fixes it. Otherwise it follows the window.
    pixels: Option<(u32, u32)>,
    /// The GPU time shown on the HUD, ms.
    gpu_ms: Option<f64>,
    /// What the page tells the tools that measure it: see `measure.rs`.
    measuring: Measuring,
}

/// Where the page is with what `measure.rs` describes. All of it starts
/// again whenever the picture stops being complete.
#[derive(Default)]
struct Measuring {
    /// Count how much of the picture each draw shades.
    overdraw: bool,
    /// Whether the renderer has been asked for that count, and the
    /// frame's draws as they came back with it.
    asked: bool,
    counted: Option<Vec<DrawStats>>,
    /// Whether `data-stats` is set.
    published: bool,
    /// How many frames to time, and the timing under way.
    frames: Option<u32>,
    bench: Option<measure::Bench>,
    /// Pixels to read, and whether they have been asked for.
    probe: Vec<(u32, u32)>,
    probe_asked: bool,
}

type Shared = Rc<RefCell<App>>;

/// Runs `f` with the earth as it is currently known: the ground from the
/// terrain tiles that are loaded, and the sea where none is.
fn with_earth<R>(geoid: &Geoid, tiles: &Tiles, f: impl FnOnce(&Earth) -> R) -> R {
    let sea_level = |lat: f64, lon: f64| geoid.height(lat.to_degrees(), lon.to_degrees());
    let ground = |lat: f64, lon: f64| {
        tiles
            .height(lat.to_degrees(), lon.to_degrees())
            .unwrap_or_else(|| sea_level(lat, lon))
    };
    f(&Earth {
        ground: &ground,
        sea_level: &sea_level,
        weather: sim::atmosphere::Weather::STANDARD,
    })
}

/// How far ahead of the aircraft terrain is loaded for the flight model,
/// in degrees: about three kilometres.
const TERRAIN_REACH: f64 = 0.03;

/// Below this height above the ground, m, the flight waits for the
/// finest terrain under the aircraft before it carries on.
const TERRAIN_NEEDED_BELOW: f64 = 300.0;

/// How many terrain tiles are given their meshes in one frame while the
/// flight is paused.
const MESHES_WHILE_PAUSED: usize = 12;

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

/// Sets or, with None, removes an attribute of the page's `<body>`.
fn set_body(window: &Window, name: &str, value: Option<&str>) {
    if let Some(body) = window.document().and_then(|d| d.body()) {
        let _ = match value {
            Some(value) => body.set_attribute(name, value),
            None => body.remove_attribute(name),
        };
    }
}

/// The browser's clock, ms.
fn clock(window: &Window) -> f64 {
    window.performance().map_or(0.0, |performance| performance.now())
}

fn frame(app: &mut App, now: f64) {
    let begun = clock(&app.window);
    let elapsed = app.last_frame.map_or(0.0, |last| (now - last) / 1000.0);
    let dt = elapsed.clamp(0.0, MAX_FRAME);
    app.last_frame = Some(now);

    let (frames, rate) = hud::count_frame(app.frames, elapsed);
    app.frames = frames;
    if let Some(rate) = rate {
        app.hud.set("fps", &format!("{rate:.0}"));
        app.hud.set("frame-ms", &format!("{:.1}", 1000.0 / rate));
    }

    let size = app.pixels.unwrap_or_else(|| pixel_size(&app.window, &app.canvas));
    if size != app.renderer.size() {
        app.canvas.set_width(size.0);
        app.canvas.set_height(size.1);
        app.renderer.resize(size.0, size.1);
    }

    // The gamepads are asked, not listened to: the browser has no events
    // for sticks and buttons. A pad that was plugged in or pulled out
    // shows as a change in what is read.
    let raw = gamepad::read(&app.window);
    for pad in &raw {
        if app.looked_up.insert(pad.id.clone()) {
            if let Some(layout) = gamepad::saved_layout(&app.window, &pad.id) {
                app.saved.insert(pad.id.clone(), layout);
            }
        }
    }
    // A setup under way watches its pad, and ends when the pad has
    // answered every step or is unplugged.
    if let Some(setup) = app.setup.take() {
        if let Some(pad) = raw.iter().find(|pad| pad.index == setup.index && pad.id == setup.id) {
            let setup = input::setup::advance(setup, pad);
            if setup.done() {
                let layout = input::setup::layout(&setup);
                gamepad::save_layout(&app.window, &setup.id, &layout);
                app.saved.insert(setup.id, layout);
            } else {
                app.setup = Some(setup);
            }
        }
    }
    // Meanwhile no pad flies: its sticks are being stirred for the setup.
    let flying: &[input::Pad] = if app.setup.is_some() { &[] } else { &raw };
    let (pads, commands) = input::gamepad::poll(&app.pads, flying, &app.saved);
    app.pads = pads;
    for command in commands {
        obey(app, command);
    }
    app.hud.set("pad", &input::gamepad::describe(&app.pads));
    app.hud.set_html("help-rows", &hud::help_table(&input::help(app.pads.pad.is_some())));
    let setup = match &app.setup {
        Some(setup) => input::setup::panel(setup, app.saved.contains_key(&setup.id)),
        None => app.setup_note.to_string(),
    };
    app.hud.set("setup", &setup);
    if app.pad_readout {
        app.hud.set("pad-raw", &input::gamepad::readout(&raw, &app.saved));
    }
    app.raw_pads = raw;

    let cache = app.terrain.borrow();
    let inputs = Inputs::new(&app.keys, &app.pads);
    let (flight, view, telemetry, waiting) = with_earth(&app.geoid, &cache.tiles, |earth| {
        // Close to the ground, the ground must be the real one: hold the
        // flight until the finest terrain under the aircraft has arrived.
        let before = sim::telemetry(&app.aircraft, earth, &app.flight.state);
        let complete = cache.tiles.is_complete(before.lat.to_degrees(), before.lon.to_degrees());
        let waiting = !complete && before.height < TERRAIN_NEEDED_BELOW;
        let flight = if waiting {
            app.flight
        } else {
            flight::tick(&app.aircraft, earth, &app.flight, &inputs, dt)
        };
        let view = scene::view(&app.visual, &app.aircraft, earth, &app.site, &flight, app.sun_illuminance);
        (flight, view, sim::telemetry(&app.aircraft, earth, &flight.state), waiting)
    });
    // Choose the terrain to draw, and note what would make it better.
    let (width, height) = app.renderer.size();
    let eye = terrain_view::Eye {
        position: view.camera_pos,
        rotation: view.camera_rot.as_dquat(),
        fov_y: view.fov_y as f64,
        aspect: width as f64 / height as f64,
        pixels: height as f64,
    };
    let selection = terrain_view::select(&cache.tiles, &app.meshes, &eye);
    let needed = tiles::around(
        &cache.tiles,
        telemetry.lat.to_degrees(),
        telemetry.lon.to_degrees(),
        TERRAIN_REACH,
    );

    // Give one waiting tile its mesh; more would make the frame late.
    // While paused nothing moves, so a late frame costs nothing.
    let meshes = if flight.paused { MESHES_WHILE_PAUSED } else { 1 };
    for tile in selection.mesh.iter().take(meshes).filter_map(|&id| cache.tiles.get(id)) {
        let (mesh, bounds) = terrain_view::mesh(tile, &app.geoid);
        app.renderer.upload_tile(terrain_view::key(tile.id), &mesh);
        app.meshes.insert(tile.id, bounds);
    }
    // The picture is complete once nothing would make it better, and
    // settled once the exposure has caught up with it too.
    let complete = selection.fetch.is_empty()
        && selection.mesh.is_empty()
        && !waiting
        && cache.is_idle();
    drop(cache);
    if !complete {
        app.exposure.settled = false;
    }
    // The heights for the terrain's shadows, around the camera, made
    // again once it has moved on or the terrain has come in.
    let stale = app.field.is_none_or(|(origin, was_complete)| {
        let moved = (view.camera_pos - origin).length() > heightfield::REACH;
        moved || (complete && !was_complete)
    });
    if stale && (complete || !app.still) {
        let field = heightfield::build(view.camera_pos, &app.terrain.borrow().tiles, &app.geoid);
        app.renderer.set_heightfield(&field);
        app.field = Some((view.camera_pos, complete));
    }
    let settled = complete && app.exposure.settled;
    if settled != app.settled {
        app.settled = settled;
        set_body(&app.window, "data-settled", Some(&settled.to_string()));
        if !settled {
            // What was measured was of a picture that is no longer the one.
            let Measuring { overdraw, frames, .. } = app.measuring;
            let probe = std::mem::take(&mut app.measuring.probe);
            app.measuring = Measuring {
                overdraw,
                frames,
                probe,
                ..Measuring::default()
            };
            set_body(&app.window, "data-stats", None);
        }
    }

    app.frame += 1;
    for &id in selection.used.iter().chain(&needed) {
        app.last_used.insert(id, app.frame);
    }
    forget_unused(app);
    // The ground under the aircraft comes first, then the view.
    tiles::request(&app.terrain, needed.into_iter().chain(selection.fetch));

    app.flight = flight;
    // The control positions, for tests that drive the page: the
    // instruments show only some of them.
    if app.controls_shown != Some(flight.controls) {
        app.controls_shown = Some(flight.controls);
        if let (Some(body), Ok(controls)) = (
            app.window.document().and_then(|d| d.body()),
            serde_json::to_string(&flight.controls),
        ) {
            let _ = body.set_attribute("data-controls", &controls);
        }
    }
    app.hud.set("tiles", &selection.draws.len().to_string());
    if complete || !app.still {
        // With the picture complete, have its shading counted, once.
        let counting = settled && app.measuring.overdraw && app.renderer.counts_fragments();
        if counting && !app.measuring.asked {
            app.measuring.asked = true;
            if let Err(e) = app.renderer.count_fragments() {
                app.hud.set("status", &e);
            }
        }
        // With the picture settled, have the pixels asked for read, once.
        if settled && !app.measuring.probe.is_empty() && !app.measuring.probe_asked {
            app.measuring.probe_asked = true;
            if let Err(e) = app.renderer.probe(&app.measuring.probe) {
                app.hud.set("status", &e);
            }
        }
        let probe_view = (view.camera_pos, view.camera_rot, view.fov_y, view.sun.direction, view.moon.direction, app.exposure.ev100);
        let stats = app.renderer.render(&View {
            terrain: selection.draws,
            ev100: app.exposure.ev100,
            ..view
        });
        if let Some(luminances) = &stats.probed {
            let (width, height) = app.renderer.size();
            let reading = measure::probe(&app.measuring.probe, luminances, probe_view, width, height);
            set_body(&app.window, "data-probe", serde_json::to_string(&reading).ok().as_deref());
        }
        if let Some(reading) = stats.metered {
            app.exposure = render::metering::update(app.exposure, reading, dt, app.still);
        }
        // Nothing was drawn if the surface was not ready; keep the last counts.
        if !stats.passes.is_empty() {
            app.hud.set("triangles", &format!("{:.0}", stats.triangles() as f64 / 1000.0));
            app.hud.set("draws", &stats.draw_calls().to_string());
            app.hud.set("memory", &format!("{:.0}", stats.memory_bytes() as f64 / (1 << 20) as f64));
            if let Some(ms) = stats.gpu_ms() {
                let shown = hud::smooth(app.gpu_ms, ms);
                app.gpu_ms = Some(shown);
                app.hud.set("gpu-ms", &format!("{shown:.1}"));
            }
            if settled {
                let cpu_ms = clock(&app.window) - begun;
                measure(app, &stats, elapsed * 1000.0, cpu_ms, counting);
            }
        }
    }
    app.hud.show(&hud::readouts(&app.flight, &telemetry, waiting));
}

/// Tells the tools that measure the page what a frame of the complete
/// picture took: see `measure.rs`. `counting` says whether the count of
/// the scene's shading is to be waited for.
fn measure(app: &mut App, stats: &render::Stats, frame_ms: f64, cpu_ms: f64, counting: bool) {
    let measuring = &mut app.measuring;
    // The count is of the scene's pass, whose draws' coverage is not
    // known otherwise.
    if stats.draws.iter().any(|draw| draw.pass == perf::SCENE_PASS && draw.coverage.is_some()) {
        measuring.counted = Some(stats.draws.clone());
    }
    if counting && measuring.counted.is_none() {
        return;
    }
    let draws = measuring.counted.as_ref().unwrap_or(&stats.draws);
    let counts = measure::counts(app.renderer.backend(), app.renderer.size(), stats, draws);
    if !measuring.published {
        measuring.published = true;
        set_body(&app.window, "data-stats", serde_json::to_string(&counts).ok().as_deref());
    }
    // Time frames from here on, and say so once there are enough.
    let Some(frames) = measuring.frames else {
        return;
    };
    let bench = measuring.bench.take().unwrap_or_else(|| measure::Bench::new(frames));
    let bench = measure::record(bench, &measure::Frame { frame_ms, cpu_ms, stats });
    if bench.done(app.renderer.times_passes()) {
        let result = measure::result(&bench, counts).and_then(|result| serde_json::to_string(&result).ok());
        set_body(&app.window, "data-bench", result.as_deref());
        measuring.frames = None;
    } else {
        measuring.bench = Some(bench);
    }
}

/// How many frames a tile may go unused before it is dropped, and how
/// many tiles are kept regardless.
const KEEP_FRAMES: u64 = 600;
const KEEP_TILES: usize = 160;

/// Drops tiles, and their meshes, that have been of no use for a while.
fn forget_unused(app: &mut App) {
    let mut cache = app.terrain.borrow_mut();
    let loaded: Vec<TileId> = cache.tiles.loaded().collect();
    if loaded.len() <= KEEP_TILES {
        return;
    }
    for id in loaded {
        let idle = app.frame - app.last_used.get(&id).copied().unwrap_or(app.frame);
        if idle > KEEP_FRAMES {
            cache.tiles.remove(id);
            app.last_used.remove(&id);
            if app.meshes.remove(&id).is_some() {
                app.renderer.drop_tile(terrain_view::key(id));
            }
        }
    }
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
            if during_setup(app, &code) {
                event.prevent_default();
                return;
            }
            if !event.repeat() {
                if let Some(command) = input::key_command(&code) {
                    obey(app, command);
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

/// Takes a key for the gamepad setup, if one is under way and the key
/// is one of its own: Enter skips a step, Escape abandons the setup, and
/// Backspace or Delete abandons it and forgets the pad's saved layout.
fn during_setup(app: &mut App, code: &str) -> bool {
    if code == "Escape" && !app.setup_note.is_empty() {
        app.setup_note = "";
        return true;
    }
    let Some(setup) = app.setup.take() else {
        return false;
    };
    match code {
        "Escape" => {}
        "Backspace" | "Delete" => {
            gamepad::forget_layout(&app.window, &setup.id);
            app.saved.remove(&setup.id);
        }
        // Skipping the last step ends the setup; the next frame saves it.
        "Enter" | "NumpadEnter" => {
            let pad = app.raw_pads.iter().find(|pad| pad.index == setup.index && pad.id == setup.id);
            app.setup = pad.map(|pad| input::setup::skip(setup, pad));
        }
        _ => {
            app.setup = Some(setup);
            return false;
        }
    }
    true
}

/// Starts setting a gamepad up, or abandons the setup under way. The
/// pad is one whose layout is not known, if there is one, since that
/// one cannot fly without; otherwise the pad that flies. Of several,
/// the one that changed last.
fn set_up_pad(app: &mut App) {
    app.setup_note = "";
    if app.setup.take().is_some() {
        return;
    }
    let latest = |pads: &mut dyn Iterator<Item = &input::Pad>| {
        pads.max_by(|a, b| a.timestamp.total_cmp(&b.timestamp)).cloned()
    };
    let flying = app.pads.pad.as_ref().map(|pad| pad.index);
    let pad = latest(&mut app.raw_pads.iter().filter(|pad| app.pads.strangers.contains(&pad.id)))
        .or_else(|| app.raw_pads.iter().find(|pad| Some(pad.index) == flying).cloned())
        .or_else(|| latest(&mut app.raw_pads.iter()));
    match pad {
        Some(pad) => app.setup = Some(input::setup::begin(&pad)),
        None => {
            app.setup_note = "No gamepad to set up. Press a button on it, so that \
                              the browser shows it to the page, then M again. Esc closes this."
        }
    }
}

/// Carries out a command from a key or a gamepad button.
fn obey(app: &mut App, command: Command) {
    match command {
        Command::ToggleHelp => return toggle_help(&app.window),
        Command::SetUpPad => return set_up_pad(app),
        _ => {}
    }
    let cache = app.terrain.borrow();
    let flight = with_earth(&app.geoid, &cache.tiles, |earth| {
        flight::apply(&app.aircraft, earth, &app.site, &app.flight, command)
    });
    drop(cache);
    app.flight = flight;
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
    if changed(".wasm") || changed(".js") || changed(".html") || changed(".geoid") || changed("assets/sky/atmosphere.json") || changed("stars.bin") {
        reload::reload_page(&app.borrow().flight);
        return;
    }
    let app = app.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let mut notes = Vec::new();
        if changed("flight.json") {
            notes.push(match reload_aircraft(&app).await {
                Ok(()) => "aircraft reloaded".to_string(),
                Err(e) => e.as_string().unwrap_or_default(),
            });
        }
        if changed(".glb") {
            notes.push(match reload_model(&app).await {
                Ok(()) => "model reloaded".to_string(),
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
    let text = assets::load_text(assets::AIRCRAFT).await?;
    let aircraft = Aircraft::from_json(&text).map_err(error)?;
    let app = &mut *app.borrow_mut();
    app.visual = Visual::new(app.visual.model.clone(), &aircraft);
    app.aircraft = aircraft;
    Ok(())
}

/// Swaps in the aircraft's model. A model the renderer cannot take
/// leaves the current one in place.
#[cfg(feature = "hot_reload")]
async fn reload_model(app: &Shared) -> Result<(), JsValue> {
    let model = load_model().await?;
    let app = &mut *app.borrow_mut();
    app.renderer.set_model(&model).map_err(error)?;
    app.visual = Visual::new(model, &app.aircraft);
    Ok(())
}

#[cfg(feature = "hot_reload")]
async fn reload_shaders(app: &Shared) -> Result<(), JsValue> {
    let shaders = assets::shaders().await?;
    app.borrow_mut().renderer.set_shaders(&shaders).map_err(error)
}

async fn load_model() -> Result<model::Model, JsValue> {
    let file = assets::load_bytes(assets::MODEL).await?;
    model::load(&file).map_err(|e| error(format!("{}: {e}", assets::MODEL)))
}

/// The atmosphere as the renderer takes it.
fn render_atmosphere(a: &sky::atmosphere::Atmosphere) -> render::Atmosphere {
    let v = |x: [f64; 3]| glam::DVec3::from_array(x).as_vec3();
    render::Atmosphere {
        rayleigh_scattering: v(a.rayleigh_scattering),
        mie_scattering: v(a.mie_scattering),
        mie_extinction: v(a.mie_extinction),
        mie_g: a.mie_g as f32,
        ozone_absorption: v(a.ozone_absorption),
        scattered: v(a.scattered),
        top: a.top as f32,
        // The mean reflectance of land, about 0.15 in the visible
        // (bright deserts and snow aside): until the ground's own colour
        // is known under every point, the light it sends back up.
        ground_albedo: 0.15,
        density: a.density.iter().map(|d| v(*d)).collect(),
    }
}

/// The stars as the renderer takes them, where their proper motions
/// have taken them by `utc`.
fn render_stars(stars: &[sky::stars::Star], utc: f64) -> Vec<render::Star> {
    let j2000 = sky::time::utc(2000, 1, 1, 12, 0, 0.0);
    let years = ((utc - j2000) / (365.25 * sky::time::DAY)) as f32;
    stars
        .iter()
        .map(|s| render::Star {
            direction: s.at(years),
            illuminance: s.illuminance,
        })
        .collect()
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

    // Everything the first frame needs, asked for at once: on a slow
    // link the round trips would otherwise queue up behind each other.
    let ((text, model, shaders, geoid, terrain), (atmosphere, stars)) = futures_util::future::try_join(
        futures_util::future::try_join5(
            assets::load_text(assets::AIRCRAFT),
            load_model(),
            assets::shaders(),
            assets::load_bytes(assets::GEOID),
            tiles::open(),
        ),
        futures_util::future::try_join(assets::atmosphere(), assets::stars()),
    )
    .await?;
    let aircraft = Aircraft::from_json(&text).map_err(error)?;
    let visual = Visual::new(model, &aircraft);
    let geoid = Geoid::decode(&geoid).map_err(error)?;

    let start = start::parse(&window.location().search()?).map_err(error)?;
    let utc = start::utc(&start, js_sys::Date::now() / 1000.0);
    let (width, height) = start.pixels.unwrap_or_else(|| pixel_size(&window, &canvas));
    canvas.set_width(width);
    canvas.set_height(height);
    let renderer = Renderer::new(
        wgpu::SurfaceTarget::Canvas(canvas.clone()),
        width,
        height,
        &shaders,
        &visual.model,
        &render_atmosphere(&atmosphere),
        &render_stars(&stars, utc),
    )
    .await
    .map_err(error)?;

    show_page(&document);

    #[cfg(feature = "hot_reload")]
    let restored = reload::take_snapshot();
    #[cfg(not(feature = "hot_reload"))]
    let restored = None;

    // The ground under the runway has to be there before an aircraft can
    // be stood on it.
    let site = airport::site(&airport::KPAO);
    let (lat, lon) = start::place(&start, &site);
    tiles::load_at(&terrain, lat, lon).await?;
    let flight = restored.unwrap_or_else(|| {
        with_earth(&geoid, &terrain.borrow().tiles, |earth| {
            start::flight(&start, &aircraft, earth, &site, utc)
        })
    });
    if start.bare {
        if let Some(body) = document.body() {
            let _ = body.class_list().add_1("bare");
        }
    }
    let app = Rc::new(RefCell::new(App {
        flight,
        geoid,
        sun_illuminance: glam::DVec3::from_array(atmosphere.sun_illuminance).as_vec3(),
        terrain,
        meshes: HashMap::new(),
        last_used: HashMap::new(),
        frame: 0,
        site,
        window,
        canvas,
        aircraft,
        visual,
        keys: Keys::new(),
        pads: input::Tracking::default(),
        raw_pads: Vec::new(),
        saved: input::Saved::new(),
        looked_up: HashSet::new(),
        setup: None,
        setup_note: "",
        pad_readout: start.pad,
        controls_shown: None,
        renderer,
        hud: Hud::new(document),
        last_frame: None,
        frames: hud::FrameCounter::default(),
        settled: false,
        exposure: render::metering::Exposure::default(),
        field: None,
        still: start.still,
        pixels: start.pixels,
        gpu_ms: None,
        measuring: Measuring {
            overdraw: start.overdraw,
            frames: start.bench,
            probe: start.probe.clone(),
            ..Measuring::default()
        },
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
