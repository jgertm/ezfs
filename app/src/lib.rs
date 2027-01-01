//! The simulator: wires input, the simulation, the renderer and the HUD
//! together around one piece of state. In a browser's page, its entry
//! point (`start`); in a native program, the same simulator driven by
//! that program (`native`, native/). What differs between the two is in
//! `platform`.

// `serde_json::json!` goes one level deeper for each part of an entry, and
// `data-flight` has more entries than the default of 128 permits.
#![recursion_limit = "256"]

mod air_combat;
mod assets;
mod breaking;
mod nose_mark;
mod burning;
mod ending;
#[cfg(target_arch = "wasm32")]
mod audio;
#[cfg(all(not(target_arch = "wasm32"), not(stage)))]
#[path = "native/audio.rs"]
mod audio;
#[cfg(all(not(target_arch = "wasm32"), stage))]
#[path = "stage/audio.rs"]
mod audio;
#[cfg(target_arch = "wasm32")]
mod beacon;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native/beacon.rs"]
mod beacon;
#[cfg(target_arch = "wasm32")]
mod loading;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native/loading.rs"]
mod loading;
#[cfg(not(target_arch = "wasm32"))]
mod loading_lines;
#[cfg(target_arch = "wasm32")]
mod gamepad;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native/gamepad.rs"]
mod gamepad;
mod gate;
mod fetch;
mod fidelity;
#[cfg(target_arch = "wasm32")]
mod fullscreen;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native/fullscreen.rs"]
mod fullscreen;
#[cfg(all(target_arch = "wasm32", not(stage)))]
mod touch;
#[cfg(all(not(target_arch = "wasm32"), not(stage)))]
#[path = "native/touch.rs"]
mod touch;
#[cfg(stage)]
#[path = "stage/touch.rs"]
mod touch;
mod heightfield;
mod held;
mod hud;
pub mod instruments;
#[cfg(not(stage))]
mod pause;
#[cfg(stage)]
#[path = "stage/pause.rs"]
mod pause;
#[cfg(not(stage))]
mod cockpit_map;
#[cfg(stage)]
#[path = "stage/cockpit_map.rs"]
mod cockpit_map;
#[cfg(not(stage))]
mod map;
#[cfg(stage)]
#[path = "stage/map.rs"]
mod map;
mod readout;
mod tune;
mod bridges;
mod buildings;
mod reach;
#[cfg(not(stage))]
mod roam;
mod casters;
mod glowfield;
mod landmarks;
mod lights;
mod land;
mod roads;
mod measure;
mod credits;
#[cfg(not(stage))]
mod editors;
mod menus;
mod meshing;
mod mouse;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
mod platform;
#[cfg(target_arch = "wasm32")]
mod recover;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native/recover.rs"]
mod recover;
#[cfg(target_arch = "wasm32")]
mod resume;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native/resume.rs"]
mod resume;
mod recorded;
mod scene;
mod settings;
mod start;
#[cfg(not(stage))]
mod lesson;
#[cfg(stage)]
#[path = "stage/lesson.rs"]
mod lesson;
#[cfg(not(stage))]
mod tutorial;
mod tutorial_words;
#[cfg(stage)]
#[path = "stage/tutorial.rs"]
mod tutorial;
mod terrain_view;
mod tiles;
mod veil;
mod sea;
mod solids;
pub mod turn;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
#[cfg(target_arch = "wasm32")]
use web_sys::KeyboardEvent;

use platform::{Canvas, Window, clock, mark, pixel_size, set_body};

use session::airport::Site;
use session::flight::Flight;
use session::{airport, flight, teleport};
use hud::Hud;
use input::{Command, Inputs, Keys};
use render::{DrawStats, Renderer, View};
use scene::Visual;
use sim::{Aircraft, Earth};
use terrain::{Geoid, TileId, Tiles};
use tiles::SharedTiles;

/// Longest frame the simulation will try to catch up on, s. A tab that
/// was in the background resumes instead of fast-forwarding.
pub(crate) const MAX_FRAME: f64 = 0.1;

/// The clouds' noise (`assets::CLOUD_NOISE`), which a start under a
/// clear sky asks for once its picture is complete: still to ask for, asked
/// for with where it comes, or installed.
enum Noise {
    Absent,
    Asked(Rc<RefCell<Option<Result<Vec<u8>, String>>>>),
    /// It did not come, and why: only a sky with cloud needs it.
    Failed(String),
    There,
}

/// The highest ground there is above the ellipsoid, m, rounded up:
/// Everest, 8,849 m above sea level where that is 29 m below the
/// ellipsoid.
const HIGHEST_GROUND: f64 = 9000.0;

/// How far above the aircraft the camera may be, m, for the geoid's
/// tiles it wants (`sea::wanted`): the chase camera's, rounded up.
const SEA_ABOVE: f64 = 1000.0;

/// Whether the geoid has its tiles wherever this frame may ask for sea
/// level: about the flight to its horizon, and at the points a start
/// waits to be placed on. The tiles it has not are asked for; the rest
/// of the model is asked for once the picture is first complete.
fn sea_level_there(app: &mut App) -> bool {
    let at = sim::geodesy::from_ecef(app.flight.state.pos);
    let (lat, lon) = (at.lat.to_degrees(), at.lon.to_degrees());
    let mut wanted = sea::wanted(lat, lon, at.height + SEA_ABOVE);
    if places(app) {
        wanted.extend(places_at(app, &app.terrain.borrow().tiles).iter().flat_map(|&(lat, lon)| sea::wanted(lat, lon, 0.0)));
    }
    let flown = app.completed && !app.still && !app.driven && !app.flight.paused;
    app.sea.take(&mut app.geoid, flown);
    let there = app.sea.there(&mut app.geoid, &wanted);
    if app.completed {
        app.sea.rest(&app.geoid, lat, lon);
    }
    // How many of its tiles the geoid has, for tests.
    let tiles = app.geoid.tiles();
    if tiles != app.sea_tiles {
        app.sea_tiles = tiles;
        set_body(&app.window, "data-geoid-tiles", Some(&tiles.to_string()));
    }
    match there {
        Ok(there) => there,
        Err(e) => {
            stop(app, &e);
            false
        }
    }
}

/// Stops the page with the reason; ends the program.
fn stop(_app: &mut App, why: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        fatal(why);
        _app.stopped = true;
    }
    #[cfg(not(target_arch = "wasm32"))]
    panic!("{why}");
}

/// Why a flight that waits for its ground would wait for ever: a file of
/// the ground under it, or where it is to be placed, has failed.
fn ground_lost(app: &App, cache: &tiles::TileCache, at: &sim::Telemetry) -> Option<String> {
    let points = if places(app) { places_at(app, &cache.tiles) } else { vec![(at.lat.to_degrees(), at.lon.to_degrees())] };
    points.iter().find_map(|&(lat, lon)| cache.failure(lat, lon)).map(String::from)
}

/// Whether a frame now would fly the flight on the ground a frame then
/// had: sea level there, and the finest terrain under an aircraft below
/// `TERRAIN_NEEDED_BELOW` (`frame`'s `waiting`), with a margin. A
/// replay waits for it before a recorded frame that flew
/// (`native::Sim::replay`).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn ground_ready(app: &mut App) -> bool {
    if !sea_level_there(app) {
        return false;
    }
    let at = sim::geodesy::from_ecef(app.flight.state.pos);
    let (lat, lon) = (at.lat.to_degrees(), at.lon.to_degrees());
    let cache = app.terrain.borrow();
    cache.tiles.is_complete(lat, lon) || cache.tiles.height(lat, lon).is_some_and(|ground| at.height - ground > 2.0 * TERRAIN_NEEDED_BELOW)
}

/// How a flight is flown that a program repeats (`native::Sim::film`).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Film {
    /// Not so: a pilot's flight, or a page's.
    #[default]
    No,
    /// Each frame does all its work, however long it takes: its picture is
    /// the same each time.
    Exact,
    /// Each frame does as much as a pilot's does, to time it.
    Timed,
}

struct App {
    /// The geoid's tiles on their way (`sea_level_there`), and how many
    /// it had when `data-geoid-tiles` last said.
    sea: sea::Sea,
    sea_tiles: usize,
    /// The pause menu's map's tiles (`map`).
    map: map::Map,
    /// The map on the cockpit's display (`cockpit_map`).
    cockpit_map: cockpit_map::Display,
    /// No cloud is drawn or read before the noise is there, and a flight
    /// with cloud in its weather waits for it (`cloud_noise`).
    noise: Noise,
    window: Window,
    canvas: Canvas,
    /// The aircraft as loaded for the flight, and as its file describes
    /// it: see `set_loads`.
    aircraft: Aircraft,
    base: Aircraft,
    /// The aircraft the build provides, and which of them flies.
    entries: Vec<assets::Entry>,
    entry: usize,
    /// How the page was asked to start: where a new aircraft starts.
    start: start::Start,
    /// The star catalogue, for placing the stars again at a new date.
    stars: Vec<sky::stars::Star>,
    /// Whose work this is made from: what the Credits menu shows.
    credits: credits::Credits,
    /// The menu that is open, if one is: the flight is held meanwhile.
    pause: Option<pause::State>,
    /// The tutorial that runs, if one does (`session::tutorial`).
    tutorial: Option<session::tutorial::Run>,
    /// START chosen on the tutorial's intro, for the next frame.
    tutorial_chosen: bool,
    /// The pad's button that goes on pressed since a card came.
    tutorial_pressed: bool,
    /// What `data-tutorial` last said.
    tutorial_shown: String,
    /// The intro's row in focus: START, or SKIP.
    tutorial_focus: usize,
    /// Where the tutorial's rows and its prompt were
    /// last drawn, for a pointer.
    tutorial_hits: std::cell::RefCell<Vec<([f32; 4], tutorial::Hit)>>,
    /// The flight the player had before the tutorial started in it, for
    /// END TUTORIAL.
    tutorial_before: Option<tutorial::Before>,
    /// Whether this visit has the TUTORIAL prompt (`tutorial::offer`).
    tutorial_offer: bool,
    /// Until when, the page's seconds, the end's line shows.
    tutorial_end: Option<f64>,
    /// The fighter lesson that runs (`lesson`).
    lesson: lesson::State,
    /// What `data-flight` last said: see `frame`.
    flight_shown: String,
    /// A start made on the terrain that was loaded, to be made again on
    /// the finest once it has come: see `Placing`.
    placing: Option<Placing>,
    /// The start made on that terrain, a part solved each frame: see
    /// `place_again`.
    beginning: Option<flight::Beginning>,
    /// The round of Air Combat played, if one is, where its sight is, and
    /// where its display was last drawn, for a pointer (`air_combat`).
    combat: Option<::combat::Combat>,
    sight: Option<air_combat::Sight>,
    /// Where the last frame's camera was, and which way it looked, ECEF.
    gaze: Option<(glam::DVec3, glam::DVec3)>,
    /// The smoke and the bangs of an aircraft that breaks.
    burning: burning::Burning,
    combat_hits: RefCell<Vec<([f32; 4], air_combat::Hit)>>,
    combat_shown: Option<String>,
    /// Whether the last frame left the aircraft on its wheels.
    on_ground: bool,
    visual: Visual,
    geoid: Arc<Geoid>,
    /// The sun's illuminance at one astronomical unit outside the air,
    /// lx, as linear sRGB: from the atmosphere the build worked out.
    sun_illuminance: glam::Vec3,
    /// The air and ozone the build worked out, which the weather's
    /// haze joins: `render_atmosphere`.
    atmosphere: sky::atmosphere::Atmosphere,
    terrain: SharedTiles,
    /// The landmarks: the list, and the meshes in the renderer.
    landmarks: landmarks::Shared,
    /// The map's bridges: the tree of tiles, and those in the renderer.
    bridges: bridges::Shared,
    /// The ordinary buildings, likewise.
    buildings: buildings::Shared,
    /// What the aircraft can strike.
    solids: solids::Shared,
    /// The lights drawn as points: the landmarks' and the region's.
    lights: lights::Shared,
    /// The roads: their index, and the tables in the renderer.
    roads: roads::Shared,
    /// The land's colour: its index, and the tiles in the renderer.
    land: land::Shared,
    /// The bounds of every tile that has a mesh in the renderer.
    meshes: ids::KeyMap<TileId, terrain_view::Bounds>,
    /// The tiles whose meshes are made on other threads.
    meshes_aside: meshing::Aside,
    /// The tile that has its mesh and is not the renderer's yet, where
    /// the frame's thread makes them.
    half_meshed: Option<(TileId, render::TileMesh, terrain_view::Bounds)>,
    /// When each loaded tile was last of use, as a frame count.
    last_used: ids::KeyMap<TileId, u64>,
    frame: u64,
    /// The airport flights start at, and the runway they start from:
    /// its location indicator, its record, the end's designator and the
    /// runway laid out from it (`start::Chosen`).
    code: String,
    airport: airport::Airport,
    runway: String,
    site: Site,
    /// Palo Alto's runways, from its own file: the airport of a start
    /// that names none.
    home: airport::Airport,
    /// The airport that the tutorial lands at, and its runway.
    lands: tutorial::Lands,
    /// The index of airports, once it has been fetched, and whether it
    /// is being (`session::index`).
    index: Option<Rc<session::index::Index>>,
    index_asked: bool,
    /// Why the flight ended, once that is found (`ending::settle`).
    cause: Option<session::cause::Cause>,
    cause_asked: bool,
    /// The page itself, for work begun from a menu that finishes later.
    this: std::rc::Weak<RefCell<App>>,
    flight: Flight,
    keys: Keys,
    /// The touch controls, which make a gamepad of their own; none in
    /// the native program.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    touch: touch::Page,
    /// The mouse or trackpad as a yoke, which makes a gamepad of its own.
    mouse: mouse::Page,
    /// The gamepad that flies, this frame and the one before.
    pads: input::Tracking,
    /// Every gamepad as the browser reported it this frame.
    raw_pads: Vec<input::Pad>,
    /// The layouts the user has set up, of the pads seen so far, and the
    /// ids of the pads whose layout has been looked for in storage.
    saved: input::Saved,
    /// Each pad's tuning as stored for it (`gamepad::saved_tuning`), by
    /// its id; the address's tuning, if it has one, is in place of all
    /// of them (`start.settings.tuning`).
    tunings: input::tuning::Tunings,
    /// When RESET ALL began to be held (`tune::hold`), ms.
    tune_hold: Option<f64>,
    looked_up: HashSet<String>,
    /// The gamepad setup, while one is under way, and what the page
    /// says in its place when it could not begin.
    setup: Option<input::Setup>,
    setup_note: &'static str,
    /// Show every gamepad as the browser reports it.
    pad_readout: bool,
    /// The engine's sound: `audio`.
    audio: audio::Audio,
    /// The controls as last written to the page: see `frame`.
    controls_shown: Option<sim::Controls>,
    /// In a box: the start moves an `App` on the stack.
    renderer: Box<Renderer>,
    hud: Hud,
    /// What the help table shown was made for, and whether for a helicopter:
    /// only another makes it anew.
    helped: Option<(input::Duty, Option<input::device::Own>, bool)>,
    last_frame: Option<f64>,
    /// Whether the frame rate shown counts the frames the GPU has
    /// finished (`animate`), not the frames drawn (`frame`).
    counts_drawn: bool,
    frames: hud::FrameCounter,
    /// Every frame the panel's rate has counted since the page began:
    /// what the telemetry's records add up to (`beacon::expose`).
    counted: u64,
    /// Whether the flight is kept across a reload of the page, and when
    /// it was last written (`resume`).
    keeps_flight: bool,
    kept_at: f64,
    /// Whether the renderer has stopped drawing (`recover`), the
    /// recovery this start is, if it is one, the memory it keeps to, and
    /// the most its picture may be for that (`render::memory::Plan`).
    stopped: bool,
    /// The target bytes last shown (`data-targets`).
    targets_shown: u64,
    /// What the last frame held, all its counts (`Stats::memory_bytes`).
    counted_bytes: u64,
    /// The terrain tiles the device's memory leaves room for, and when
    /// that was last judged (`render::memory::tile_cap`).
    keep_tiles: usize,
    tiles_judged: f64,
    recovery: Option<recover::Recovery>,
    budget: Option<u64>,
    most: f32,
    /// Whether the page has been told that the picture is complete.
    settled: bool,
    /// Whether the picture has been complete yet, for the page's marks.
    completed: bool,
    /// The parts that the last frame's picture still waited for, each by
    /// its name; empty for a part that is there (`native::Sim::unfinished`).
    lacks: [&'static str; 16],
    /// Whether the flight has been ready to begin (`READY_REACH`).
    ready: bool,
    /// Whether its picture has been shown since: marked `ezfs:ready`, when
    /// the loading screen goes.
    shown: bool,
    /// Whether the terrain has been complete since the page or the
    /// scene started: marked `ezfs:terrain` the first time.
    terrain_completed: bool,
    /// Whether a scene has just been set in the page (`rescene`) and
    /// not yet drawn: its first frame lets go of the scene before's.
    rescened: bool,
    /// The print (`resting`) of the still picture last drawn, and how
    /// many frames in a row have had it.
    rested: Option<(u64, u32)>,
    /// The frames given to the GPU and not yet drawn.
    drawing: Vec<InFlight>,
    /// Chooses the render scale, the detail and the rate, for a flight
    /// without `scale` set (`fidelity`).
    fidelity: Option<fidelity::Fidelity>,
    /// The survey the page steps through (`survey`), if asked for.
    survey: Option<Survey>,
    /// When the last frame was given to the GPU, ms on the browser's
    /// clock, how many it has finished since `animate` last counted
    /// them, and whether the last call rendered one.
    given: f64,
    finished: u32,
    rendered: bool,
    /// The picture goes to no screen (`render::NativeTarget::Null`):
    /// once it is settled, only one frame in `UNSEEN_EVERY` is drawn,
    /// and the others fly, as a frame the display is behind with does.
    unseen: bool,
    /// The frames given stay on the GPU, done or not, for a test of a
    /// GPU behind the display (`native::Sim::hold_frames`).
    frames_held: bool,
    /// The display's rate, Hz, where the program knows it
    /// (`fidelity::Fidelity::display`).
    display: Option<f64>,
    /// The display rates the program can set, Hz (`render::scale::Input::Modes`):
    /// none where it cannot.
    modes: Vec<f64>,
    /// Where the heightfield for the terrain's shadows was made around,
    /// whether the terrain was complete then, and the wind its fetch was
    /// worked out for.
    field: Option<(glam::DVec3, bool, glam::DVec3)>,
    /// The heightfield itself, which the marine layer's reach is worked
    /// out over; that reach, and the marine layer it was worked out
    /// for: see `marine`.
    heightfield: Option<render::Heightfield>,
    marine: Option<clouds::marine::MarineMap>,
    marine_for: Option<clouds::Marine>,
    /// What `data-clouds` last said.
    clouds_shown: String,
    /// How hard it rained at the camera in the last frame, mm/h, for the
    /// sound of the next.
    rain: f64,
    /// The glow field, on the heightfield's plane.
    glow: Option<glowfield::Field>,
    /// The next heightfield as a flight makes it over several frames,
    /// and whether the terrain was complete when it began.
    field_building: Option<(heightfield::Building, bool)>,
    /// Whether a heightfield has been made of the scene's whole terrain.
    field_whole: bool,
    /// The camera's exposure, which follows the scene's light.
    exposure: render::metering::Exposure,
    /// The renderer's number for the first frame of the picture as it
    /// is now: the meter's readings of earlier frames are of another
    /// picture, and are not used (`Metered::frame`).
    picture_from: u64,
    /// The first frame of this scene: since a cut (`repicture`) or a
    /// scene set in the page. A flight's exposure follows every reading
    /// from here on, of a picture that is still filling in as well.
    scene_from: u64,
    /// Draw nothing until the picture is complete.
    still: bool,
    /// The flight moves only when asked, by this many seconds a step:
    /// see `steps_left`.
    stepped: Option<f64>,
    /// Whether the last frame held the flight: ground not yet there, a
    /// place being found, or clouds without their noise. A session
    /// record keeps it (`native::Sim::record_frame`).
    waited: bool,
    /// A replay's frame holds the flight as the recorded frame did,
    /// whatever is loaded (`native::Sim::replay`).
    replay_waiting: Option<bool>,
    /// A replay holds the flight while the page loads, between recorded
    /// frames: as a pause does, and without the ground's wait.
    replay_hold: bool,
    /// A replay for pictures draws a frame where the recorded frame gave
    /// one, and no other: whether this one did (`native::Sim::replay_frame`).
    /// Which frames a flight draws follows the GPU's pace, not the record.
    replay_gave: Option<bool>,
    /// The flight is flown for a video or for its frame times, from the
    /// same start each time (`native::Sim::film`).
    film: Film,
    /// What the last frame of a timed flight drew (`native::Lap::draws`).
    film_draws: Vec<render::DrawStats>,
    /// Each frame's exposure where the page fixes it (`shutter`), s.
    shutter: Option<f64>,
    /// The exposure stays where it first settles, and whether it has.
    hold_exposure: bool,
    /// The detail drawn, as it eases to `detail_to`: `Start::detail`, by
    /// the fidelity's rung (`render::scale::eased`).
    detail: f64,
    detail_to: f64,
    /// The factor the buildings are chosen by past `detail`: the
    /// address's, else the fidelity's (`render::scale`, "Reach"), as it
    /// eases to `reach_to`.
    reach: f64,
    reach_to: f64,
    /// The cost of each step of the reach, as measured so far.
    gauge: reach::Gauge,
    exposure_held: bool,
    /// `Start::freeze`, until done.
    freeze: Option<f64>,
    /// How many times the picture was started again (`redrawn`).
    redrawn: u64,
    /// The aircraft flown is not drawn.
    hide_aircraft: bool,
    /// What the last frame drawn took on the page's clock, ms, step by
    /// step, the renderer's own among them (`ezfsCpuLaps`).
    cpu_laps: Vec<(&'static str, f64)>,
    /// With `telemetry`, what is sent to the server (`beacon`).
    telemetry: Option<beacon::Sender>,
    /// The triangles of the buildings the last frame selected, by level
    /// (`perf::Counts::buildings`).
    buildings_drawn: std::collections::BTreeMap<u8, u64>,
    /// How many landmarks of the list have been given the window
    /// luminance of the buildings about them (`set_landmark_window`).
    windows_told: usize,
    /// How many landmarks' roadway lamps waited for their landmark, and
    /// how many landmarks there were, when they were last sought there.
    decks_sought: (usize, usize),
    /// Where the terrain's triangles the last frame drew are
    /// (`terrain_view::tally`).
    terrain_drawn: std::collections::BTreeMap<String, u64>,
    /// The chunks and triangles of pavement drawn, by airport and level:
    /// for the counts.
    pavement_drawn: std::collections::BTreeMap<String, u64>,
    /// Frames are drawn when asked for: see `animate`.
    driven: bool,
    /// The canvas's size in device pixels, where the page's address
    /// fixes it. Otherwise it follows the window.
    pixels: Option<(u32, u32)>,
    /// The GPU time shown on the HUD, ms.
    gpu_ms: Option<f64>,
    /// The GPU time of each pass of the latest frame timed, ms, by the
    /// pass's name: for a native frame log (`native::Sim::pass_gpu_ms`).
    pass_gpu_ms: Vec<(&'static str, f64)>,
    /// The page's own time for the last frame drawn and the GPU's time
    /// of the latest frame timed, ms: for a native frame log where no
    /// fidelity measures them (`native::Sim::frame_ms`).
    frame_ms: (f64, Option<f64>),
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
    /// Pixels to read, and whether they have been asked for.
    probe: Vec<(u32, u32)>,
    probe_asked: bool,
    /// Whether `data-probe` is set.
    probe_read: bool,
}

type Shared = Rc<RefCell<App>>;

/// An earth's weather and the time (`Earth::utc`).
type Air = (sim::atmosphere::Weather, Option<f64>);

/// The air a flight is in.
pub(crate) fn air(flight: &flight::Flight) -> Air {
    (flight.weather, Some(flight.utc))
}

/// Runs `f` with the earth as it is currently known: the ground from the
/// terrain tiles that are loaded, and the sea where none is, in `air`.
fn with_earth<R>(geoid: &Geoid, tiles: &Tiles, air: Air, f: impl FnOnce(&Earth) -> R) -> R {
    with_solids(geoid, tiles, air, None, &|_, _| false, &[], false, f)
}

/// `with_earth` for a start that is made again once its ground has come
/// (`Placing`), where the geoid's tile may not have come either: sea
/// level is then taken as the ellipsoid, and the start made again has
/// the real one. Nothing is flown or drawn between (`sea_level_there`).
pub(crate) fn with_earth_for_now<R>(geoid: &Geoid, tiles: &Tiles, air: Air, f: impl FnOnce(&Earth) -> R) -> R {
    let sea_level = |lat: f64, lon: f64| geoid.height_if_there(lat.to_degrees(), lon.to_degrees()).unwrap_or(0.0);
    let ground = |lat: f64, lon: f64| tiles.height(lat.to_degrees(), lon.to_degrees()).unwrap_or_else(|| sea_level(lat, lon));
    f(&Earth { ground: &ground, sea_level: &sea_level, weather: air.0, utc: air.1, ..Earth::SMOOTH })
}

/// `with_earth`, with its `water` and what stands on it (`sim::solid`). `breaks`: whether the
/// aircraft strikes that and can break; the cameras heed it in any flight.
fn with_solids<R>(geoid: &Geoid, tiles: &Tiles, air: Air, marine: Option<&clouds::marine::MarineMap>, water: sim::earth::Extent, stands: &[std::sync::Arc<sim::solid::Solid>], breaks: bool, f: impl FnOnce(&Earth) -> R) -> R {
    let sea_level = |lat: f64, lon: f64| geoid.height(lat.to_degrees(), lon.to_degrees());
    let ground = |lat: f64, lon: f64| {
        tiles
            .height(lat.to_degrees(), lon.to_degrees())
            .unwrap_or_else(|| sea_level(lat, lon))
    };
    f(&Earth {
        ground: &ground,
        water,
        sea_level: &sea_level,
        weather: air.0,
        utc: air.1,
        marine,
        solids: if breaks { stands } else { &[] },
        stands,
        loads_break: breaks,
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

/// The share of a frame's time that meshing terrain may take, beyond its
/// first tile, while the flight moves.
const MESHING_SHARE: f64 = 0.25;

/// An error's words.
#[cfg(target_arch = "wasm32")]
fn said(e: &platform::Error) -> String {
    e.as_string().unwrap_or_else(|| format!("{e:?}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn said(e: &platform::Error) -> String {
    e.clone()
}

fn error(e: impl ToString) -> platform::Error {
    platform::error(e)
}

/// The build of this page as `perf::Build` has it, from //app:app_wasm.
const BUILD: &str = concat!(
    r#"{"compilation_mode":""#,
    env!("EZFS_COMPILATION_MODE"),
    r#"","opt_level":""#,
    env!("EZFS_OPT_LEVEL"),
    r#"","wasm_opt":"#,
    env!("EZFS_WASM_OPT"),
    r#","hot_reload":false}"#
);

/// How many steps a flight that moves only on request has still to
/// take: the body's `data-steps`. A frame takes one of them, moving the
/// flight by the step's length, and `took_step` then counts one less; a
/// frame in which the flight waits for the ground under it takes none.
/// A test that flies the page asks for a step and waits for the count
/// to reach 0, so that it sees every step, however fast frames are
/// drawn and however slowly the test itself is running.
fn steps_left(window: &Window) -> u32 {
    platform::body(window, "data-steps").and_then(|steps| steps.parse().ok()).unwrap_or(0)
}

fn took_step(window: &Window, left: u32) {
    set_body(window, "data-steps", Some(&left.saturating_sub(1).to_string()));
}

/// The steps of a survey (`survey`): a name, which telemetry labels its
/// seconds with, and the settings it draws with (`start::parse`), each
/// splitting off a part of a frame's time. The view is held; each step is
/// drawn for a while and then timed for a while (`start::Start::survey`:
/// 1.5 s and 3.5), so that each has whole seconds of telemetry of its
/// own. `a2c=off` remakes
/// the pipelines, which takes seconds on some machines, and goes last
/// but one, before the plain picture again, which says how far the rest
/// drifted.
pub const SURVEY: [(&str, &str); 35] = [
    ("plain", "scale=off"),
    ("scale=0.5", "scale=0.5"),
    ("water=flat", "scale=off&water=flat"),
    ("waves=off", "scale=off&waves=off"),
    ("terrain=flat", "scale=off&terrain=flat"),
    ("terrain=off", "scale=off&terrain=off"),
    // The terrain's shading, part by part: its mottling, the aircraft's
    // lights on it, and the roads' segments (their far field kept).
    ("mottle=off", "scale=off&mottle=off"),
    ("spot=off", "scale=off&spot=off"),
    ("roads=far", "scale=off&roads=far"),
    ("roads=matt", "scale=off&roads=matt"),
    ("roads=off", "scale=off&roads=off"),
    ("pavement=off", "scale=off&pavement=off"),
    ("landmarks=off", "scale=off&landmarks=off"),
    ("buildings=hidden", "scale=off&buildings=hidden"),
    ("decks=off", "scale=off&decks=off"),
    ("lamps=off", "scale=off&lamps=off"),
    ("casters=off", "scale=off&casters=off"),
    ("shadows=off", "scale=off&shadows=off"),
    // Each of the four shadows looked up, alone.
    ("shadow=no-hills", "scale=off&shadow=no-hills"),
    ("shadow=no-aircraft", "scale=off&shadow=no-aircraft"),
    ("shadow=no-landmarks", "scale=off&shadow=no-landmarks"),
    ("shadow=no-clouds", "scale=off&shadow=no-clouds"),
    // What the night adds, part by part: the land's points, the street
    // lights' pools, the buildings' lit windows. Nothing by day.
    ("night=no-points", "scale=off&night=no-points"),
    ("night=no-pools", "scale=off&night=no-pools"),
    ("night=no-windows", "scale=off&night=no-windows"),
    ("aerial=off", "scale=off&aerial=off"),
    ("glare=off", "scale=off&glare=off"),
    ("tables=off", "scale=off&tables=off"),
    ("meter=off", "scale=off&meter=off"),
    ("all off", "scale=off&terrain=off&pavement=off&landmarks=off&buildings=hidden&decks=off&lamps=off&casters=off&glare=off&tables=off&meter=off"),
    ("all off, scale=0.5", "scale=0.5&terrain=off&pavement=off&landmarks=off&buildings=hidden&decks=off&lamps=off&casters=off&glare=off&tables=off&meter=off"),
    ("pavement=flat", "scale=off&pavement=flat"),
    ("pavement=nopaint", "scale=off&pavement=nopaint"),
    ("a2c=off", "scale=off&a2c=off"),
    ("plain again", "scale=off"),
];
/// Where a survey is: the step drawn and since when, ms; None before the
/// first, once the picture is complete.
struct Survey {
    /// The steps of `SURVEY` to take, in order, and which of them is
    /// drawn and since when, ms.
    order: Vec<usize>,
    step: Option<(usize, f64)>,
    done: bool,
    now: f64,
    settle: f64,
    span: f64,
    /// How long the step drawn now is drawn before it is timed: `settle`,
    /// and a second more for one that made pipelines again, which the
    /// browser compiles as they are first drawn with.
    settling: f64,
    /// Each frame given to the GPU while a step was timed, by the number
    /// the renderer gave it, with the step's name: its GPU time, which
    /// arrives seconds later at a frame a second, is that step's. Until
    /// 2026-11-30 a time was labelled with the step drawn when it
    /// arrived, and at a heavy view each step had its neighbour's.
    submitted: std::collections::BTreeMap<u64, &'static str>,
    /// The GPU times of the step being timed that have arrived.
    arrived: u32,
    /// Those frames' times, labelled with the step: its own record when
    /// the next step is drawn (`beacon::send_step`).
    step_tally: telemetry::Tally,
    /// Before the first step: the plain picture's last frame times, ms,
    /// to start when they are steady; and when the picture was first
    /// complete, ms.
    steady: std::collections::VecDeque<f64>,
    complete_at: Option<f64>,
}

/// Frames of a step whose GPU times must have arrived before the next
/// step is drawn: a step at a view of a second a frame is held so long.
const SURVEY_FRAMES: u32 = 3;

impl Survey {
    /// The step being timed now, if one is.
    fn timing(&self) -> Option<&'static str> {
        let (step, since) = self.step?;
        (!self.done && self.now - since >= self.settling).then(|| SURVEY[self.order[step]].0)
    }

    /// Whether the plain picture's frame time is steady: its last five
    /// within 3% of each other, or half a millisecond (a frame of 1.5 ms
    /// on an RTX 3060 jitters by more than 3%); or, so that a survey
    /// always starts, ten seconds after the picture was complete.
    fn is_steady(&self, complete_for: f64) -> bool {
        let lo = self.steady.iter().cloned().fold(f64::INFINITY, f64::min);
        let hi = self.steady.iter().cloned().fold(0.0, f64::max);
        (self.steady.len() >= 5 && hi - lo <= (lo * 0.03).max(0.5)) || complete_for > 10_000.0
    }
}

/// Moves a survey on: once the picture is complete, holds the flight and
/// draws each step in turn, and says where it is in the panel.
fn survey(app: &mut App, now: f64) {
    let Some(survey) = app.survey.as_mut() else { return };
    survey.now = now;
    if survey.done || !app.completed {
        return;
    }
    let complete_for = now - *survey.complete_at.get_or_insert(now);
    let next = match survey.step {
        // The first step once the plain picture's time is steady.
        None if survey.is_steady(complete_for) => Some(0),
        None => None,
        Some((step, since)) if now - since >= survey.settling + survey.span && survey.arrived >= SURVEY_FRAMES => Some(step + 1),
        _ => None,
    };
    let Some(step) = next else { return };
    // The step timed until now, as a record of its own.
    if let Some((_, since)) = survey.step {
        let tally = std::mem::take(&mut survey.step_tally);
        let seconds = (now - since - survey.settling).max(0.0) / 1000.0;
        crate::beacon::send_step(app, &tally, seconds);
    }
    let Some(survey) = app.survey.as_mut() else { return };
    app.flight.paused = true;
    app.fidelity = None;
    let window = app.window.clone();
    let word = |text: &str| platform::set_text(&window, "telemetry", text);
    if step == survey.order.len() {
        survey.done = true;
        survey.step = None;
        let _ = app.renderer.set_tuning(render::Tuning::default());
        app.renderer.set_scale(app.most);
        word("telemetry · survey done");
        set_body(&app.window, "data-survey", Some("done"));
        return;
    }
    let (name, query) = SURVEY[survey.order[step]];
    let settings = start::parse(query).expect("a survey's step is a page's settings");
    survey.settling = match app.renderer.set_tuning(settings.tuning) {
        Ok(true) => survey.settle + 1000.0,
        Ok(false) => survey.settle,
        Err(e) => {
            app.hud.set("status", &e);
            survey.settle
        }
    };
    app.renderer.set_scale(settings.scale.unwrap_or(app.most));
    // Timed from when it is set, after anything it remade.
    survey.step = Some((step, clock(&app.window)));
    survey.arrived = 0;
    word(&format!("telemetry · survey {} of {}: {name}", step + 1, survey.order.len()));
    set_body(&app.window, "data-survey", Some(name));
}

/// A frame given to the GPU: when, the page's own time for it, ms, and
/// when the GPU said it had drawn it (`Renderer::on_drawn`), the times ms
/// as f64 bits, 0 until then. From the two, the delay between a frame's
/// submission and its work done, which telemetry reports: a browser that
/// holds the work back shows there.
struct InFlight {
    given: std::sync::Arc<std::sync::atomic::AtomicU64>,
    cpu: f64,
    done: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

/// The page's fidelity for a flight started with `start` on `renderer`:
/// none for a still picture, a page whose frames are asked for, a
/// survey, or a scale the address holds. Its buildings reach out past
/// full detail only with the GPU's time measured (`render::scale`,
/// "Reach"); on a device with a memory budget too, since their cost
/// is held to what a city's is (`reach`).
fn fidelity_for(start: &start::Start, renderer: &Renderer, size: (u32, u32), ratio: f64, now: f64, most: f32) -> Option<fidelity::Fidelity> {
    let far = renderer.times_passes() && start.reach.is_none();
    chooses_fidelity(start)
        .then(|| fidelity::Fidelity::new(now, size, ratio, &adapter_name(renderer), start.detail, start.slow, start.fed, most, start.favoured, far))
}

/// The scale a flight is first drawn at, its targets made at it: the
/// address's, or the fidelity's first level where it chooses, within the
/// device's plan (a level saved for this adapter may move it at the
/// first frame); else the most the plan allows, the full size where
/// there is no budget.
fn first_scale(start: &start::Start, size: (u32, u32), ratio: f64, most: f32) -> f32 {
    start.scale.unwrap_or(if chooses_fidelity(start) { fidelity::capped(render::scale::bounds(size, ratio), most, start.favoured, false).start } else { most })
}

/// The most canvas pixels to a CSS pixel on a device with a memory
/// budget: a phone's three make a canvas of 28 MiB in the browser's
/// textures (1170 by 2097, three of it), two 12.5.
const CANVAS_RATIO: f64 = 2.0;

/// Whether a flight started with `start` chooses its own fidelity.
fn chooses_fidelity(start: &start::Start) -> bool {
    start.scale.is_none() && !start.still && !start.driven && start.survey.is_none()
}

impl start::Start {
    /// Whether a pilot's flight started so may draw its buildings in
    /// the order that the GPU's times choose (`render::Tuning::depth_timed`):
    /// one that chooses its fidelity, its order not said.
    pub fn times_order(&self) -> bool {
        chooses_fidelity(self) && !self.order_fixed
    }
}

/// The adapter as WebGPU describes it, for what a level is saved under.
fn adapter_name(renderer: &Renderer) -> String {
    let info = renderer.adapter_info();
    format!("{} {:x}:{:x} {:?} {}", info.name, info.vendor, info.device, info.backend, info.driver)
}

impl InFlight {
    /// When it was given and when it was done, once it is.
    fn done(&self) -> Option<(f64, f64)> {
        let [given, done] = [&self.given, &self.done].map(|at| at.load(std::sync::atomic::Ordering::Acquire));
        (done != 0).then(|| (f64::from_bits(given), f64::from_bits(done)))
    }
}

/// Draws a frame, and says whether its picture is one a film of the
/// page would keep: complete and settled, with no step that was asked
/// for still to take.
/// How far from the camera everything the picture wants must be drawn
/// for the flight to be ready to begin, m: the runway and what stands
/// about it, the ground the aircraft first flies over.
const READY_REACH: f64 = 3000.0;

/// Whether a terrain tile comes within `READY_REACH` of the camera.
fn tile_near(camera: glam::DVec3, t: &TileId) -> bool {
    let at = sim::geodesy::from_ecef(camera);
    let (lat, lon) = (at.lat.to_degrees().clamp(t.south(), t.south() + t.size()), at.lon.to_degrees().clamp(t.west(), t.west() + t.size()));
    (sim::geodesy::to_ecef(sim::geodesy::Geodetic::from_degrees(lat, lon, at.height)) - camera).length() < READY_REACH
}

/// Whether a landmark's box comes within `READY_REACH` of the camera.
fn landmark_near(index: &landmark::index::Index, camera: glam::DVec3, n: usize) -> bool {
    index.landmarks[n].distance(camera) < READY_REACH
}

/// Whether a cell of the landmarks' list comes within `READY_REACH`.
fn cell_near(index: &landmark::index::Index, camera: glam::DVec3, c: u32) -> bool {
    let cell = &index.cells[c as usize];
    (glam::DVec3::from_array(cell.centre) - camera).length() - cell.radius < READY_REACH
}

/// How many frames a picture that goes to no screen is drawn once in.
const UNSEEN_EVERY: u64 = 20;

/// Whether this frame of a picture that goes to no screen is one that
/// is not drawn: the picture settled and nothing asked of the picture
/// (`still`, `driven`).
fn unseen_now(app: &App) -> bool {
    app.unseen && app.settled && !app.still && !app.driven && app.frame as u64 % UNSEEN_EVERY != 0
}

/// What the cockpit's displays show of the autopilot and the autothrottle.
fn automatics_shown(flight: &session::flight::Flight, t: &sim::Telemetry) -> instruments::Automatics {
    use session::autothrottle::Speed;
    use session::panel::{self, Vertical};
    let (ap, engaged) = (&flight.autopilot, flight.autothrottle.engaged());
    let thrust = match panel::thrust(flight) {
        _ if !engaged => "",
        "climb" => "CLB",
        "idle" => "IDLE",
        _ => "SPD",
    };
    let vertical = panel::vertical(flight);
    let held = (engaged || ap.engaged && vertical == Vertical::Flc).then(|| panel::speed(flight)).flatten();
    instruments::Automatics {
        modes: if ap.engaged { [thrust, panel::lateral(flight).name(), if ap.capture.is_some() { "ALT CAP" } else { vertical.name() }] } else { [thrust, "", ""] },
        armed: if ap.engaged && ap.changing.is_some() && ap.armed && ap.capture.is_none() && vertical != Vertical::Vnav { "ALT" } else { "" },
        short: ap.engaged && ap.short.is_some(),
        speed: held.map(|v| match v {
            Speed::Ias(v) => v,
            // The same air makes of it.
            Speed::Mach(m) => t.ias * m / t.mach.max(0.01),
        }),
        altitude: panel::altitude(ap).filter(|_| ap.engaged && vertical != Vertical::Vnav),
        heading: ap.heading.filter(|_| ap.engaged && !flight.fms.engaged),
    }
}

/// Whether a frame may take the time that it needs: its picture is to be
/// complete, and no flight waits for it.
fn in_no_hurry(app: &App, paused: bool) -> bool {
    paused || app.driven || app.still || !app.completed || app.film == Film::Exact
}

fn frame(app: &mut App, now: f64) -> bool {
    // The page's watchdog (web/page.html) hears that the loop runs.
    #[cfg(target_arch = "wasm32")]
    let _ = js_sys::Reflect::set(&app.window, &"ezfsBeat".into(), &now.into());
    // A renderer that has stopped drawing draws nothing more: the page
    // starts again with less, or ends (`recover`).
    if app.stopped {
        #[cfg(target_arch = "wasm32")]
        app.audio.stop();
        return false;
    }
    if let Some(failure) = app.renderer.failure() {
        recover::stopped(app, failure);
        return false;
    }
    // Held until the flight is flown below.
    app.waited = true;
    // Sea level is not there where this frame would ask for it: its
    // tiles are asked for, and nothing is flown or drawn without them.
    if !sea_level_there(app) {
        app.last_frame = Some(now);
        return false;
    }
    map::want(app);
    app.flight.actions.map = cockpit_map::style(app).is_some();
    // A test's lost device (`lose`): once three frames are drawn.
    if app.renderer.frame() == 3 && app.start.lose.is_some_and(|lose| lose.now(app.recovery.is_some())) {
        app.renderer.lose_device();
    }
    let window = app.window.clone();
    let clock_of = move || clock(&window);
    let mut laps = render::Laps::new(Some(&clock_of));
    let elapsed = app.last_frame.map_or(0.0, |last| (now - last) / 1000.0);
    let steps = app.stepped.map(|_| steps_left(&app.window));
    let dt = match (app.stepped, steps) {
        (Some(step), Some(1..)) => step,
        (Some(_), _) => 0.0,
        (None, _) => elapsed.clamp(0.0, MAX_FRAME),
    };
    app.last_frame = Some(now);
    // What each frame's picture is the average of, as an eye or a camera
    // sees it (a turning propeller blurs over it): the time the frame is
    // shown for, which is the time since the last; a still's a sixtieth,
    // and a stepped page's its step, so that what they draw is the same
    // on any machine; or what the page is told.
    let exposure = app.shutter.unwrap_or(match app.stepped {
        Some(step) => step,
        None if app.still => 1.0 / 60.0,
        None => elapsed.clamp(1.0 / 240.0, 1.0 / 24.0),
    });
    if let Some(sender) = &mut app.telemetry {
        sender.tally.step(dt, elapsed);
    }

    // Where the page draws by the browser's calls, the frames counted
    // are those the GPU has finished: `animate` counts them.
    let (frames, rate) = if app.counts_drawn { (app.frames, None) } else { hud::count_frame(app.frames, elapsed) };
    app.frames = frames;
    if let Some(rate) = rate {
        app.hud.set("fps", &format!("{rate:.0}"));
        app.hud.set("frame-ms", &format!("{:.1}", 1000.0 / rate));
    }

    laps.lap("hud");
    let size = app.renderer.fitted(app.pixels.unwrap_or_else(|| pixel_size(&app.window, &app.canvas)));
    if size != app.renderer.size() {
        platform::size_canvas(&app.canvas, size);
        app.renderer.resize(size.0, size.1);
    }
    // The fidelity: told of the tick, and its level drawn at.
    if app.fidelity.is_some() {
        let (ratio, adapter, measuring) = (platform::pixel_ratio(&app.window), adapter_name(&app.renderer), app.completed);
        let fidelity = app.fidelity.as_mut().expect("checked above");
        fidelity.display = app.display;
        fidelity.modes(&app.modes);
        fidelity.tick(now, size, ratio, &adapter, measuring);
        if let Some(level) = fidelity.changed(now) {
            app.renderer.set_scale(level.scale);
            app.detail_to = fidelity.detail(&level);
            app.reach_to = app.start.reach.unwrap_or(1.0) * level.reach();
            set_body(&app.window, "data-fidelity", Some(&fidelity.describe()));
            set_body(&app.window, "data-level", Some(&fidelity.line()));
            let (width, height) = app.renderer.picture_size();
            set_body(&app.window, "data-picture", Some(&format!("{width}x{height}")));
        }
        // A picture not yet shown has nothing to ease from.
        let shown = app.completed && !app.still;
        let eased = |from, to| if shown { render::scale::eased(from, to, elapsed) } else { to };
        (app.detail, app.reach) = (eased(app.detail, app.detail_to), eased(app.reach, app.reach_to));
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
    // View is also calibrated, so reserve only chords, not the View press.
    let setup_shortcut = app.setup.as_ref().and_then(|setup| {
        let mapped = |pads: &[input::Pad]| pads.iter().find(|p| p.id == setup.id && p.index == setup.index)
            .and_then(|p| input::gamepad::standardise(p, &app.saved).map(|(p, _)| p));
        let now = mapped(&raw)?;
        let before = mapped(&app.raw_pads)?;
        if !input::throttle::down(Some(&now), 8) { return None; }
        [(0, "Enter"), (1, "Escape"), (2, "Backspace")].into_iter().find_map(|(b, key)| {
            (input::throttle::down(Some(&now), b) && !input::throttle::down(Some(&before), b)).then_some(key)
        })
    });
    if let Some(key) = setup_shortcut {
        during_setup(app, key);
    } else if let Some(setup) = app.setup.take() {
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
    // The touch controls are one more pad (`touch`).
    let flying: Vec<input::Pad> = if app.setup.is_some() || setup_shortcut.is_some() { Vec::new() } else { raw.clone() };
    let flying: Vec<input::Pad> = flying.into_iter().chain(touch::pad(app)).chain(mouse::pad(app, now)).collect();
    // With the touch controls shown the Aircraft Actions list is tapped.
    app.flight.actions.tapped = touch::layout(app).is_some();
    app.flight.look.held = mouse::turns(app) || touch::turns(app);
    for pad in &flying {
        if !app.tunings.contains_key(&pad.id) {
            let tuning = gamepad::saved_tuning(&app.window, &pad.id).unwrap_or_else(|| input::device::tuning_of(&pad.id));
            app.tunings.insert(pad.id.clone(), tuning);
        }
    }
    let (pads, commands) = match app.start.settings.tuning {
        Some(given) => {
            // The address speaks of a thumb's stick: a joystick keeps its
            // own.
            let tunings = flying.iter().map(|pad| (pad.id.clone(), if input::device::joystick_of(&pad.id).is_some() { input::tuning::of(&app.tunings, &pad.id) } else { given })).collect();
            input::gamepad::poll_tuned(&app.pads, &flying, &app.saved, &tunings)
        }
        None => input::gamepad::poll_tuned(&app.pads, &flying, &app.saved, &app.tunings),
    };
    let by_mouse = |pads: &input::Tracking| pads.pad.as_ref().is_some_and(|pad| pad.id == input::mouse::ID);
    if by_mouse(&app.pads) && !by_mouse(&pads) {
        app.mouse.state = input::mouse::relieved(&app.mouse.state);
    }
    app.pads = pads;
    let duty = air_combat::duty(app);
    let commands = match air_combat::commanded(app) {
        input::Duty::Flight => commands,
        round => input::gamepad::commands(round, &app.pads),
    };
    let pause_input = tutorial::pads(app) || pause::pads(app);
    // A button still held from a menu or the Actions list says nothing
    // until let go (`Flight::captures`).
    // Nor does one pressed while a flight is held for another program.
    if !pause_input && !app.replay_hold { for command in commands { if !app.flight.captures(command, app.pads.pad.as_ref()) { obey(app, command); } } }
    app.hud.set("pad", &input::gamepad::describe(&app.pads));
    let (taught, own, helicopter) = (air_combat::taught(app), flying_pad(app).map(|pad| &pad.own), app.aircraft.helicopter.is_some());
    let same = |(duty, was, rotors): &(input::Duty, Option<input::device::Own>, bool)| *duty == taught && *rotors == helicopter && was.as_ref().map(input::device::Own::controls) == own.map(input::device::Own::controls);
    if !app.helped.as_ref().is_some_and(same) {
        let own = own.cloned();
        app.hud.set_html("help-rows", &hud::help_table(&input::help(taught, own.as_ref(), helicopter)));
        app.helped = Some((taught, own, helicopter));
    }
    let setup = match &app.setup {
        Some(setup) => input::setup::panel(setup, app.saved.contains_key(&setup.id)),
        None if app.setup_note.is_empty() => app.start.note.as_ref().filter(|(_, until)| app.flight.utc < *until).map_or(String::new(), |(note, _)| note.clone()),
        None => app.setup_note.to_string(),
    };
    app.hud.set("setup", &setup);
    if app.pad_readout {
        app.hud.set("pad-raw", &input::gamepad::readout(&raw, &app.saved));
    }
    app.raw_pads = raw;

    laps.lap("input");
    if let Some(on) = app.flight.actions.auto_rudder.take() {
        keep_auto_rudder(app, on);
    }
    app.flight.auto_rudder = app.flight.auto_rudder.set(app.start.settings.auto_rudder);
    place_again(app);
    let unseen = unseen_now(app);
    let noiseless = !cloud_noise(app);
    let cache = app.terrain.borrow();
    let lands = *tutorial::site(app);
    let unplaced = app.placing.is_some() || !ground_at_places(app, &cache.tiles);
    let combat = app.combat.take();
    let smoke = std::mem::take(&mut app.burning);
    let inputs = Inputs::new(&app.keys, &app.pads).at(duty);
    let solids = app.solids.borrow_mut().stand(&app.aircraft, &app.flight.state);
    let family = tutorial::family(app);
    let asked = session::tutorial::Asked { chosen: app.tutorial_chosen, paused: app.pause.is_some() || app.flight.paused };
    let water = |lat: f64, lon: f64| map::is_water(&app.map, &app.site, &cache.tiles, lat.to_degrees(), lon.to_degrees());
    let (flight, mut view, telemetry, drive, load_factor, waiting, datum_height, camera_height, heard, passing, run, lesson, combat, sight, smoke) = with_solids(&app.geoid, &cache.tiles, air(&app.flight), app.marine.as_ref(), &water, &solids, app.start.settings.damage, |earth| {
        // Close to the ground, the ground must be the real one: hold the
        // flight until the finest terrain under the aircraft has arrived.
        let before = sim::telemetry(&app.aircraft, earth, &app.flight.state);
        let complete = cache.tiles.is_complete(before.lat.to_degrees(), before.lon.to_degrees());
        let waiting = (!complete && before.height < TERRAIN_NEEDED_BELOW) || unplaced || (noiseless && app.flight.weather.clouds.any());
        let waiting = app.replay_waiting.unwrap_or(waiting);
        // An open menu holds the flight, as a pause does. A tutorial
        // flies the frame itself (`session::tutorial::frame`).
        let (mut flight, run) = match app.tutorial {
            Some(run) if !waiting && !app.replay_hold => {
                let world = session::pilot::World { aircraft: &app.aircraft, earth, site: &app.site };
                let run = session::tutorial::Run { family, ..run };
                let (run, flight) = session::tutorial::frame(&world, &lands, &run, &app.flight, &inputs, &asked, dt);
                (flight, Some(run))
            }
            run if waiting || app.pause.is_some() || app.replay_hold || lesson::stands(&app.lesson) => (app.flight, run),
            run => (flight::tick_along(&app.aircraft, earth, app.start.path.as_deref(), &app.flight, &inputs, dt), run),
        };
        let sky = matches!(app.noise, Noise::There).then_some(app.flight.utc);
        let flown = flight.state;
        let combat = lesson::told(&app.lesson, &app.aircraft, combat, &app.flight.state);
        let (combat, sight) = air_combat::frame(&app.aircraft, earth, combat, &app.flight, &mut flight, sky, app.start.fight.is_some(), lesson::peace(&app.lesson, !app.start.settings.enemy_fire));
        flight = air_combat::watch(&app.visual, combat.as_ref(), &app.flight, flight);
        // Nor is a crash shown that the player had no part in: a recording
        // can end just before the real one. A move of the stick lets go of
        // the autopilot, and the flight is the player's.
        let recorded = app.start.path.is_some() && app.flight.autopilot.engaged;
        let on = if waiting || app.pause.is_some() || app.replay_hold { 0.0 } else { dt };
        let lesson = lesson::advance(&app.lesson, &app.aircraft, &flight, before.stalled, combat.as_ref(), on);
        if app.tutorial.is_none() && !recorded {
            flight = ending::after(&app.aircraft, earth, &app.flight, &flown, &flight, combat.as_ref());
        }
        let shown = session::ending::drawn(&flight);
        let smoke = burning::frame(smoke, (&app.aircraft, &app.visual), earth, (&session::ending::drawn(&app.flight).state, &shown.state), &flight.controls, combat.is_some());
        laps.lap("flight: tick");
        let mut view = scene::view(&app.visual, &app.aircraft, earth, &app.site, &shown, app.sun_illuminance, exposure, app.renderer.picture_size());
        if let Some(c) = combat.as_ref().filter(|c| !c.health.grows.is_empty()) {
            scene::regrown(&app.visual, &mut view.aircraft_nodes, |part| c.health.grown(&shown.state.damage, part));
        }
        laps.lap("flight: view");
        // The aircraft flown is not drawn, and nor are its lights.
        if app.hide_aircraft {
            view.lamps.clear();
            view.spots.clear();
        }
        lights::request(&app.lights, view.camera_pos);
        laps.lap("flight: lights request");
        for apron in std::mem::take(&mut app.lights.borrow_mut().aprons) {
            app.renderer.add_apron(apron);
        }
        // Each landmark's roadway lamps once its page of the list has
        // come and its number is known. The list, of ten thousand, is
        // searched when there is more of it or there are other lamps.
        let listed = app.landmarks.borrow().index.landmarks.len();
        if app.decks_sought != (app.lights.borrow().decks.len(), listed) {
            let landmarks = app.landmarks.borrow();
            let number = |path: &str| landmarks.index.landmarks.iter().position(|e| e.levels.first().is_some_and(|l| l.path == path));
            let decks = std::mem::take(&mut app.lights.borrow_mut().decks);
            for (path, lamps) in decks {
                match number(&path) {
                    Some(n) => app.renderer.set_landmark_lamps(n as u64, lamps),
                    None => app.lights.borrow_mut().decks.push((path, lamps)),
                }
            }
            app.decks_sought = (app.lights.borrow().decks.len(), listed);
        }
        // Each landmark's lit ward window luminance, the ward's light
        // shared out as the block under it shares its own (`window_scale`),
        // once its page of the list has come. Its hospital walls use it
        // (landmark.wgsl).
        {
            let landmarks = app.landmarks.borrow();
            let entries = &landmarks.index.landmarks;
            if app.windows_told < entries.len() {
                let buildings = app.buildings.borrow();
                for (n, entry) in entries.iter().enumerate().skip(app.windows_told) {
                    let at = sim::geodesy::from_ecef(glam::DVec3::from_array(entry.centre));
                    if let Some(scale) = buildings.root.window_scale_at(at.lat.to_degrees(), at.lon.to_degrees()) {
                        app.renderer.set_landmark_window(n as u64, scale * building::rules::WARD_LUMINANCE);
                    }
                }
                app.windows_told = entries.len();
            }
        }
        // How high the airframe's datum is above the ground, for tests:
        // the centre of gravity moves with the loading, the datum not.
        let datum = sim::geodesy::from_ecef(flight.state.pos + flight.state.att * app.aircraft.description.datum);
        let datum_height = datum.height - (earth.ground)(datum.lat, datum.lon);
        let eye = sim::geodesy::from_ecef(view.camera_pos);
        let camera_height = eye.height - (earth.ground)(eye.lat, eye.lon);
        // The g meter: one more evaluation of the flight a frame.
        let load_factor = sim::rates(&app.aircraft, earth, &flight.state, &flight.controls).load_factor();
        // What the engine sounds like where the camera is.
        let mut heard = session::sound::at_camera(&app.aircraft, earth, &shown, view.camera_pos, &|lat, lon| map::resistivity(&app.map, &app.site, &cache.tiles, lat, lon));
        // The camera on the ground may stand in other rain than the aircraft.
        heard.0.rain = app.rain;
        heard.0.blasts = air_combat::heard(&app.aircraft, earth, combat.as_ref(), &flight, view.camera_pos, heard.0.speed_of_sound);
        let passing = air_combat::passing(&app.aircraft, earth, combat.as_ref(), &flight, view.camera_pos);
        heard.0.blasts = burning::heard(&smoke, heard.0.blasts, view.camera_pos, heard.0.speed_of_sound);
        heard.0.blasts = ending::heard(&flight, app.cause, heard.0.blasts);
        (flight, view, sim::telemetry(&app.aircraft, earth, &flight.state), sim::telemetry::drive(&app.aircraft, earth, &flight.state, &flight.controls), load_factor, waiting, datum_height, camera_height, heard, passing, run, lesson, combat, sight, smoke)
    });
    let held = places(app) || telemetry.height < TERRAIN_NEEDED_BELOW;
    let lost = if waiting && held && app.pause.is_none() { ground_lost(app, &cache, &telemetry) } else { None };
    (app.combat, app.sight, app.burning) = (combat, sight, smoke);
    app.gaze = Some((view.camera_pos, view.camera_rot.as_dquat() * -glam::DVec3::Z));
    if let Some(why) = lost {
        drop(cache);
        stop(app, &why);
        return false;
    }
    let hidden = app.hide_aircraft;
    app.waited = waiting;
    app.audio.frame(&heard.0, passing.as_ref(), heard.1, flight.paused || app.pause.is_some() || app.replay_hold);
    // Where the propeller's blades are drawn, for tests: `data-flight`.
    let propeller_marks = scene::blade_marks(&app.visual, &view, flight.state.propeller_speed(), app.renderer.size());
    // A step is taken, and counted, in a frame the flight could move
    // in; while it waits for the ground under it the step waits too,
    // so that none is lost. A step asked for behind an open menu is
    // counted like any other: the menu holds the flight, and whoever
    // asked sees the step done.
    if let Some(left @ 1..) = steps.filter(|_| !waiting) {
        took_step(&app.window, left);
    }
    // A step still to take: asked for, and not taken in this frame or
    // not the last.
    let stepping = steps.is_some_and(|left| left > if waiting { 0 } else { 1 });
    // Choose the terrain to draw, and note what would make it better.
    // The pixels drawn are the picture's, at the render scale: the
    // terrain, the landmarks and their pavement, the bridges, the
    // buildings and the shadows' casters are chosen by how many of them
    // a thing covers (`render::scale`).
    let (width, height) = app.renderer.picture_size();
    let eye = terrain_view::Eye {
        position: view.camera_pos,
        rotation: view.camera_rot.as_dquat(),
        fov_y: view.fov_y as f64,
        aspect: width as f64 / height as f64,
        pixels: height as f64 * app.detail,
    };
    // The heightfield is made from the finest tiles loaded within its
    // coarse level's half-diagonal of where the camera was, which it may
    // be `REACH` from.
    let shadowed = (view.camera_pos, render::HEIGHTFIELD_SPACING[1] * render::HEIGHTFIELD_SIZE as f64 / 2.0 * std::f64::consts::SQRT_2 + heightfield::REACH);
    laps.lap("flight");
    let mut selection = terrain_view::select(&cache.tiles, &app.meshes, &eye, shadowed, app.keep_tiles);
    laps.lap("terrain: select");
    let light = |app: &App, view: &mut render::View, draws: &[render::TileDraw], laps: &mut render::Laps| {
        // The last frame drew by day, and waited for no night's
        // pipelines: the light then is over what lights the first
        // windows (`render::Renderer::day`), so one frame on no
        // control has left its day's mode.
        // A picture of which no frame is drawn yet may be another's night.
        let day = app.renderer.frame() > app.picture_from && app.renderer.daylight() == render::Daylight::Day && !app.renderer.waiting_for_pipelines();
        let sea = |lat: f64, lon: f64| app.geoid.height(lat.to_degrees(), lon.to_degrees());
        let field = render::glare::Field::new(view.camera_rot, view.fov_y, (width, height));
        let mut lights = app.lights.borrow_mut();
        if app.still {
            // A still's lights are on the ground it draws. What else is
            // loaded depends on the scene before it.
            let drawn = terrain_view::Drawn::new(draws);
            let ground = |lat: f64, lon: f64| drawn.height(&cache.tiles, lat.to_degrees(), lon.to_degrees()).unwrap_or_else(|| sea(lat, lon));
            lights.lamps(&ground, drawn.version(), true, day, view.camera_pos, field, flight.utc, &mut view.lamps, laps);
        } else {
            let ground = |lat: f64, lon: f64| cache.tiles.height(lat.to_degrees(), lon.to_degrees()).unwrap_or_else(|| sea(lat, lon));
            lights.lamps(&ground, cache.changes(), in_no_hurry(app, flight.paused), day, view.camera_pos, field, flight.utc, &mut view.lamps, laps);
        }
    };
    if !unseen && !app.still {
        light(app, &mut view, &selection.draws, &mut laps);
    }
    laps.lap("flight: lamps");
    let mut needed = tiles::around(
        &cache.tiles,
        telemetry.lat.to_degrees(),
        telemetry.lon.to_degrees(),
        TERRAIN_REACH,
    );
    if places(app) {
        for (lat, lon) in places_at(app, &cache.tiles) {
            for id in cache.tiles.candidates(lat, lon) {
                if !needed.contains(&id) {
                    needed.push(id);
                }
            }
        }
    }
    // The map's, where the player has moved it.
    for id in map::ground(app, &cache.tiles) {
        if !needed.contains(&id) {
            needed.push(id);
        }
    }

    // Give waiting tiles their meshes: one, and more for as long as
    // meshing has taken no more than a share of the time the last frame
    // took. At 60 frames a second that is one tile; where the frame is
    // slow for another reason, the GPU's say, it is several, and the
    // world does not come in at one tile a slow frame.
    // While paused nothing moves, so a late frame costs nothing. Nor
    // does it when frames are drawn only as a tool asks for them, in a
    // still picture, which is not drawn until it is complete, or before
    // the picture has first been complete: then up to
    // `MESHES_WHILE_PAUSED` are given theirs whatever the time.
    // Where there are other threads, those make the meshes, and a frame
    // hands the GPU one and more on the same terms.
    laps.lap("terrain: needed");
    let unhurried = in_no_hurry(app, flight.paused);
    turn::frame(!unhurried, dt);
    // A stepped flight gives one a frame, however fast the machine is.
    let allowed = if steps.is_some() { f64::NEG_INFINITY } else { elapsed * 1000.0 * MESHING_SHARE };
    let meshing_from = clock(&app.window);
    let unmeshed = selection.mesh.iter().take(MESHES_WHILE_PAUSED).filter_map(|&id| cache.tiles.get(id)).map(|tile| {
        let parent = (tile.id.level > 0).then(|| cache.tiles.get(tile.id.ancestor(tile.id.level - 1))).flatten();
        (tile, parent)
    });
    if unhurried {
        // All of them, each on a thread of its own where there are threads.
        let unmeshed: Vec<_> = unmeshed.map(|(tile, parent)| (&**tile, parent.map(|p| &**p))).collect();
        for ((tile, _), (mesh, prepared, bounds)) in unmeshed.iter().zip(terrain_view::meshes(&unmeshed, &app.geoid)) {
            app.renderer.upload_prepared_tile(terrain_view::key(tile.id), &mesh, prepared);
            app.meshes.insert(tile.id, bounds);
        }
    } else if assets::elsewhere() {
        app.meshes_aside.ask(unmeshed, &app.geoid);
        let mut given = 0;
        while given == 0 || clock(&app.window) - meshing_from <= allowed {
            let Some((id, made)) = app.meshes_aside.take() else { break };
            // Let go of since, or given one by a frame in no hurry.
            if !cache.tiles.is_loaded(id) || app.meshes.contains_key(&id) {
                continue;
            }
            let (mesh, prepared, bounds) = made.expect("a tile's mesh");
            app.renderer.upload_prepared_tile(terrain_view::key(id), &mesh, prepared);
            app.meshes.insert(id, bounds);
            given += 1;
        }
    } else {
        // Here, half a tile at a time: its mesh, and in the next step what
        // the renderer works out from it. A frame with a step in it does
        // no other heavy piece.
        let mut unmeshed = unmeshed.peekable();
        if app.half_meshed.is_some() || unmeshed.peek().is_some() {
            turn::take();
        }
        let mut steps = 0;
        while steps == 0 || clock(&app.window) - meshing_from <= allowed {
            if let Some((id, mesh, bounds)) = app.half_meshed.take() {
                // Let go of since, or given one by a frame in no hurry.
                if cache.tiles.is_loaded(id) && !app.meshes.contains_key(&id) {
                    app.renderer.upload_tile(terrain_view::key(id), &mesh);
                    app.meshes.insert(id, bounds);
                }
            } else {
                let Some((tile, parent)) = unmeshed.find(|(tile, _)| !app.meshes.contains_key(&tile.id)) else { break };
                let (mesh, bounds) = terrain_view::mesh(tile, &app.geoid, parent.map(|p| &**p));
                app.half_meshed = Some((tile.id, mesh, bounds));
            }
            steps += 1;
        }
    }
    laps.lap("terrain: meshing");
    // The roads on the terrain drawn: each tile's own, or those of a
    // tile above it until its own have arrived.
    let paved = {
        let mut roads = app.roads.borrow_mut();
        roads.settle(&mut app.renderer, &[], app.frame);
        let paved = roads.select(&mut selection.draws);
        roads.settle(&mut app.renderer, &paved.drawn, app.frame);
        paved
    };
    laps.lap("roads");
    // The land's colour, likewise, for the date.
    let coloured = {
        let mut land = app.land.borrow_mut();
        let utc = app.flight.utc;
        land.settle(&mut app.renderer, &[], app.frame, utc);
        let coloured = land.select(&mut selection.draws);
        land.settle(&mut app.renderer, &coloured.drawn, app.frame, utc);
        coloured
    };
    laps.lap("land");
    // What can cast a shadow into each cascade of the shadow maps.
    let cascades = app.renderer.cascades(eye.position, view.sun.direction);
    let casting = casters::views(&eye, view.sun.direction, &cascades);
    let texels = cascades.map(|cascade| cascade.texel);
    // The landmarks in sight, each at the level its distance asks for,
    // and the pavement of the airports drawn, chunk by chunk, each at
    // the level its own distance asks for and lit from the tile of roads
    // the terrain under it is drawn with.
    // Over the horizon the ground drawn makes: hidden by it, for the
    // landmarks, the bridges and the buildings.
    let ground = std::sync::Arc::new(terrain_view::ground(&selection.draws, &app.meshes, eye.position));
    let (standing, paving) = {
        let mut landmarks = app.landmarks.borrow_mut();
        app.renderer.set_landmarks_detail(app.detail as f32);
        let standing = landmarks.select(&eye, &ground, &casting, &cascades);
        let paving = landmarks.pavement(&standing.draws, &eye.view(), app.start.paving, !app.start.no_far);
        app.pavement_drawn = landmarks.pavement_tally(&paving);
        let kept: Vec<landmarks::Level> = standing.draws.iter().chain(&standing.casters).chain(&paving.used).copied().collect();
        landmarks.settle(&mut app.renderer, &kept, app.frame);
        (standing, paving)
    };
    let pavement: Vec<render::pavement::Draw> = paving
        .draws
        .iter()
        .map(|run| render::pavement::Draw { key: landmarks::key(run.level), chunk: run.chunk, squares: run.squares, roads: roads::for_tile(&selection.draws, run.tile), depth: run.depth, far: run.far, field: run.field.map(landmarks::key) })
        .collect();
    laps.lap("landmarks");
    // The bridges in sight, each tile as fine as its distance asks.
    let spanning = {
        let mut bridges = app.bridges.borrow_mut();
        let spanning = bridges.select(&eye, &ground, &casting, texels);
        bridges.settle(&mut app.renderer, &spanning, app.frame);
        spanning
    };
    laps.lap("bridges");
    // The buildings in sight, likewise.
    let built = {
        let mut buildings = app.buildings.borrow_mut();
        // What each step of it would cost, one step a frame
        // (`reach`).
        if let Some(fidelity) = app.fidelity.as_mut().filter(|f| f.reaches()) {
            let (step, ahead) = app.gauge.due();
            let position = if ahead { eye.position + app.flight.state.vel * reach::LOOK_AHEAD } else { eye.position };
            let at = terrain_view::Eye { position, pixels: eye.pixels * render::scale::REACH[step], ..eye.clone() };
            let aerosol = &app.flight.weather.aerosol;
            let seen = reach::seen(eye.pixels, eye.fov_y, aerosol.visibility, aerosol.scale_height, telemetry.height);
            let share = if render::scale::REACH[step] > seen { f64::INFINITY } else { reach::share(&buildings.cost(&at), &reach::budget(eye.pixels)) };
            if let Some(shares) = app.gauge.record(share) {
                fidelity.cost(now, shares);
            }
        }
        laps.lap("buildings: reach");
        // What each step would cost from here, for a test to read.
        if app.start.trace_buildings {
            let budget = reach::budget(eye.pixels);
            let aerosol = &app.flight.weather.aerosol;
            let seen = reach::seen(eye.pixels, eye.fov_y, aerosol.visibility, aerosol.scale_height, telemetry.height);
            let steps: Vec<_> = render::scale::REACH
                .iter()
                .map(|&r| {
                    let cost = buildings.cost(&terrain_view::Eye { pixels: eye.pixels * r, ..eye.clone() });
                    serde_json::json!({"reach": r, "tiles": cost.tiles, "triangles": cost.triangles, "bytes": cost.bytes, "share": reach::share(&cost, &budget)})
                })
                .collect();
            set_body(&app.window, "data-buildings-cost", Some(&serde_json::json!({"pixels": eye.pixels, "fov_y": eye.fov_y, "seen": seen, "steps": steps}).to_string()));
        }
        // Chosen as for a picture `reach` times as tall, and faded so.
        let eye = terrain_view::Eye { pixels: eye.pixels * app.reach, ..eye };
        app.renderer.set_buildings_detail((app.detail * app.reach) as f32);
        let (built, eased) = buildings.select(&eye, &ground, &casting, texels);
        laps.lap("buildings: select");
        buildings.settle(&mut app.renderer, &built, app.frame);
        app.renderer.ease_buildings(eased.into_iter().map(|(id, share)| (buildings::key(id), share)));
        app.buildings_drawn = buildings.triangles_by_level(&built.draws);
        if app.start.trace_buildings {
            set_body(&app.window, "data-buildings-trace", Some(&buildings.trace(&app.renderer, &eye, &built, app.frame)));
        }
        if let Some(fidelity) = app.fidelity.as_mut() {
            fidelity.buildings(now, built.complete && buildings.is_idle());
        }
        built
    };
    laps.lap("buildings: settle");
    // The tiles of roads the glow field is made from, all of them about
    // the camera however far the field may reach: the heightfield's
    // plane's half diagonal, and as far as the camera may move from its
    // origin before it is made again. None by day (`Renderer::day`),
    // when no city light is on and the field lights nothing
    // (`city_night` in common.wgsl): the sun is then 3 degrees above
    // where the first comes on, and the tiles come as it sinks.
    let glowing = if app.renderer.day(&view) {
        (Vec::new(), true)
    } else {
        let at = sim::geodesy::from_ecef(view.camera_pos);
        let reach = render::GLOW_FIELD_SIZE as f64 / 2.0 * render::GLOW_FIELD_CELL * std::f64::consts::SQRT_2 + heightfield::REACH;
        app.roads.borrow().glow_needs(at.lat.to_degrees(), at.lon.to_degrees(), reach)
    };
    // The picture is complete once nothing would make it better, and
    // settled once the exposure has caught up with it too.
    // The ground at its full detail, whatever else is still coming: how
    // long it takes is what the order of the fetches is for (`gate`).
    let terrain = selection.fetch.is_empty() && selection.mesh.is_empty() && !waiting && cache.is_idle();
    if terrain && !app.terrain_completed {
        app.terrain_completed = true;
        mark(&app.window, "terrain");
        // How much of the rest had come by then (//app:drawing_test, tests/fetching.rs).
        set_body(&app.window, "data-others-before-terrain", Some(&gate::others_come().to_string()));
    }
    let parts = [
        ("terrain", terrain),
        ("landmarks", standing.complete),
        ("pavement", paving.complete),
        ("landmark files", app.landmarks.borrow().is_idle()),
        ("bridges", spanning.complete),
        ("bridge files", app.bridges.borrow().is_idle()),
        ("buildings", built.complete),
        ("building files", app.buildings.borrow().is_idle()),
        ("roads", paved.complete),
        ("road files", app.roads.borrow().is_idle()),
        ("land", coloured.complete),
        ("land files", app.land.borrow().is_idle()),
        ("glow", glowing.1),
        ("light files", app.lights.borrow().is_idle()),
        ("pipelines", !app.renderer.waiting_for_pipelines()),
        // For a flight that is to be the same each time, and nothing else:
        // what the aircraft can strike.
        ("solids", app.film != Film::Exact || !app.solids.borrow().waits()),
    ];
    app.lacks = parts.map(|(part, there)| if there { "" } else { part });
    // No picture shows the solids, so neither it nor its meter waits for them.
    let complete = parts.iter().all(|&(part, there)| there || part == "solids");
    // A still has its lights worked out once it is drawn.
    if app.still && !unseen && (complete || app.completed || app.pause.is_some()) {
        light(app, &mut view, &selection.draws, &mut laps);
    }
    if let Some(fidelity) = app.fidelity.as_mut() {
        fidelity.incomplete = !complete;
    }
    // Ready to fly (README, "The loading bar"): the first frame drawn,
    // the ground under the aircraft there, and everything the picture
    // wants within `READY_REACH` of the camera drawn as it should be:
    // the terrain, the airport's pavement and the landmarks, and the
    // pages of their list. What is farther streams in under the flight.
    if !app.ready && app.frame > 1 && !waiting {
        let camera = view.camera_pos;
        // What near the camera is still wanted, by kind: for tests and
        // telemetry (`data-unready`).
        let unready = {
            let landmarks = app.landmarks.borrow();
            let index = &landmarks.index;
            [
                selection.fetch.iter().filter(|t| tile_near(camera, t)).count(),
                selection.mesh.iter().filter(|t| tile_near(camera, t)).count(),
                standing.fetch.iter().filter(|&&(n, _)| landmark_near(index, camera, n)).count(),
                paving.fetch.iter().filter(|&&(n, _)| landmark_near(index, camera, n)).count(),
                standing.pages.iter().filter(|&&c| cell_near(index, camera, c)).count(),
            ]
        };
        let near = unready.iter().any(|&n| n > 0);
        set_body(&app.window, "data-unready", Some(&format!("{{\"tiles\":{},\"meshing\":{},\"landmarks\":{},\"pavement\":{},\"pages\":{}}}", unready[0], unready[1], unready[2], unready[3], unready[4])));
        if complete || !near {
            app.ready = true;
        }
    }
    // The first picture shown is exposed for its light: the meter has
    // read one of the frames drawn unseen, unless it is off or fails.
    if app.ready && !app.shown && (app.exposure.metered || same_each_time(app) || app.renderer.unmetered() || app.renderer.meter_failures() > 0) {
        app.shown = true;
        mark(&app.window, "ready");
        loading::ready(&app.window);
    }
    // The first frame of a scene set in the page lets go of what the
    // scene before loaded that this one neither draws nor needs, by the
    // same rule as below: until 2026-11-28 it was held until this one
    // was complete, the two scenes' terrain together on the GPU, and a
    // batch of the gallery's peaked at 1.1 GiB.
    let mut pruning = std::mem::take(&mut app.rescened) && app.still;
    if !complete && !app.completed {
        loading::waiting(&app.window);
    }
    if complete && !app.completed {
        app.completed = true;
        // A picture is of its own scene's world and nothing else: what
        // was loaded on the way to it, or for a scene set in the page
        // before it (`rescene`), is let go of, here, before the
        // shadows' heights are taken from the terrain and before
        // anything is measured. A scene then holds the same, and counts
        // the same memory, whichever scenes the page showed before.
        pruning |= app.still || app.film != Film::No;
        mark(&app.window, "complete");
        if let Some(seconds) = app.freeze.take() {
            let until = clock(&app.window) + seconds * 1000.0;
            while clock(&app.window) < until {}
        }
        // The shaders for the lights that may follow, made aside from now.
        app.renderer.make_spare();
    }
    drop(cache);
    survey(app, now);
    if pruning {
        let keep: ids::KeySet<TileId> = selection.used.iter().chain(&needed).copied().collect();
        let mut cache = app.terrain.borrow_mut();
        for id in cache.tiles.loaded().collect::<Vec<_>>() {
            if !keep.contains(&id) {
                cache.remove(id);
                app.last_used.remove(&id);
                if app.meshes.remove(&id).is_some() {
                    app.renderer.drop_tile(terrain_view::key(id));
                }
            }
        }
        drop(cache);
        app.roads.borrow_mut().prune(&mut app.renderer, app.frame);
        app.land.borrow_mut().prune(&mut app.renderer, app.frame);
        app.landmarks.borrow_mut().prune(&mut app.renderer, app.frame);
        app.bridges.borrow_mut().prune(&mut app.renderer, app.frame);
        app.buildings.borrow_mut().prune(&mut app.renderer, app.frame);
    }
    // Until the flight is ready, only what is near the camera is asked
    // for: what is farther, asked for first in the traversal's order
    // (coarsest first, everywhere in sight), held the runway's
    // surroundings back for most of a minute on a slow server
    // (//app:ready_test).
    let (pages, levels): (Vec<u32>, Vec<landmarks::Level>) = {
        let landmarks = app.landmarks.borrow();
        let (index, camera, ready) = (&landmarks.index, view.camera_pos, app.ready);
        (
            standing.pages.iter().copied().filter(|&c| ready || cell_near(index, camera, c)).collect(),
            standing.fetch.iter().chain(&paving.fetch).copied().filter(|&(n, _)| ready || landmark_near(index, camera, n)).collect(),
        )
    };
    landmarks::request_pages(&app.landmarks, &pages);
    // A film and a replay fly while a flight is taken elsewhere: what stands
    // there is asked for by `place_again`, and this would let go of it.
    if app.ready && !app.still && app.pause.is_none() && !app.flight.paused && !waiting && app.placing.is_none() {
        let eyes = app.flight.observer.map_or(Vec::new(), |shot| {
            with_earth(&app.geoid, &app.terrain.borrow().tiles, air(&app.flight), |earth| shot.stands(&app.aircraft, earth, &app.flight))
        });
        let lines = air_combat::looked_along(app, telemetry.height);
        solids::frame(&app.solids, &app.landmarks, &app.buildings, &app.flight.state, &eyes, &lines, dt, app.completed, app.film == Film::Exact);
    }
    // The airports whose far mesh draws all of their pavement: their
    // levels come without it. But a level whose pavement a chunk asks for
    // comes with it: the far mesh does not draw all of that chunk, which
    // `far_covers` judges from the airport's middle.
    let covered: std::collections::HashSet<usize> = {
        let landmarks = app.landmarks.borrow();
        let view = eye.view();
        let asked = |n: usize| paving.fetch.iter().any(|&(m, level)| m == n && Some((m, level)) != landmarks::far_level(&landmarks.index, m));
        levels.iter().map(|&(n, _)| n).filter(|&n| !asked(n) && landmarks.far_covers(n, &view, app.start.paving, !app.start.no_far)).collect()
    };
    landmarks::request(&app.landmarks, levels, &covered);
    bridges::request(&app.bridges, spanning.fetch.iter().cloned());
    buildings::request(&app.buildings, built.fetch.iter().cloned());
    roads::request(&app.roads, paved.fetch.iter().copied());
    land::request(&app.land, coloured.fetch.iter().copied());
    roads::request_known(&app.roads, glowing.0.iter().copied());
    if !complete && !app.exposure_held {
        app.exposure.settled = false;
        app.picture_from = app.renderer.frame();
        // A still's clouds are kept from when its picture is complete:
        // frames drawn before, with less of the world behind them, would
        // stay in them by as many frames as loading took.
        if app.still {
            app.renderer.drop_kept_clouds();
        }
    }
    // Nor does a still's meter read a frame whose clouds are still
    // gathering (`Renderer::clouds_settled`): its exposure is read from
    // the clouds as they will be, and so are the steps on the way.
    if app.still && !app.renderer.clouds_settled() && !app.exposure_held {
        app.exposure.settled = false;
        app.picture_from = app.renderer.frame();
        set_body(&app.window, "data-clouds-unsettled", Some(&app.picture_from.to_string()));
    }
    // Nor one drawn with the other of day and night's shaders while
    // its own are made aside (`Renderer::waiting_for_pipelines`).
    if app.still && app.renderer.waiting_for_pipelines() && !app.exposure_held {
        app.exposure.settled = false;
        app.picture_from = app.renderer.frame();
    }
    // The heights for the terrain's shadows, around the camera, made
    // again once it has moved on or the terrain has come in.
    // The fetch follows the wind's direction, and whether there is any.
    let wind = app.flight.weather.wind;
    let turned = |was: glam::DVec3| {
        let (a, b) = (was.truncate(), wind.truncate());
        match (a.length() > 0.0, b.length() > 0.0) {
            (true, true) => a.normalize().dot(b.normalize()) < 0.999,
            (calm, still) => calm != still,
        }
    };
    // A flight flown makes the next one over several frames
    // (`heightfield::Building`) and draws with the last until it is
    // done: the camera is then a second's flight from where it was made
    // about, of the eight `REACH` to the fine level's edge. The first is
    // made at once, and the first of the scene's whole terrain, which
    // the first complete picture is drawn with; and so is each of a page
    // that waits for its picture, of a paused flight and of a start.
    // The heights are the terrain's alone: in a flight flown, whether it
    // has come in, not the trees and buildings that come with every
    // kilometre.
    let moved = app.field.is_some_and(|(origin, _, _)| (view.camera_pos - origin).length() > heightfield::REACH);
    let unhurried = in_no_hurry(app, flight.paused);
    let whole = if unhurried { complete } else { terrain };
    let changed = app.field.is_none_or(|(_, was_whole, was_wind)| (whole && !was_whole) || turned(was_wind));
    laps.lap("scenery: requests");
    let stale = moved || changed;
    let first = app.field.is_none() || (complete && !app.field_whole);
    let made = if (first || (stale && unhurried)) && (complete || !app.still) {
        app.field_building = None;
        let mut building = heightfield::Building::new(view.camera_pos, wind);
        while !building.advance(&app.terrain.borrow().tiles, &app.geoid, usize::MAX) {}
        turn::heights(building.spent());
        Some((building.finish(), view.camera_pos, complete, wind))
    } else {
        if stale && app.field_building.is_none() && !app.still {
            app.field_building = Some((heightfield::Building::new(view.camera_pos, wind), whole));
        }
        let done = app.field_building.as_mut().is_some_and(|(building, _)| {
            let before = building.spent();
            let done = building.advance(&app.terrain.borrow().tiles, &app.geoid, heightfield::FRAME_WORK * turn::shares() as usize);
            turn::heights(building.spent() - before);
            done
        });
        done.then(|| app.field_building.take()).flatten().map(|(building, whole)| {
            let (around, wind) = (building.around, building.wind);
            (building.finish(), around, whole, wind)
        })
    };
    if let Some((field, around, whole, wind)) = made {
        app.renderer.set_heightfield(&field);
        app.field = Some((around, whole, wind));
        app.field_whole |= whole;
        app.glow = Some(glowfield::Field::new((field.origin, field.east, field.north, field.up, field.radius)));
        app.heightfield = Some(field);
        // The marine layer's reach is worked out over it again.
        app.marine_for = None;
        app.marine = None;
        app.roads.borrow_mut().upward_changed = true;
        // The shadows change with it.
        redrawn(app);
    }
    if let Some((origin, _, _)) = app.field {
        turn::adrift((view.camera_pos - origin).length());
    }
    laps.lap("terrain: heightfield");
    marine(app);
    let (clouds, cloud_light) = clouds_at(app, &view, &flight, &telemetry);
    let rain = rain_at(app, &view, &flight, heard.0.velocity, clouds.as_ref());
    laps.lap("clouds: setup");
    // The glow field on the heightfield's plane, made again when tiles
    // of roads have arrived, at most every half second of frames.
    if let Some(field) = &mut app.glow {
        let changed = app.roads.borrow().upward_changed;
        if changed && field.prepare(unhurried) && (complete || app.frame % 30 == 0) {
            app.renderer.set_glow_field(field.plane(), &field.read(&app.roads.borrow()));
            app.roads.borrow_mut().upward_changed = false;
            redrawn(app);
        }
    }
    laps.lap("roads: glow field");
    // Settled once every pixel's own ray through the clouds has been
    // marched too (cloud_resolve.wgsl), which the frames drawn while
    // complete see to.
    // Without the meter (`meter=off`) nothing will move the exposure:
    // it is as settled as it will be.
    // Nor while it waits for the other of day and night's pipelines,
    // which a still page asks for only once it is complete and drawn.
    let settled = complete && !app.renderer.waiting_for_pipelines() && (app.exposure.settled || app.renderer.unmetered()) && app.renderer.clouds_settled();
    app.exposure_held |= settled && app.hold_exposure;
    if settled && !app.settled {
        app.settled = true;
        mark(&app.window, "settled");
        set_body(&app.window, "data-settled", Some("true"));
    } else if !settled && app.settled {
        unsettle(app);
    }

    app.frame += 1;
    for &id in selection.used.iter().chain(&needed) {
        app.last_used.insert(id, app.frame);
    }
    forget_unused(app);
    // The ground under the aircraft comes first, then the view.
    let (camera, ready) = (view.camera_pos, app.ready);
    tiles::request(&app.terrain, needed.into_iter().chain(selection.fetch.into_iter().filter(|t| ready || tile_near(camera, t))));

    app.flight = flight;
    ending::settle(app);
    tutorial::follow(app, run);
    lesson::follow(app, lesson);
    app.on_ground = telemetry.on_ground;
    touch::after(app, telemetry.on_ground);
    mouse::after(app);
    // The control positions, for tests that drive the page: the
    // instruments show only some of them.
    if app.controls_shown != Some(flight.controls) {
        app.controls_shown = Some(flight.controls);
        if let Ok(controls) = serde_json::to_string(&flight.controls) {
            set_body(&app.window, "data-controls", Some(&controls));
        }
    }
    // What flies and how it is loaded, for tests that drive the page.
    let look = flight.look.current(flight.camera);
    let body = sim::mass::properties(&app.aircraft, &flight.state);
    // The autopilot's modes as the instrument line shows them, the speed of
    // the autothrottle, and how far the FMS is from its path.
    let automatics = serde_json::json!({
        "modes": session::autopilot::annunciation(&flight.autopilot).into_iter().map(|(text, _)| text).collect::<Vec<_>>().join("  "),
        "autothrottle": flight.autothrottle.speed.map(|v| v.shown()),
        "off": flight.fms.engaged.then_some(flight.fms.off),
    });
    let shown = serde_json::json!({
        "aircraft": app.aircraft.name,
        "airport": app.code,
        "runway": app.runway,
        "mass": (body.mass * 1000.0).round() / 1000.0,
        "arm": ((app.aircraft.description.datum.x - body.centre.x) * 1e5).round() / 1e5,
        "fuel": telemetry.fuel,
        "datum_height": (datum_height * 1e4).round() / 1e4,
        "ground_speed": (telemetry.ground_speed * 100.0).round() / 100.0,
        // Where it is, to a centimetre or so, which way it points, and
        // whether the parking brake holds it.
        "lat": (telemetry.lat.to_degrees() * 1e7).round() / 1e7,
        "lon": (telemetry.lon.to_degrees() * 1e7).round() / 1e7,
        "heading": (telemetry.heading.to_degrees() * 100.0).round() / 100.0,
        "bank": (telemetry.roll.to_degrees() * 100.0).round() / 100.0,
        "pitch": (telemetry.pitch.to_degrees() * 100.0).round() / 100.0,
        // The strip's airspeed, kt, altitude, ft, and vertical speed,
        // ft/min, and the height over the ground, ft.
        "ias": (telemetry.ias / 0.514_444 * 100.0).round() / 100.0,
        "alt": (telemetry.altitude / 0.3048 * 10.0).round() / 10.0,
        "lights": [app.flight.lights.exterior, app.flight.lights.landing],
        "vs": (telemetry.vertical_speed / 0.3048 * 60.0).round(),
        "height": (telemetry.height / 0.3048 * 10.0).round() / 10.0,
        "on_ground": telemetry.on_ground,
        "parking_brake": flight.parking_brake,
        "crashed": flight.state.crashed,
        // Why, once the picture says it.
        "cause": ending::said(app),
        // The load on the pilot, g, and what it does to the sight in the
        // view that is shown.
        "load": (session::eyes::load(&app.aircraft, &flight.state) * 100.0).round() / 100.0,
        "sight": veil::sight(app),
        // The parts that are not whole.
        "damage": flight.state.damage,
        // The puffs of its smoke and fire.
        "smoke": app.burning.puffs.len(),
        // And of the pieces that have come off it.
        "pieces": app.burning.pieces.len(),
        // What the aircraft can strike: how many solids are held, their
        // memory, and whether a file of them is on its way.
        "solids": app.solids.borrow().told(),
        // The camera, how far it is turned from straight ahead, and
        // whether the Aircraft Actions list is open.
        "camera": format!("{:?}", flight.camera),
        // Whether it is in something solid.
        "camera_within": sim::sight::within(&solids, view.camera_pos),
        // How high it is over the ground or the water, m.
        "camera_height": (camera_height * 1e3).round() / 1e3,
        "look": [(look.yaw * 1e4).round() / 1e4, (look.pitch * 1e4).round() / 1e4],
        // Where the head is that keeps a target in view.
        "lock": flight.look.lock.map(|head| { let (yaw, pitch) = session::head::angles(head.gaze()); [(yaw * 1e4).round() / 1e4, (pitch * 1e4).round() / 1e4] }),
        // The chase camera's distance, m, and lens, degrees, where a
        // start sets them (`chase`).
        "chase_lens": flight.look.chase_lens.map(|(distance, fov)| [distance, (fov.to_degrees() * 1e4).round() / 1e4]),
        "chase_fit": flight.look.chase_fit.map(|fov| (fov.to_degrees() * 1e4).round() / 1e4),
        // The box about the aircraft in the picture, where it is to fill
        // it: left, bottom, right and top, -1 to 1.
        "chase_box": flight.look.chase_fit.map(|_| scene::bounds(&app.visual, &view, app.renderer.picture_size()).map(|v| (v * 1e4).round() / 1e4)),
        "actions": flight.actions.open,
        // The autopilot: engaged, and its annunciation amber.
        "autopilot": flight.autopilot.engaged,
        "autopilot_heading": flight.autopilot.heading.map(f64::to_degrees),
        "autopilot_amber": flight.autopilot.amber(flight.state.time),
        "automatics": automatics,
        // The row chosen and the rows listed, by what they do.
        "actions_row": format!("{:?}", session::actions::selected(&app.aircraft, &flight)),
        "actions_rows": session::actions::shown(&app.aircraft, &flight).iter().map(|a| format!("{a:?}")).collect::<Vec<_>>(),
        // To the millisecond: the simulation's clock, by which a test
        // reckons, whatever the frame rate.
        "utc": (app.flight.utc * 1000.0).round() / 1000.0,
        // Where the propeller's blades are drawn, and how fast it turns.
        "propeller": propeller_marks,
    })
    .to_string();
    if shown != app.flight_shown {
        set_body(&app.window, "data-flight", Some(&shown));
        app.flight_shown = shown;
    }
    let shown = air_combat::shown(app, &view);
    if shown != app.combat_shown {
        set_body(&app.window, "data-combat", shown.as_deref());
        app.combat_shown = shown;
    }
    lesson::publish(app, &view);
    app.hud.set("tiles", &selection.draws.len().to_string());
    // Only until the counts are published: it is for the record.
    if !app.measuring.published {
        app.terrain_drawn = terrain_view::tally(&selection.draws, &app.meshes, view.camera_pos);
    }
    let keeps = settled && !stepping;
    // A still picture that has settled, with nothing left to measure,
    // is drawn twice more and then left on the canvas: drawing it again
    // every frame changes nothing in it and keeps the GPU from whoever
    // else has it (a screenshot of a scene with clouds waited seven
    // seconds behind the page's own frames; twelve pages share the
    // worker's card). Anything that would change the picture is in
    // `resting`'s print of it, and has it drawn again.
    let print = (app.still && keeps && !app.driven).then(|| {
        resting(
            &view,
            app.exposure.ev100,
            hidden,
            app.renderer.size(),
            clouds.is_some(),
            // The weather's clouds, which change the picture with nothing
            // else changed; the clouds kept settle before the page does
            // (`Renderer::clouds_settled`), and are frozen then.
            &format!(
                "{:?}",
                (
                    &selection.draws,
                    &standing.draws,
                    &standing.casters,
                    &standing.cascaded,
                    &spanning.draws,
                    &built.draws,
                    clouds.as_ref().map(|s| (s.layers.map(|l| l.map(|l| l.layer)), s.marine.map(|m| m.marine))),
                    // The Aircraft Actions list, drawn over the picture.
                    (app.flight.actions.open, session::actions::index(&app.aircraft, &app.flight)),
                    app.cockpit_map.print(),
                )
            ),
        )
    });
    let measuring = !app.measuring.published
        || (!app.measuring.probe.is_empty() && !app.measuring.probe_read);
    let (rest, rested) = match (print, app.rested) {
        // Not while the renderer waits for pipelines made aside, which
        // it takes as it draws (`Renderer::waiting_for_pipelines`).
        (Some(print), Some((was, frames))) if print == was => (frames >= 2 && !measuring && !app.renderer.waiting_for_pipelines(), Some((print, frames + 1))),
        (Some(print), _) => (false, Some((print, 0))),
        (None, _) => (false, None),
    };
    app.rested = rested;
    // No new frame while the GPU is still drawing as many as it may
    // have in flight (`hud::draw_now`): one for a still picture, two
    // for a flight, since a browser reports a frame done a frame or
    // two after it was given, and held to one a page that draws in
    // 16 ms showed 27 frames a second, and fewer where the report comes
    // later still. A display
    // holds a page to that by itself; a headless Chrome does not, and a
    // page whose frame takes the GPU longer than the browser's tick (a
    // sky of clouds on a shared card: 100 ms) piled up seconds of
    // frames, behind which the meter's reading, the count, and the
    // screenshot all waited. Only the drawing waits: the flight, the
    // controls and the loading above go on at every tick. A page whose
    // frames are asked for one by one (`driven`) is paced by who asks.
    let before = app.drawing.len();
    let timed = app.renderer.times_passes();
    for frame in &app.drawing {
        let Some((given, done)) = frame.done() else { continue };
        let delay = done - given;
        if let Some(sender) = app.telemetry.as_mut() {
            sender.tally.done(delay);
        }
        // And the survey's step being timed: what its own record says of
        // the delay from a frame's submission to its work done.
        if let Some(survey) = app.survey.as_mut().filter(|s| s.timing().is_some()) {
            survey.step_tally.done(delay);
        }
        // The fidelity's sample: the GPU's own time where it is
        // measured (the latest to come back), else the frame's work.
        if let Some(fidelity) = app.fidelity.as_mut() {
            let gpu = if timed { fidelity.gpu_timed } else { None };
            fidelity.done(given, done, frame.cpu, gpu);
        }
    }
    if let Some(fidelity) = app.fidelity.as_mut() {
        fidelity.save();
        if app.frame % 30 == 0 {
            set_body(&app.window, "data-fidelity", Some(&fidelity.describe()));
        }
    }
    let held = app.frames_held;
    app.drawing.retain(|frame| held || frame.done().is_none());
    app.finished += (before - app.drawing.len()) as u32;
    // And none sooner than the fidelity's rate allows.
    let paced = app.fidelity.as_ref().is_some_and(|f| !f.due(now, app.given));
    let behind = match app.replay_gave {
        Some(gave) => !gave,
        None => !app.driven && (!hud::draw_now(app.drawing.len(), app.still, now - app.given) || paced || unseen_now(app)),
    };
    app.rendered = false;
    laps.lap("the rest");
    // A still picture that waits for pipelines made aside is drawn on:
    // the renderer takes them as it draws, and the wait ends only there.
    let taking = app.completed && app.renderer.waiting_for_pipelines();
    if (complete || taking || !app.still || app.pause.is_some()) && (!rest || app.pause.is_some()) && !behind {
        // With the picture complete, have its shading counted, once.
        let counting = settled && app.measuring.overdraw;
        if counting && !app.measuring.asked {
            app.measuring.asked = true;
            // A count that cannot be made is a fault of the build, and
            // the stats waited for would never come: said at once.
            if let Err(e) = app.renderer.count_fragments() {
                panic!("counting the scene's shading: {e}");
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
        // The number the renderer gives this frame: a survey's GPU times
        // arrive later by it.
        // Each of the aircraft's lights lights the ground only if its beam
        // shows on some quarter of a terrain tile drawn: from a few hundred
        // metres up, none does, by night too (`render::Spot::ground`).
        let exposure = render::exposure(app.exposure.ev100);
        let mut view = view;
        for spot in &mut view.spots {
            let reach = (render::spot_reach_squared(spot.peak, exposure) * render::GROUND_RESPONSE).sqrt();
            let below = spot.below(view.ground.up);
            let altitude = view.ground.altitude + view.ground.up.dot(spot.offset) as f64;
            let at = view.camera_pos + spot.offset.as_dvec3();
            spot.ground = selection.draws.iter().any(|draw| {
                app.meshes.get(&terrain_view::tile(draw.key)).is_some_and(|bounds| {
                    bounds.quadrants.iter().zip(draw.strides).any(|(q, stride)| stride != 0 && spot.reaches(reach, below, (q.centre - at).as_vec3(), q.radius as f32, (altitude - q.highest) as f32))
                })
            });
        }
        let sunlight = view.sunlight();
        view.ground_sunlit = selection.draws.iter().map(|draw| {
            app.meshes.get(&terrain_view::tile(draw.key)).map_or(0.0, |bounds| {
                bounds.quadrants.iter().zip(draw.strides).filter(|(_, stride)| *stride != 0)
                    .map(|(q, _)| sunlight.nearest((q.centre - view.camera_pos).as_vec3(), q.radius as f32, q.highest)).fold(f32::INFINITY, f32::min)
            })
        }).fold(f32::INFINITY, f32::min);
        let number = app.renderer.frame();
        app.hud.show(&hud::readouts(&app.flight, &telemetry, load_factor, hud::waits_for(waiting), (app.combat.is_none() && app.tutorial.is_none()).then(|| air_combat::again(app))));
        let hud_visible = !app.start.bare && !app.driven;
        let cockpit = app.flight.camera == flight::Camera::Cockpit && !hidden;
        let sight = veil::sight(app);
        let ui = (hud_visible || cockpit || !sight.is_clear()).then(|| {
            let mut frame = render::ui::Frame::new(app.renderer.size(), app.pause.is_some());
            if cockpit && app.pause.is_none() && let Some(panel) = &app.entries[app.entry].panel {
                instruments::draw(&mut frame, panel, &telemetry, &automatics_shown(&app.flight, &telemetry), drive.as_ref(),
                    app.flight.state.omega, app.visual.model.aircraft.pilot_eye + scene::lean(&app.flight).as_vec3(), view.camera_rot.conjugate() * view.aircraft_rot, view.fov_y,
                    &mut |frame, rect| cockpit_map::draw(app, frame, rect, &telemetry, view.sun.direction));
            }
            veil::draw(&mut frame, &sight);
            if !hud_visible { return frame; }
            frame.text_size = pause::text_size(app);
            pause::draw(app, &mut frame);
            ending::draw(app, &mut frame);
            air_combat::draw(app, &view, &mut frame);
            nose_mark::draw(app, &telemetry, &mut frame);
            tutorial::draw(app, &view, &mut frame);
            lesson::draw(app, &view, &mut frame);
            pause::draw_actions(app, &mut frame);
            frame
        });
        app.renderer.set_ui(ui);
        let stats = app.renderer.render(&View {
            terrain: selection.draws,
            landmarks: standing.draws.iter().map(|&level| landmarks::key(level)).collect(),
            casters: standing.casters.iter().map(|&level| landmarks::key(level)).collect(),
            cascaded: standing.cascaded.clone().map(|levels| levels.into_iter().map(landmarks::key).collect()),
            bridges: spanning.draws.iter().map(|&id| bridges::key(id)).chain(built.draws.iter().map(|&id| buildings::key(id))).collect(),
            bridge_casters: spanning.casters.iter().map(|&id| bridges::key(id)).chain(built.casters.iter().map(|&id| buildings::key(id))).chain(built.far.iter().map(|&id| buildings::far_key(id))).collect(),
            bridge_cascaded: std::array::from_fn(|k| spanning.cascaded[k].iter().map(|&id| bridges::key(id)).chain(built.cascaded[k].iter().map(|&id| buildings::cast_key(id, k))).collect()),
            pavement,
            ev100: app.exposure.ev100,
            pale: view.pale.max(sight.grey as f32),
            aircraft_drawn: !hidden,
            clouds,
            aircraft_cloud_light: cloud_light,
            rain,
            // A still picture's clouds settle faster: what a frame of it
            // marches is the same whenever it is marched.
            clouds_back_to_back: app.still && complete,
            clouds_still: app.still,
            fight: burning::picture(&app.burning, air_combat::picture(app)),
            ..view
        });
        // The light of the brightest glare, if any, for a test or a shot to
        // say: its distance and place from the eye, how far over the
        // faintest glare drawn it is, and what draws it.
        let glare = stats.glare_light.map_or_else(
            || "none".to_string(),
            |(at, ratio, passes)| format!("{:.1} m at {:.1},{:.1},{:.1}, {:.2} times the faintest, by {}", at.length(), at.x, at.y, at.z, ratio, if passes { "the passes" } else { "its quad" }),
        );
        if platform::body(&app.window, "data-glare").as_deref() != Some(glare.as_str()) {
            set_body(&app.window, "data-glare", Some(&glare));
        }
        // Which light's shaders drew it, for tests (`Renderer::light`).
        let spare = format!("{}{}", app.renderer.spare_said(), if app.renderer.waiting_for_pipelines() { ", waited for" } else { "" });
        if platform::body(&app.window, "data-spare").as_deref() != Some(spare.as_str()) {
            set_body(&app.window, "data-spare", Some(&spare));
        }
        let light = app.renderer.daylight().name();
        if platform::body(&app.window, "data-daylight").as_deref() != Some(light) {
            set_body(&app.window, "data-daylight", Some(light));
            set_body(&app.window, "data-pipelines-made", Some(&app.renderer.pipelines_made().to_string()));
        }
        laps.lap("render: view");
        let drawn = laps.took.iter().chain(&stats.cpu_laps).copied().collect::<Vec<_>>();
        // The frame's CPU time: the page's laps, whose "render: view"
        // holds the renderer's own (`drawn` lists both, for the
        // telemetry), less the wait for the surface's texture, which is
        // the display's (`render::ACQUIRE`).
        let acquire: f64 = stats.cpu_laps.iter().filter(|(lap, _)| *lap == render::ACQUIRE).map(|(_, ms)| ms).sum();
        let cpu = laps.took.iter().map(|(_, ms)| ms).sum::<f64>() - acquire;
        if let Some(sender) = app.telemetry.as_mut().filter(|_| !stats.passes.is_empty()) {
            if !sender.first_frame {
                sender.first_frame = true;
                beacon::ended("first frame", "");
            }
            if let Some(survey) = app.survey.as_mut().filter(|s| !s.done) {
                // A survey's GPU times by frame, each that of the step that
                // drew it (`Survey::submitted`).
                if let Some(timing) = survey.timing() {
                    survey.submitted.insert(number, timing);
                }
                sender.tally.frame(now, &drawn, None);
                for (frame, ms, passes) in app.renderer.take_gpu_frame_times() {
                    let label = survey.submitted.remove(&frame);
                    if survey.step.is_none() && app.completed {
                        survey.steady.push_back(ms);
                        while survey.steady.len() > 5 {
                            survey.steady.pop_front();
                        }
                    }
                    if label.is_some() && label == survey.timing() {
                        survey.arrived += 1;
                        survey.step_tally.rendered.push(now);
                        survey.step_tally.gpu_time(&passes, ms);
                        survey.step_tally.label(label);
                    }
                    // The wall-clock second has the time too, unlabelled:
                    // a step's record is its own (`beacon::send_step`).
                    sender.tally.gpu_time(&passes, ms);
                }
            } else {
                let passes: Vec<(&str, f64)> = stats.passes.iter().filter_map(|p| Some((p.name, p.gpu_ms?))).collect();
                sender.tally.frame(now, &drawn, stats.gpu_ms().map(|ms| (passes.as_slice(), ms)));
                sender.tally.label(app.survey.as_ref().and_then(Survey::timing));
            }
            sender.drawn = (stats.triangles(), stats.draw_calls(), stats.memory_bytes());
            let camera = sim::geodesy::from_ecef(view.camera_pos);
            sender.camera = [camera.lat.to_degrees(), camera.lon.to_degrees(), camera.height];
        }
        if !stats.passes.is_empty() {
            app.cpu_laps = drawn;
            app.frame_ms.0 = cpu;
        }
        // Nothing was drawn if the surface was not ready.
        if !stats.passes.is_empty() && !app.driven {
            let [given, done]: [std::sync::Arc<std::sync::atomic::AtomicU64>; 2] = Default::default();
            let say = |at: &std::sync::Arc<std::sync::atomic::AtomicU64>| {
                let (at, now) = (at.clone(), platform::shared_clock());
                move || at.store(now().to_bits(), std::sync::atomic::Ordering::Release)
            };
            app.renderer.on_drawn(say(&given), say(&done));
            app.drawing.push(InFlight { given, cpu, done });
            app.given = now;
            app.rendered = true;
        }
        if let Some(luminances) = &stats.probed {
            let (width, height) = app.renderer.size();
            let reading = measure::probe(&app.measuring.probe, luminances, probe_view, width, height);
            set_body(&app.window, "data-probe", serde_json::to_string(&reading).ok().as_deref());
            app.measuring.probe_read = true;
        }
        if app.frame % 30 == 0 {
            set_body(
                &app.window,
                "data-frame",
                Some(&format!(
                    "page {} drawn {} from {} metering {} read {} surface {} in flight {} rested {:?} settled {}",
                    app.frame,
                    app.renderer.frame(),
                    app.picture_from,
                    app.renderer.metering(),
                    stats.metered.map_or(-1, |r| r.frame as i64),
                    app.renderer.surface_said(),
                    app.drawing.len(),
                    app.rested.as_ref().map(|r| r.1),
                    app.settled
                )),
            );
        }
        // Where the exposure stands, for telemetry: the readings that
        // came, and the last of them.
        if let Some(sender) = app.telemetry.as_mut() {
            sender.exposure(app.exposure, app.exposure_held, stats.metered, app.renderer.meter_failures());
        }
        if let Some(reading) = stats.metered.filter(|reading| reading.frame >= meters_from(app) && !app.exposure_held && !app.flight.wreck.is_some_and(|wreck| wreck.dazzles())) {
            let before = app.exposure.ev100;
            app.exposure = render::metering::update(app.exposure, reading, dt, app.still);
            app.exposure.settled &= reading.frame >= app.picture_from;
            // A still whose exposure goes round for good is a fault: said
            // at once, with where it stands, not waited on.
            if app.still && app.exposure.steps > render::metering::STILL_STEPS {
                panic!(
                    "the still's exposure did not settle in {} steps: EV {:.4}, the last reading asking for {:.4} of a frame at {:.4}",
                    render::metering::STILL_STEPS,
                    app.exposure.ev100,
                    render::metering::target(reading),
                    reading.ev100
                );
            }
            // Where the exposure stands, for a test that waits on it to
            // say why it waited: EV now, the reading's, settled; and the
            // picture's log-average luminance and what the eye adapts
            // to, cd/m², which is more where ISO 2720's floor holds it.
            set_body(
                &app.window,
                "data-exposure",
                Some(&format!(
                    "{:.4} read {:.4} at {:.4} frame {}{} picture {:.4} adapting {:.4}",
                    app.exposure.ev100,
                    render::metering::target(reading),
                    reading.ev100,
                    reading.frame,
                    if app.exposure.settled { " settled" } else { "" },
                    reading.picture.exp2(),
                    render::metering::adapting_luminance(reading)
                )),
            );
            // A still's clouds are kept as exposed light: far from the
            // exposure they were gathered at, they are gathered again.
            if app.still && app.exposure.ev100 != before {
                app.renderer.reexpose(app.exposure.ev100);
            }
        }
        // Nothing was drawn if the surface was not ready; keep the last counts.
        if !stats.passes.is_empty() {
            app.hud.set("triangles", &format!("{:.0}", stats.triangles() as f64 / 1000.0));
            app.hud.set("draws", &stats.draw_calls().to_string());
            app.hud.set("memory", &format!("{:.0}", stats.memory_bytes() as f64 / (1 << 20) as f64));
            app.counted_bytes = stats.memory_bytes();
            if app.film == Film::Timed {
                app.film_draws.clone_from(&stats.draws);
            }
            // The tiles the device's memory leaves room for, judged once a
            // second from what the frame holds: what the start made, and
            // the landmarks', bridges' and buildings' buffers.
            if app.budget.is_some() && now - app.tiles_judged >= 1000.0 {
                app.tiles_judged = now;
                let fixed = render::memory::sum(&render::account(app.renderer.size(), app.renderer.scale(), app.renderer.tuning(), true), None);
                let tiles = stats.tiles_held as u64 * render::tile_bytes();
                let others = (stats.vertex_bytes + stats.index_bytes + stats.table_bytes).saturating_sub(tiles);
                app.keep_tiles = render::memory::tile_cap(app.budget, fixed, others, render::tile_bytes(), KEEP_TILES);
            }
            // The targets made, and as accounted (`render::account`):
            // for `//app:drawing_test` (tests/memory.rs) to hold the one to the other.
            if stats.target_bytes != app.targets_shown {
                app.targets_shown = stats.target_bytes;
                let items = render::account(app.renderer.size(), app.renderer.scale(), app.renderer.tuning(), app.renderer.clouded());
                let accounted: u64 = items.iter().filter(|item| item.target).map(|item| item.bytes).sum();
                set_body(&app.window, "data-targets", Some(&format!("{{\"made\":{},\"accounted\":{accounted},\"all\":{}}}", stats.target_bytes, render::memory::sum(&items, None))));
            }
            if let Some(ms) = stats.gpu_ms() {
                if let Some(fidelity) = app.fidelity.as_mut() {
                    fidelity.gpu_timed = Some(ms);
                }
                app.pass_gpu_ms = stats.passes.iter().filter_map(|p| Some((p.name, p.gpu_ms?))).collect();
                app.frame_ms.1 = Some(ms);
                let shown = hud::smooth(app.gpu_ms, ms);
                app.gpu_ms = Some(shown);
                app.hud.set("gpu-ms", &format!("{shown:.1}"));
            }
            if settled {
                measure(app, &stats, counting);
            }
        }
    }
    app.hud.show(&hud::readouts(&app.flight, &telemetry, load_factor, hud::waits_for(waiting), (app.combat.is_none() && app.tutorial.is_none()).then(|| air_combat::again(app))));
    pause::publish(app);
    keeps
}

/// Whether the clouds' noise is there. It is asked for when the picture is
/// first complete or the weather has cloud, whichever is first, and
/// installed in the frame after it has come. `data-cloud-noise` says
/// `asked` and then `there`, for tests.
fn cloud_noise(app: &mut App) -> bool {
    match &app.noise {
        Noise::There => return true,
        Noise::Absent if app.completed || app.flight.weather.clouds.any() => {
            let coming = Rc::new(RefCell::new(None));
            app.noise = Noise::Asked(coming.clone());
            set_body(&app.window, "data-cloud-noise", Some("asked"));
            platform::spawn(async move {
                let got = assets::cloud_noise(&assets::labelled(assets::CLOUD_NOISE)).await.map_err(|e| said(&e));
                *coming.borrow_mut() = Some(got);
            });
        }
        Noise::Absent => {}
        // The page stops with the reason; the program ends.
        Noise::Failed(why) if app.flight.weather.clouds.any() => {
            let why = why.clone();
            stop(app, &why);
        }
        Noise::Failed(_) => {}
        Noise::Asked(coming) => {
            let Some(got) = coming.borrow_mut().take() else { return false };
            match got.and_then(|bytes| app.renderer.set_cloud_noise(&bytes)) {
                Ok(()) => {
                    app.noise = Noise::There;
                    set_body(&app.window, "data-cloud-noise", Some("there"));
                    // Nothing drawn has changed: a sky with cloud
                    // waited for it, and its picture was not complete.
                    return true;
                }
                Err(why) => app.noise = Noise::Failed(why),
            }
        }
    }
    false
}

/// Works out where the marine layer reaches again when the heightfield
/// or the marine layer has changed, and gives it to the renderer.
fn marine(app: &mut App) {
    let wanted = app.flight.weather.clouds.marine.filter(|_| matches!(app.noise, Noise::There));
    let built = if wanted.is_some() { app.marine.is_some() } else { app.marine.is_none() };
    if wanted == app.marine_for && built {
        return;
    }
    let Some(field) = &app.heightfield else {
        return;
    };
    app.marine = heightfield::marine(field, &app.terrain.borrow().tiles, &app.geoid, &app.flight.weather);
    app.marine_for = wanted;
    app.renderer.set_marine(app.marine.as_ref().map_or(&[][..], |m| &m.points));
    redrawn(app);
}

/// The clouds as the camera sees them this frame, and how much of the
/// sun reaches the aircraft through them; with what the page says of
/// them at the aircraft: the visibility and the METAR's groups in
/// `data-clouds` for tests.
fn clouds_at(app: &mut App, view: &View, flight: &Flight, t: &sim::Telemetry) -> (Option<clouds::field::Setup>, f32) {
    let weather = &flight.weather;
    // The haze's visibility at the aircraft's height: its extinction
    // falls off with height as the haze does.
    let haze = weather.aerosol.visibility * (t.altitude.max(0.0) / weather.aerosol.scale_height).exp();
    let (setup, report) = if weather.clouds.any() && matches!(app.noise, Noise::There) {
        let up = (view.camera_pos / view.camera_pos.length()).normalize();
        let sun = view.sun.direction.as_dvec3().normalize();
        let setup = clouds::field::Setup::new(&weather.clouds, weather.wind, flight.utc, view.camera_pos, sun.dot(up).clamp(-1.0, 1.0).asin());
        let (lat, lon) = (t.lat.to_degrees(), t.lon.to_degrees());
        let sea = app.geoid.height(lat, lon);
        let ground = app.terrain.borrow().tiles.height(lat, lon).unwrap_or(sea) - sea;
        let offset = flight.state.pos - view.camera_pos;
        let report = clouds::report::report(&setup, app.marine.as_ref(), offset, t.altitude, ground, sun, haze);
        (Some(setup), Some(report))
    } else {
        (None, None)
    };
    let visibility = report.as_ref().map_or(haze, |r| r.visibility);
    app.hud.set(
        "vis",
        &if visibility >= 10_000.0 { format!("{:.0}K", (visibility / 1000.0).min(99.0)) } else { format!("{:.0}", (visibility / 10.0).round() * 10.0) },
    );
    let shown = serde_json::json!({
        "visibility": visibility.round(),
        "extinction": report.as_ref().map_or(0.0, |r| r.extinction),
        "metar": report.as_ref().map_or_else(|| "9999 NSC".to_string(), |r| r.metar.clone()),
        "sunlight": report.as_ref().map_or(1.0, |r| (r.sunlight * 1000.0).round() / 1000.0),
    })
    .to_string();
    if shown != app.clouds_shown {
        set_body(&app.window, "data-clouds", Some(&shown));
        app.clouds_shown = shown;
    }
    (setup, report.map_or(1.0, |r| r.sunlight as f32))
}

/// The rain about the camera, none where it is dry; `through` is the
/// aircraft's velocity through the air, body axes, m/s.
fn rain_at(app: &mut App, view: &View, flight: &Flight, through: [f64; 3], clouds: Option<&clouds::field::Setup>) -> Option<render::rain::Rain> {
    app.rain = clouds.map_or(0.0, |setup| clouds::rain::rate(setup, glam::DVec3::ZERO, view.ground.altitude));
    let s = &flight.state;
    let rides = flight.camera != flight::Camera::Observer;
    (app.rain > 0.0).then(|| render::rain::Rain {
        rate: app.rain as f32,
        air: (s.vel - s.att * glam::DVec3::from_array(through)).as_vec3(),
        camera: if rides { s.vel.as_vec3() } else { glam::Vec3::ZERO },
        canopy: (flight.camera == flight::Camera::Cockpit).then(|| s.att.as_quat()),
    })
}

/// A print of everything a frame is drawn from, for telling whether the
/// next would be the same picture: where the camera and the aircraft
/// are and how each part of it lies, the sun, the moon, the time, the
/// wind, the exposure, the lights as each shows now, the picture's
/// size, and what of the world is drawn (`drawn`, as text).
fn resting(view: &View, ev100: f32, hidden: bool, size: (u32, u32), clouds: bool, drawn: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut print = std::collections::hash_map::DefaultHasher::new();
    let mut number = |x: f64| x.to_bits().hash(&mut print);
    for v in [view.camera_pos, view.aircraft_pos] {
        v.to_array().into_iter().for_each(&mut number);
    }
    for q in [view.camera_rot, view.aircraft_rot] {
        q.to_array().into_iter().for_each(|x| number(x as f64));
    }
    for node in &view.aircraft_nodes {
        node.to_cols_array().into_iter().for_each(|x| number(x as f64));
    }
    for v in [view.sun.direction, view.sun.illuminance, view.moon.direction, view.moon.illuminance, view.night] {
        v.to_array().into_iter().for_each(|x| number(x as f64));
    }
    for x in [view.fov_y as f64, view.utc, view.wind.x, view.wind.y, ev100 as f64, view.moon_disc as f64] {
        number(x);
    }
    // The lights drawn as points, as each is now (a flash, a switch),
    // and the lights that light what they shine on.
    for lamp in &view.lamps {
        for v in [lamp.offset, lamp.day, lamp.twilight, lamp.night] {
            v.to_array().into_iter().for_each(|x| number(x as f64));
        }
    }
    for spot in &view.spots {
        for v in [spot.offset, spot.axis, spot.peak] {
            v.to_array().into_iter().for_each(|x| number(x as f64));
        }
    }
    view.city_light.to_array().into_iter().for_each(|x| number(x as f64));
    (hidden, size, clouds, drawn).hash(&mut print);
    print.finish()
}

/// Tells the page and its tools that the picture is no longer settled:
/// what was measured was of a picture that is no longer the one.
fn unsettle(app: &mut App) {
    app.settled = false;
    set_body(&app.window, "data-settled", Some("false"));
    let Measuring { overdraw, .. } = app.measuring;
    let probe = std::mem::take(&mut app.measuring.probe);
    app.measuring = Measuring {
        overdraw,
        probe,
        ..Measuring::default()
    };
    set_body(&app.window, "data-stats", None);
    set_body(&app.window, "data-probe", None);
}

/// What is drawn has changed, as the eye would see it change (tiles of
/// the glow field, the heightfield's shadows, the marine layer): the
/// meter's readings of frames drawn before are not used, and the
/// exposure is not settled until one drawn since agrees with it, so that
/// a still is not taken at an exposure that a picture without the change
/// asked for.
fn redrawn(app: &mut App) {
    app.picture_from = app.renderer.frame();
    // How often, for a test that waits on the picture to say why.
    app.redrawn += 1;
    set_body(&app.window, "data-redrawn", Some(&format!("{} times, last at frame {}", app.redrawn, app.picture_from)));
    if !app.exposure_held {
        app.exposure.settled = false;
    }
}

/// The first frame whose reading may move the exposure. A picture that is
/// to be the same each time (`same_each_time`) takes only those of the whole picture. A flight
/// takes each one of its scene: what it sees may take a minute to load, or
/// never end while it flies on, and the light where the camera is, which a
/// reading holds as well, is right from the first frame
/// (`render::metering::adapting_luminance`).
fn meters_from(app: &App) -> u64 {
    if same_each_time(app) { app.picture_from } else { app.scene_from }
}

/// Whether the picture is to be the same each time it is drawn, however
/// its files came.
fn same_each_time(app: &App) -> bool {
    app.still || app.driven || app.hold_exposure || app.film == Film::Exact
}

/// Starts the picture afresh after a change that is a cut, not something
/// the eye watches happen: another time of day, other weather, another
/// aircraft, a new start. The meter's readings of frames drawn before it
/// are of another picture and are not used; the first reading after it
/// sets the exposure at once, as a page's first picture's does; and the
/// page is told at once that the picture is not settled, so that nothing
/// takes the frames in between, at the old exposure, for the new picture.
fn repicture(app: &mut App) {
    app.picture_from = app.renderer.frame();
    app.scene_from = app.picture_from;
    // Nor are the clouds kept from frames before it.
    app.renderer.drop_kept_clouds();
    app.exposure_held = false;
    app.exposure = render::metering::Exposure {
        metered: false,
        settled: false,
        steps: 0,
        ..app.exposure
    };
    if app.settled {
        unsettle(app);
    }
}

/// Tells the tools that measure the page what a frame of the complete
/// picture took: see `measure.rs`. `counting` says whether the count of
/// the scene's shading is to be waited for.
fn measure(app: &mut App, stats: &render::Stats, counting: bool) {
    let measuring = &mut app.measuring;
    // The count is of the scene's pass, whose draws' coverage is not
    // known otherwise.
    // A draw counted, not one that fills its target, whose coverage is
    // known without counting (the hybrid's depth prime): `work` is the
    // count's alone.
    if stats.draws.iter().any(|draw| perf::is_counted_scene(draw.pass) && draw.work.is_some()) {
        measuring.counted = Some(stats.draws.clone());
    }
    if counting && measuring.counted.is_none() {
        return;
    }
    let draws = measuring.counted.as_ref().unwrap_or(&stats.draws);
    let counts = measure::counts(app.renderer.backend(), app.renderer.size(), stats, draws, app.buildings_drawn.clone(), app.terrain_drawn.clone(), app.pavement_drawn.clone());
    if !measuring.published {
        measuring.published = true;
        set_body(&app.window, "data-stats", serde_json::to_string(&counts).ok().as_deref());
    }
}

/// How many frames a tile may go unused before it is dropped, and how
/// many tiles are kept regardless.
const KEEP_FRAMES: u64 = 600;
const KEEP_TILES: usize = 160;
/// The frames the GPU may still be drawing when the page lets go of
/// something: what was used in them is not let go of.
const IN_FLIGHT: u64 = 3;

/// Drops tiles, and their meshes, that have been of no use for a while;
/// and where more are held than the device's memory allows
/// (`App::keep_tiles`), those not used this frame, the longest unused
/// first, until they are within it.
fn forget_unused(app: &mut App) {
    let mut cache = app.terrain.borrow_mut();
    let mut loaded: Vec<TileId> = cache.tiles.loaded().collect();
    let keep = app.keep_tiles.min(KEEP_TILES);
    if loaded.len() <= keep {
        return;
    }
    let mut loaded: Vec<(TileId, u64)> = loaded.drain(..).map(|id| (id, held::idle(&mut app.last_used, id, app.frame))).collect();
    loaded.sort_by_key(|&(_, idle)| std::cmp::Reverse(idle));
    let mut held = loaded.len();
    let budgeted = app.budget.is_some();
    for (id, idle) in loaded {
        // Not drawn in the frames the GPU may still be drawing.
        if idle > KEEP_FRAMES || (budgeted && held > app.keep_tiles && idle > IN_FLIGHT) {
            held -= 1;
            cache.remove(id);
            app.last_used.remove(&id);
            if app.meshes.remove(&id).is_some() {
                app.renderer.drop_tile(terrain_view::key(id));
            }
        }
    }
}

/// Draws frames from now on: one each time the browser is ready to show
/// one, or, for a page that is `driven`, only when asked, by two
/// functions of the window:
///
/// - `ezfsFrame()` draws one frame before it returns, and says
///   whether its picture is one to keep: complete and settled, with no
///   step still to take. The picture is on the canvas until the task
///   that called ends, for the caller to take (`new VideoFrame(canvas)`).
/// - `ezfsBusy()` says whether the GPU is still drawing what it
///   had been asked for when this was first called, or first called
///   after it last said no (`Renderer::when_drawn`). Calling it until
///   it says no is what to wait for between frames, when there is
///   something to wait for, in place of the display's next frame.
///
/// - `ezfsGpuTimes()` gives the GPU time, ms, of each frame kept
///   (one for which `ezfsFrame()` said so) whose time has arrived
///   since it was last called, in the order they were drawn, as an
///   array of `[n, ms, passes]`, n counting the frames kept from 0 and
///   `passes` each pass's own time by name; or null where the GPU's time is not measured (WebGPU
///   without `timestamp-query`). It is the time from the start of the
///   frame's first pass to the end of its last, from timestamp queries,
///   as `/bench` has it (`render::Stats::gpu_ms`); it arrives a few
///   frames after the frame is drawn, and a frame drawn while four
///   others' are on their way is not timed (`gpu::TIMED_AT_ONCE`).
///
/// - `ezfsCpuLaps()` gives what the last frame drawn took of the
///   page's own time, ms, step by step, as an object by the steps'
///   names, the renderer's as `render: ...` (`render::Laps`).
///
/// A driven page is paced by whoever calls, not by the display: a tool
/// that films it takes frames as fast as they are drawn.
/// `ezfs-driven` on the document says the functions are there.
#[cfg(target_arch = "wasm32")]
fn animate(app: Shared) {
    if app.borrow().driven {
        let window = app.borrow().window.clone();
        app.borrow_mut().renderer.keep_gpu_frame_times();
        // The renderer's numbers of the frames kept whose GPU times are
        // still to be given, each with its place among the frames kept,
        // and how many have been kept.
        let kept: Rc<RefCell<(std::collections::BTreeMap<u64, u32>, u32)>> = Rc::default();
        let draw = Closure::<dyn FnMut() -> bool>::new({
            let (app, window, kept) = (app.clone(), window.clone(), kept.clone());
            move || {
                let mut app = app.borrow_mut();
                let number = app.renderer.frame();
                let keep = frame(&mut app, clock(&window));
                if keep && app.renderer.frame() > number {
                    let (waiting, count) = &mut *kept.borrow_mut();
                    waiting.insert(number, *count);
                    *count += 1;
                }
                keep
            }
        });
        let gpu_times = Closure::<dyn FnMut() -> JsValue>::new({
            let app = app.clone();
            move || {
                let mut app = app.borrow_mut();
                if !app.renderer.times_passes() {
                    return JsValue::NULL;
                }
                let (waiting, _) = &mut *kept.borrow_mut();
                let times = app.renderer.take_gpu_frame_times().into_iter();
                let times = times.filter_map(|(number, ms, passes)| {
                    let n = waiting.remove(&number)?;
                    let each = js_sys::Object::new();
                    for (name, ms) in passes {
                        let _ = js_sys::Reflect::set(&each, &JsValue::from_str(name), &JsValue::from_f64(ms));
                    }
                    Some(js_sys::Array::of3(&JsValue::from(n), &JsValue::from_f64(ms), &each))
                });
                times.collect::<js_sys::Array>().into()
            }
        });
        let cpu_laps = Closure::<dyn FnMut() -> JsValue>::new({
            let app = app.clone();
            move || {
                let laps = js_sys::Object::new();
                for (name, ms) in &app.borrow().cpu_laps {
                    let _ = js_sys::Reflect::set(&laps, &JsValue::from_str(name), &JsValue::from_f64(*ms));
                }
                laps.into()
            }
        });
        let busy = Closure::<dyn FnMut() -> bool>::new({
            let mut watched: Option<std::sync::Arc<std::sync::atomic::AtomicBool>> = None;
            move || {
                let drawn = watched.take().unwrap_or_else(|| app.borrow().renderer.when_drawn());
                let busy = !drawn.load(std::sync::atomic::Ordering::Acquire);
                watched = busy.then_some(drawn);
                busy
            }
        });
        let _ = js_sys::Reflect::set(&window, &JsValue::from_str("ezfsFrame"), draw.as_ref());
        let _ = js_sys::Reflect::set(&window, &JsValue::from_str("ezfsBusy"), busy.as_ref());
        let _ = js_sys::Reflect::set(&window, &JsValue::from_str("ezfsGpuTimes"), gpu_times.as_ref());
        let _ = js_sys::Reflect::set(&window, &JsValue::from_str("ezfsCpuLaps"), cpu_laps.as_ref());
        cpu_laps.forget();
        draw.forget();
        busy.forget();
        gpu_times.forget();
        mark(&window, "driven");
        if let (Some(document), Ok(event)) = (window.document(), web_sys::Event::new("ezfs-driven")) {
            let _ = document.dispatch_event(&event);
        }
        return;
    }
    let callback: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Rc::new(RefCell::new(None));
    let next = callback.clone();
    let window = app.borrow().window.clone();
    // The same GPU completion probe on live pages lets hosts wait for a
    // menu's pixels, rather than only its input/state update.
    let busy = Closure::<dyn FnMut() -> bool>::new({
        let app = app.clone();
        let mut watched: Option<std::sync::Arc<std::sync::atomic::AtomicBool>> = None;
        move || {
            let drawn = watched.take().unwrap_or_else(|| app.borrow().renderer.when_drawn());
            let busy = !drawn.load(std::sync::atomic::Ordering::Acquire);
            watched = busy.then_some(drawn);
            busy
        }
    });
    let _ = js_sys::Reflect::set(&window, &JsValue::from_str("ezfsBusy"), busy.as_ref());
    busy.forget();
    let request = move |window: &Window, callback: &Closure<dyn FnMut(f64)>| {
        let _ = window.request_animation_frame(callback.as_ref().unchecked_ref());
    };
    *callback.borrow_mut() = Some(Closure::new({
        let window = window.clone();
        // The frame rate shown is of the frames the GPU has finished:
        // `frame` renders none while the GPU still has its share, and
        // counting the calls said sixty where it drew ten.
        let mut called: Option<f64> = None;
        app.borrow_mut().counts_drawn = true;
        move |now: f64| {
            let app = &mut *app.borrow_mut();
            frame(app, now);
            let drawn = std::mem::take(&mut app.finished);
            let (frames, rate) = hud::count_drawn(app.frames, drawn, called.map_or(0.0, |last| (now - last) / 1000.0));
            called = Some(now);
            app.frames = frames;
            app.counted += u64::from(drawn);
            if let Some(rate) = rate.filter(|rate| *rate > 0.0) {
                app.hud.set("fps", &format!("{rate:.0}"));
                app.hud.set("frame-ms", &format!("{:.1}", 1000.0 / rate));
            }
            if let Some(sender) = &mut app.telemetry {
                sender.tally.call(drawn, app.rendered, app.drawing.len());
            }
            beacon::tick(app, now);
            resume::tick(app, now);
            if let Some(callback) = next.borrow().as_ref() {
                request(&window, callback);
            }
        }
    }));
    if let Some(callback) = callback.borrow().as_ref() {
        request(&window, callback);
    }
}

#[cfg(target_arch = "wasm32")]
fn listen<E>(window: &Window, event: &str, handler: impl Fn(E) + 'static)
where
    E: wasm_bindgen::convert::FromWasmAbi + 'static,
{
    let closure = Closure::<dyn Fn(E)>::new(handler);
    let _ = window.add_event_listener_with_callback(event, closure.as_ref().unchecked_ref());
    closure.forget();
}

#[cfg(target_arch = "wasm32")]
fn watch_keyboard(app: &Shared) {
    let window = app.borrow().window.clone();
    listen(&window, "keydown", {
        let app = app.clone();
        move |event: KeyboardEvent| {
            if event.ctrl_key() || event.meta_key() || event.alt_key() {
                return;
            }
            let (code, key) = (event.code(), event.key());
            let app = &mut *app.borrow_mut();
            // The first Escape lets go of the mouse, and pauses nothing.
            if mouse::key(app, &code, event.time_stamp()).is_some() {
                event.prevent_default();
                return;
            }
            // Enter is kept as held while the menu has it: RESET ALL is
            // held (`tune::hold`).
            if code == "Enter" || code == "NumpadEnter" {
                app.keys.insert(code.clone());
            }
            if pause::key(app, &code, &key, event.repeat()) {
                event.prevent_default();
                return;
            }
            if during_setup(app, &code) {
                event.prevent_default();
                return;
            }
            if pause::actions_key(app, &code, event.repeat()) {
                event.prevent_default();
                return;
            }
            if !event.repeat() {
                if let Some(command) = input::key_command_at(air_combat::commanded(app), &code, &key) {
                    // A menu that opens with its field in focus does not
                    // get the key that opened it typed into the field.
                    if matches!(command, Command::Menu(_)) {
                        event.prevent_default();
                    }
                    obey(app, command);
                }
            }
            // Keep the browser from scrolling or navigating on flight keys.
            if code.starts_with("Arrow") || code.starts_with("Page") || code == "Space" || code == "Backspace" || (code == "Tab" && app.combat.is_some()) {
                event.prevent_default();
            }
            app.keys.insert(code);
        }
    });
    listen(&window, "keyup", {
        let app = app.clone();
        move |event: KeyboardEvent| {
            let (code, keys) = (event.code(), &mut app.borrow_mut().keys);
            keys.remove(&code);
            // macOS does not say that a key was let go of while Command
            // was down: with Command, all are let go of.
            if code.starts_with("Meta") {
                keys.clear();
            }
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
            app.setup_note = "The simulator does not find a gamepad. Press a button on the gamepad. Then press M again. \
                              Press Esc to close this message."
        }
    }
}

/// A start, on the runway, on final or where the page was asked to
/// start, made on the terrain that was loaded when it was asked for.
/// The ground at the runway may then be coarser than the finest, or
/// not loaded at all, after a flight elsewhere: the aircraft would
/// stand above the real runway, or in it, and crash on the first step.
/// So the flight is held (`frame`) until the finest terrain is loaded
/// at the points the start stands on, and the start made again on it.
#[derive(Clone, Copy, Debug)]
enum Placing {
    /// At the site's runway.
    Runway(flight::Runway),
    /// The start the page was asked for (`start::flight`), at the place
    /// it asks for.
    Start,
    /// A round of Air Combat (`air_combat::start`).
    Round,
    /// The flight `before` taken to a place, degrees (`session::teleport`).
    There { lat: f64, lon: f64, before: flight::Flight },
}

impl Placing {
    /// Where the ground must be the finest, degrees: the start of the
    /// runway and its end, and the way to it of a start on final; or the
    /// place asked for.
    fn points(self, start: &start::Start, site: &Site) -> Vec<(f64, f64)> {
        match self {
            Placing::Runway(runway) => {
                let way = (runway == flight::Runway::Final).then(|| flight::final_approach(site));
                [site.start(), site.on_centreline(-site.length / 2.0)].into_iter().chain(way.into_iter().flatten()).map(|p| (p.lat.to_degrees(), p.lon.to_degrees())).collect()
            }
            Placing::Start => vec![start::place(start, site)],
            Placing::Round | Placing::There { .. } => Vec::new(),
        }
    }

    /// And where the round of Air Combat that is played with it needs it.
    fn all_points(self, app: &App, tiles: &terrain::Tiles) -> Vec<(f64, f64)> {
        if let Placing::There { .. } = self {
            return self.low(app, tiles).iter().map(|p| (p.lat.to_degrees(), p.lon.to_degrees())).collect();
        }
        let field = air_combat::plays(app).then(|| lesson::ground_points(app).unwrap_or_else(|| ::combat::field::ground_points(&air_combat::place(&app.site))));
        self.points(&app.start, &app.site).into_iter().chain(field.into_iter().flatten().map(|(lat, lon)| (lat.to_degrees(), lon.to_degrees()))).collect()
    }

    /// The places that a flight taken elsewhere must clear.
    fn low(self, app: &App, tiles: &terrain::Tiles) -> Vec<sim::Geodetic> {
        let Placing::There { lat, lon, before } = self else { return Vec::new() };
        teleport::low(&app.aircraft, &before, lat.to_radians(), lon.to_radians(), |lat, lon| tiles.height(lat.to_degrees(), lon.to_degrees()))
    }
}

/// The start of `placing`, nothing solved yet: to solve it takes the time of
/// several frames. `highest`: the ellipsoid height, m, of what stands by the
/// way of a flight taken elsewhere, as far as it is known.
fn beginning(app: &App, earth: &Earth, placing: Placing, highest: Option<f64>) -> flight::Beginning {
    match placing {
        Placing::Runway(runway) => flight::begin(&app.aircraft, earth, &app.site, runway),
        Placing::Round => air_combat::start(app, earth),
        Placing::Start => start::begin(&app.start, &app.aircraft, earth, &app.site),
        Placing::There { lat, lon, before } => teleport::begin(&app.aircraft, earth, &before, lat.to_radians(), lon.to_radians(), highest),
    }
}

/// The flight `made` for the start of `placing`, with what it keeps of the
/// flight before.
fn begun(app: &App, earth: &Earth, placing: Placing, made: flight::Flight) -> flight::Flight {
    let before = &app.flight;
    match placing {
        Placing::Runway(_) => flight::started_again(before, made),
        Placing::There { before, .. } => teleport::arrived(&app.aircraft, earth, &before, made),
        // Without lights, by which the enemies would find it at night, but for
        // those that the address asks for.
        Placing::Round => {
            let lights = Some(app.start.lights).filter(|&l| l != flight::Switches::default());
            flight::Flight { lights: lights.unwrap_or(flight::Switches { exterior: false, landing: false }), ..flight::started_again(before, made) }
        }
        Placing::Start => flight::Flight {
            camera: before.wreck.map_or(before.camera, |wreck| wreck.camera),
            lights: before.lights,
            loads: before.loads,
            ..start::finished(&app.start, &app.aircraft, earth, made, before.utc)
        },
    }
}

/// Whether the flight is to be put at a place: a start, or a step of the
/// tutorial.
fn places(app: &App) -> bool {
    app.placing.is_some() || !tutorial::ground_points(app).is_empty()
}

/// Where the ground must be the finest for it, degrees.
fn places_at(app: &App, tiles: &terrain::Tiles) -> Vec<(f64, f64)> {
    app.placing.map(|placing| placing.all_points(app, tiles)).unwrap_or_default().into_iter().chain(tutorial::ground_points(app)).collect()
}

/// Whether it is, and the geoid there.
fn ground_at_places(app: &App, tiles: &terrain::Tiles) -> bool {
    places_at(app, tiles).iter().all(|&(lat, lon)| tiles.is_complete(lat, lon) && app.geoid.has(terrain::GeoidTile::at(lat, lon)))
}

/// Makes a start again once the finest terrain it stands on has come.
fn place_again(app: &mut App) {
    let Some(placing) = app.placing else { return };
    let cache = app.terrain.borrow();
    if !ground_at_places(app, &cache.tiles) {
        return;
    }
    let highest = match (placing, app.beginning) {
        (Placing::There { .. }, None) => {
            let places: Vec<_> = placing.low(app, &cache.tiles).into_iter().map(|p| ::solids::Course::at(sim::geodesy::to_ecef(p))).collect();
            let Some(highest) = solids::highest(&app.solids, &app.landmarks, &app.buildings, &places) else { return };
            highest
        }
        _ => None,
    };
    let (beginning, made) = with_earth(&app.geoid, &cache.tiles, air(&app.flight), |earth| {
        let beginning = app.beginning.unwrap_or_else(|| beginning(app, earth, placing, highest)).advance(&app.aircraft, earth);
        let flight = beginning.outcome().map(|made| begun(app, earth, placing, made));
        (beginning, flight.map(|flight| (flight, air_combat::begin(app, earth, &flight))))
    });
    drop(cache);
    let Some((flight, combat)) = made else {
        app.beginning = Some(beginning);
        return;
    };
    (app.flight, app.combat) = (flight, combat);
    (app.placing, app.beginning) = (None, None);
    resume::save(app);
}

/// Starts the flight afresh, and a round of Air Combat if one is played,
/// on the terrain that is loaded; it is made again when its own has come
/// (`place_again`).
pub(crate) fn place_for_now(app: &mut App, placing: Placing) {
    app.beginning = None;
    let cache = app.terrain.borrow();
    let (flight, combat) = with_earth_for_now(&app.geoid, &cache.tiles, air(&app.flight), |earth| {
        let flight = begun(app, earth, placing, beginning(app, earth, placing, None).flight);
        (flight, air_combat::begin(app, earth, &flight))
    });
    drop(cache);
    (app.flight, app.combat) = (flight, combat);
    app.placing = Some(placing);
}

/// Whether a gamepad flies, real or the touch controls': the help then
/// has a column for its buttons. The mouse's pad has none.
fn gamepad_flies(app: &App) -> bool {
    flying_pad(app).is_some()
}

/// What the pad that flies prints on its button for a new start on the
/// runway: none on the touch controls and on a joystick without one.
pub(crate) fn restart_button(app: &App) -> Option<&'static str> {
    let pad = flying_pad(app).filter(|pad| pad.id != input::touch::ID)?;
    match pad.own.kind {
        input::device::Kind::Joystick => pad.own.name(input::Function::StartOnRunway),
        _ => Some(input::family::Family::of(&pad.id).name(8)),
    }
}

/// The gamepad, joystick or touch controls that fly, if any do.
fn flying_pad(app: &App) -> Option<&input::Pad> {
    app.pads.pad.as_ref().filter(|pad| pad.id != input::mouse::ID)
}

/// Whether the system scrolls the content with the fingers, as macOS
/// does unless told not to: toward the player on a trackpad or a wheel is
/// then up the page (`input::mouse::wheel`). A browser cannot ask.
#[cfg(target_arch = "wasm32")]
fn natural_scrolling(window: &Window) -> bool {
    window.navigator().user_agent().is_ok_and(|agent| agent.contains("Macintosh"))
}

#[cfg(not(target_arch = "wasm32"))]
fn natural_scrolling(_: &Window) -> bool {
    cfg!(target_os = "macos")
}

/// Carries out a command from a key or a gamepad button.
fn obey(app: &mut App, command: Command) {
    match command {
        Command::TogglePause => return pause::back(app),
        Command::Menu(menu) => return pause::menu(app, menu),
        Command::ToggleHelp => return pause::open(app, pause::Screen::Keys),
        Command::ToggleFullscreen => return fullscreen::toggle(app),
        _ if app.pause.is_some() => return,
        Command::SetUpPad => return set_up_pad(app),
        Command::ToggleSound => return toggle_sound(app),
        Command::NextTarget => return air_combat::next(app),
        Command::ToggleLockedView => return air_combat::toggle_lock(app),
        Command::StartOnRunway | Command::StartInAir | Command::NewRound if lesson::runs(app) => return lesson::again(app),
        Command::ToggleCamera if air_combat::locks_next(app) => {
            app.flight.look = app.flight.look.locked();
            return;
        }
        Command::StartOnRunway | Command::StartInAir | Command::NewRound if air_combat::under_way(app) => return,
        _ => {}
    }
    // A new start. In Air Combat each is a new round.
    let placing = match command {
        Command::StartOnRunway | Command::StartInAir | Command::NewRound if air_combat::plays(app) => Some(Placing::Round),
        Command::StartOnRunway | Command::NewRound => Some(Placing::Runway(flight::Runway::LinedUp)),
        Command::StartInAir => Some(Placing::Runway(flight::Runway::Final)),
        _ => None,
    };
    if placing.is_none() {
        let cache = app.terrain.borrow();
        let flight = with_earth_for_now(&app.geoid, &cache.tiles, air(&app.flight), |earth| flight::apply(&app.aircraft, earth, &app.site, &app.flight, command));
        drop(cache);
        app.flight = flight;
    }
    if let Some(placing) = placing {
        // The start of its own ends a recorded flight.
        let dropped = recorded::leave(app);
        if !dropped.is_empty() {
            remember(app, dropped);
        }
        place_for_now(app, placing);
        repicture(app);
        // A reload now does not resume the flight before.
        resume::save(app);
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn element(window: &Window, id: &str) -> Option<web_sys::Element> { window.document()?.get_element_by_id(id) }

/// The loads at each station of the aircraft now, or those of its
/// reference loading: with what is left in the tanks.
fn current_loads(app: &App) -> sim::loading::Loads {
    let reference = app.base.description.loading.as_ref().map(|l| sim::loading::loads(&l.reference));
    let mut loads = app.flight.loads.or(reference).unwrap_or([0.0; sim::loading::MAX_STATIONS]);
    for (tank, left) in app.aircraft.tanks.iter().zip(sim::fuel::left(&app.aircraft, &app.flight.state)) {
        loads[tank.station] = left;
    }
    loads
}

/// Loads the aircraft as `loads` says (None: its reference loading),
/// where it is: the airframe stays put and its centre of gravity moves
/// within it.
fn set_loads(app: &mut App, loads: Option<sim::loading::Loads>) {
    let loaded = loads.and_then(|loads| app.base.load(&loads));
    let ac = loaded.clone().unwrap_or_else(|| app.base.clone());
    let moved = ac.cg - app.aircraft.cg;
    let state = &mut app.flight.state;
    state.vel += state.att * state.omega.cross(moved);
    state.pos += state.att * moved;
    *state = sim::fuel::refilled(*state);
    app.flight.loads = loads.filter(|_| loaded.is_some());
    app.visual = Visual::new(app.visual.model.clone(), &ac);
    app.aircraft = ac;
}

/// Writes the session's settings into the page's address in place of
/// those it had, and of the keys `dropped`, so that the address opens
/// the same session and a reload keeps it (`settings::address`): in
/// place, with no reload and no step in the browser's history. A native
/// program keeps the address a page would have (`platform::Page`).
pub(crate) fn remember(app: &App, dropped: &[&str]) {
    #[cfg(target_arch = "wasm32")]
    {
        let location = app.window.location();
        let (Ok(path), Ok(search), Ok(hash)) = (location.pathname(), location.search(), location.hash()) else { return };
        let query = settings::address(&search, &app.start.settings, dropped);
        if query != search {
            if let Ok(history) = app.window.history() {
                let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&format!("{path}{query}{hash}")));
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let query = settings::address(&app.window.address.borrow(), &app.start.settings, dropped);
        *app.window.address.borrow_mut() = query;
    }
}

/// A pad's tuning changed in the menu: felt at once, stored for the pad,
/// and in the address while it is not the default.
fn set_tuning(app: &mut App, id: &str, tuning: input::tuning::Tuning) {
    let tuning = tuning.clamped();
    app.tunings.insert(id.to_string(), tuning);
    gamepad::save_tuning(&app.window, id, &tuning);
    if input::device::joystick_of(id).is_some() {
        return;
    }
    app.start.settings.tuning = (tuning != input::tuning::Tuning::default()).then_some(tuning);
    remember(app, &[]);
}

/// The mouse yoke's tuning changed in the menu: felt at once, kept, and
/// in the address while it is not the default.
fn set_mouse(app: &mut App, tuning: input::mouse::Tuning) {
    app.mouse.tuning = tuning;
    app.start.settings.mouse = tuning;
    gamepad::save_mouse(&app.window, &tuning);
    remember(app, &[]);
}

/// The sound on or off, from the menu or J: the setting with it.
fn toggle_sound(app: &mut App) {
    app.audio.toggle_mute();
    app.start.settings.sound = app.audio.on();
    remember(app, &[]);
}

/// Whether the aircraft strikes what stands on the ground, from the menu.
fn toggle_damage(app: &mut App) {
    app.start.settings.damage = !app.start.settings.damage;
    remember(app, &[]);
}

/// The automatic rudder on or off, from Aircraft Actions: kept for the next
/// flights.
fn keep_auto_rudder(app: &mut App, on: bool) {
    app.start.settings.auto_rudder = on;
    gamepad::save_auto_rudder(&app.window, on);
    remember(app, &[]);
}

/// Mandatory linked attribution is also accessible to assistive technology.
#[cfg(target_arch = "wasm32")]
fn watch_credits(app: &Shared) {
    let app = app.borrow();
    if let Some(notices) = app.window.document().and_then(|d| d.get_element_by_id("credits-notices")) {
        notices.set_inner_html(&credits::notices(&app.credits));
    }
}

async fn load_model(path: &str) -> Result<model::Model, platform::Error> {
    let file = assets::load_bytes(path).await?;
    platform::kept(path, &file, || model::load(&file)).map_err(|e| error(format!("{path}: {e}")))
}

/// The list of aircraft, which of them `start` asks for, and its flight
/// model file and model.
async fn load_aircraft(start: &start::Start) -> Result<(Vec<assets::Entry>, usize, String, model::Model), platform::Error> {
    let entries = assets::manifest(&start.manifest).await?;
    let entry = match &start.settings.aircraft {
        Some(id) => entries
            .iter()
            .position(|e| &e.id == id)
            .ok_or_else(|| format!("aircraft={id}: use one of {}", entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>().join(", ")))?,
        None => 0,
    };
    let e = &entries[entry];
    let (text, model) = futures_util::future::try_join(assets::load_text(&e.flight), load_model(&e.model)).await?;
    Ok((entries, entry, text, model))
}

/// The atmosphere as the renderer takes it, in `weather`: the air's
/// density follows its temperature and pressure, and the haze is its
/// aerosol.
fn render_atmosphere(a: &sky::atmosphere::Atmosphere, weather: &sim::atmosphere::Weather) -> render::Atmosphere {
    let m = a.medium(weather);
    let spectrum = |x: &[f64]| -> [f32; render::SPECTRUM] { std::array::from_fn(|i| x[i] as f32) };
    // Each channel's weights over the sun's illuminance in it.
    let to_rgb = std::array::from_fn(|c| {
        let w = &a.weights[c];
        let sum: f64 = w.iter().sum();
        std::array::from_fn(|i| (w[i] / sum) as f32)
    });
    render::Atmosphere {
        rayleigh_scattering: spectrum(&m.rayleigh_scattering),
        mie_scattering: spectrum(&m.mie_scattering),
        mie_extinction: spectrum(&m.mie_extinction),
        mie_g: m.mie_g as f32,
        ozone_absorption: spectrum(&m.ozone_absorption),
        to_rgb,
        top: m.top as f32,
        // The mean reflectance of land, about 0.15 in the visible
        // (bright deserts and snow aside): until the ground's own colour
        // is known under every point, the light it sends back up.
        ground_albedo: sky::scattering::GROUND_ALBEDO as f32,
        density: m.density_samples().iter().map(|d| glam::DVec3::from_array(*d).as_vec3()).collect(),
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
#[cfg(target_arch = "wasm32")]
fn show_page(document: &web_sys::Document) {
    if let Some(body) = document.body() {
        let _ = body.class_list().remove_1("loading");
    }
}

#[cfg(target_arch = "wasm32")]
async fn run() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    // Which build this is, for the tools that time it: `perf::Build`,
    // with the id stamped into the page where it has one.
    let build = match assets::page_build(&window) {
        Some(id) => format!(r#"{},"id":"{}"}}"#, &BUILD[..BUILD.len() - 1], id.chars().filter(char::is_ascii_alphanumeric).collect::<String>()),
        None => BUILD.to_string(),
    };
    set_body(&window, "data-build", Some(&build));
    let canvas: Canvas = document
        .get_element_by_id("view")
        .ok_or("no #view canvas")?
        .dyn_into()?;
    platform::listen_online(&window);

    let start = start::parse(&window.location().search()?).map_err(error)?;
    // With `telemetry`, the session begins before anything could hang
    // (`beacon`).
    if start.telemetry {
        beacon::boot(&window, &build, start.pixels.unwrap_or_else(|| pixel_size(&window, &canvas)));
        beacon::listen(&window);
    }
    // Without WebGPU nothing can be drawn. A browser that has no
    // `navigator.gpu` is told so before anything is downloaded. One that
    // has it is asked for an adapter while the downloads come: the
    // browser starts its GPU process for the answer, which takes as
    // long as the downloads on some computers.
    loading::began(&window, "webgpu", "");
    if js_sys::Reflect::get(&window.navigator(), &"gpu".into()).map_or(true, |gpu| gpu.is_undefined() || gpu.is_null()) {
        return Err(error(render::NO_WEBGPU));
    }
    let offered = async {
        match render::webgpu().await {
            true => {
                loading::ended("webgpu", "");
                Ok(())
            }
            false => Err(error(render::NO_WEBGPU)),
        }
    };
    let audio = audio::Audio::new(&window, start.settings.sound, start.volume);
    let app = begin(window.clone(), canvas, start, &build, audio, offered).await?;
    hooks(&app);
    Ok(())
}

/// The answer of `first`. `aside` is given its turns while `first` is
/// waited for, and is not waited for itself.
async fn beside<A: Future, F: Future>(mut aside: std::pin::Pin<&mut futures_util::future::MaybeDone<A>>, first: F) -> F::Output {
    let mut first = std::pin::pin!(first);
    std::future::poll_fn(|context| {
        let _ = aside.as_mut().poll(context);
        first.as_mut().poll(context)
    })
    .await
}

/// Sets the language that the address asks for (`lang::set`).
async fn speak(start: &start::Start) -> Result<(), platform::Error> {
    let Some(code) = &start.lang else { return lang::set(None).map_err(error) };
    let file = assets::load_text(&format!("lang/{code}.txt")).await.map_err(|_| error(format!("lang={code}: the simulator does not have this language")))?;
    lang::set(Some((code, &file))).map_err(error)
}

/// Starts the simulator, in a page or a native program: loads what the
/// first frame needs, starts the renderer and the flight. Nothing is
/// drawn until the frames are asked for (`animate`, `native::Sim`).
///
/// `offered` answers whether there is a GPU to draw with. A failure of
/// `offered` stops the start, as a failed download does.
async fn begin(window: Window, canvas: Canvas, start: start::Start, build: &str, mut audio: audio::Audio, offered: impl Future<Output = Result<(), platform::Error>>) -> Result<Shared, platform::Error> {
    // The build is told to telemetry, which only the page has.
    #[cfg(not(target_arch = "wasm32"))]
    let _ = build;
    speak(&start).await?;
    // A tutorial flies its own flight; the address keeps its settings.
    // A recorded flight says where and when it is.
    let (start, opened) = recorded::opened(&window, start, None).await?;
    recorded::address(&window, &start);
    let mut address = start::kept(&start);
    let kept_rudder = !address.auto_rudder && gamepad::saved_auto_rudder(&window);
    address.auto_rudder |= kept_rudder;
    let start = start::flown(&start);
    loading::began(&window, "assets", "");
    // Everything the first frame needs, asked for at once: on a slow
    // link the round trips would otherwise queue up behind each other.
    // The index of airports only when the address names an airport.
    let index = async {
        match start.settings.airport {
            Some(_) => assets::airports().await.map(|index| Some(Rc::new(index))),
            None => Ok(None),
        }
    };
    let utc = start::utc(&start, platform::utc_ms() / 1000.0);
    // The memory the device may hold (`render::memory`), from what the
    // browser says of it, or half what it held when its device was lost;
    // a device with a budget keeps its canvas at two pixels to a CSS
    // pixel (`platform::cap_ratio`).
    if start.fresh {
        recover::forget();
        resume::forget();
    }
    let recovery = recover::recovery();
    let device = recover::device(&window);
    let budget = match (recovery, start.budget) {
        (None, Some(mib)) => Some(mib << 20),
        _ => recover::budget(&device, recovery),
    };
    if budget.is_some() {
        platform::cap_ratio(CANVAS_RATIO);
    }
    // The loading screen says a start after a lost device is one.
    platform::set_body_class(&window, "recovering", recovery.is_some());
    let (width, height) = start.pixels.unwrap_or_else(|| pixel_size(&window, &canvas));
    platform::size_canvas(&canvas, (width, height));
    // Whether the renderer has asked for its pipelines (`flown`, below).
    let asked = std::cell::Cell::new(false);
    let said = |step: &str, began: bool, detail: &str| {
        if step == "pipelines" && began {
            asked.set(true);
        }
        match began {
            true => loading::began(&window, step, detail),
            false => loading::ended(step, detail),
        }
    };
    // Which light's shaders to make first: by the sun at the start, at
    // its place or Palo Alto's airport, where a
    // flight starts without one (`Renderer::light`, which chooses
    // every frame; the others are made when first drawn with).
    let light = {
        let (lat, lon) = start.place.unwrap_or((37.4611, -122.1150));
        let observer = sim::geodesy::to_ecef(sim::geodesy::Geodetic::from_degrees(lat, lon, 0.0));
        render::Daylight::at_start(sky::day::sun_elevation(utc, observer))
    };
    // What is drawn and at which size is chosen before the downloads
    // are waited for: the renderer starts with the shaders alone.
    let (planned, plan, first_scale) = {
        let start = start.clone();
        // What the page draws within the budget: the most its picture may be
        // and its samples, chosen before anything is made, what is made at
        // the start within half of it, the ground's tiles, landmarks and
        // buildings within the rest (`tile_cap`). The address's own `scale`
        // and `samples` are kept as asked, but by a recovery, which has to
        // hold less than the start that was lost.
        let ratio = platform::pixel_ratio(&window);
        let bounds = render::scale::bounds((width, height), ratio);
        let plan = render::memory::plan(budget.map(|b| b / 2), bounds.least, bounds.most, start.tuning, |scale, tuning| render::memory::sum(&render::account((width, height), scale, tuning, true), None));
        let start = match start.samples_asked && recovery.is_none() {
            true => start,
            false => start::Start { tuning: plan.samples.tuning(start.tuning), ..start },
        };
        let start = start::Start { tuning: render::Tuning { cascade_size: plan.cascades, ..start.tuning }, ..start };
        let start = match (recovery, start.scale) {
            (Some(_), Some(scale)) => start::Start { scale: Some(scale.min(plan.most)), ..start },
            _ => start,
        };
        // Without a budget nothing is held below what the page asks.
        let plan = render::memory::Plan { most: if budget.is_some() { plan.most } else { 1.0 }, ..plan };
        let first_scale = first_scale(&start, (width, height), ratio, plan.most);
        {
            let class = render::memory::Class::of(&device);
            let items = render::account((width, height), first_scale, start.tuning, false);
            let groups: Vec<String> = render::memory::Group::ALL.iter().map(|&g| format!("{} {}", g.name(), render::memory::mib(render::memory::sum(&items, Some(g))))).collect();
            let picture = render::scaled((width, height), first_scale);
            said("memory", true, &format!(
                "{}{}, budget {} MiB; picture {}x{} (at most {:.4}), samples {}, shadow maps {}; accounted {} MiB: {}",
                class.name(),
                if recovery.is_some() { ", recovering" } else { "" },
                budget.map_or("none".into(), render::memory::mib),
                picture.0,
                picture.1,
                plan.most,
                start.tuning.scene_samples().name(),
                start.tuning.cascade_size,
                render::memory::mib(render::memory::sum(&items, None)),
                groups.join(", "),
            ));
            said("memory", false, "");
            set_body(&window, "data-memory", Some(&format!(
                "{{\"class\":\"{}\",\"budget\":{},\"most\":{},\"samples\":\"{}\",\"accounted\":{},\"recovering\":{}}}",
                class.name(),
                budget.map_or("null".into(), |b| b.to_string()),
                plan.most,
                start.tuning.scene_samples().name(),
                render::memory::sum(&render::account((width, height), first_scale, start.tuning, true), None),
                recovery.is_some(),
            )));
        }
        (start, plan, first_scale)
    };
    // The renderer starts as soon as the shaders have come. The browser
    // makes its pipelines while the other downloads come, which is the
    // longest wait of the start. The model, the atmosphere and the stars
    // are handed to it below (`render::Late`).
    let late = std::cell::OnceCell::<(model::Model, render::Atmosphere, Vec<render::Star>)>::new();
    let (tuning, broken) = (render::Tuning { light, ..planned.tuning }, planned.break_shader.clone());
    let renderer = async {
        let shaders = assets::shaders().await?;
        let late = async {
            loop {
                if let Some((model, atmosphere, stars)) = late.get() {
                    break render::Late { model, atmosphere, stars };
                }
                platform::later().await;
            }
        };
        #[cfg(target_arch = "wasm32")]
        let renderer = Renderer::new_observed(wgpu::SurfaceTarget::Canvas(canvas.clone()), width, height, first_scale, &shaders, late, &said, broken.as_deref(), tuning).await;
        #[cfg(not(target_arch = "wasm32"))]
        let renderer = {
            let _ = &broken;
            let target = window.target.borrow_mut().take().ok_or("the renderer was started before")?;
            // Where the system does not say what it has, nothing is taken.
            let ahead = std::fs::read_to_string("/proc/meminfo").ok().and_then(|text| render::memory::of_meminfo(&text)).map_or(0, |memory| render::memory::ahead(budget, memory));
            Renderer::new_native(target, window.present.get().unwrap_or(wgpu::PresentMode::Fifo), width, height, first_scale, &shaders, late, &said, tuning, ahead).await
        };
        renderer.map(Box::new).map_err(error)
    };
    let mut making = Box::pin(futures_util::future::maybe_done(renderer));
    // The files that say where the flight is: the aircraft's, the
    // terrain's index and the airport's. They are small and come first.
    // The ground under the flight is asked for as soon as they have
    // come, beside the large files of the start, not after them.
    let terrain = async {
        match opened {
            Some(terrain) => Ok(terrain),
            None => tiles::open().await,
        }
    };
    let placed = async {
        let ((entries, entry, text, model), terrain, home, index, lands) = futures_util::future::try_join5(load_aircraft(&start), terrain, assets::load_text(assets::AIRPORT), index, tutorial::lands()).await?;
        let base = Aircraft::from_json(&text).map_err(|e| error(format!("{}: {e}", entries[entry].flight)))?;
        let base = start.settings.armed(&base).map_err(error)?;
        let model = breaking::breakable(model, &base);
        let (loaded, loads) = start::loaded(&start, &base).map_err(error)?;
        let home = airport::Airport::from_json(&home).map_err(|e| error(format!("{}: {e}", assets::AIRPORT)))?;
        let based = entries[entry].home.as_deref();
        let index = match index {
            None if start::indexed(&start, based).is_some() => Some(Rc::new(assets::airports().await?)),
            index => index,
        };
        let chosen = start::chosen(&start, &home, based, index.as_deref()).map_err(error)?;
        // The flight a reload left, if it is of this page's flight.
        let restored = resume::left(&start).then(|| resume::take(&window, &entries[entry].id, &base, &chosen.airport)).flatten();
        // The ground under the runway has to be there before an aircraft
        // can be stood on it; under a resumed flight, and where it will
        // be in ten seconds, before it flies on. Meanwhile the loading
        // screen shows, as for any start, and nothing moves.
        let places: Vec<(f64, f64)> = match &restored {
            None => vec![start::place(&start, &chosen.site)],
            Some((flight, _)) => [flight.state.pos, flight.state.pos + flight.state.vel * 10.0]
                .map(sim::geodesy::from_ecef)
                .map(|g| (g.lat.to_degrees(), g.lon.to_degrees()))
                .to_vec(),
        };
        // With it, the geoid's tiles about them (`sea`): to the horizon
        // from the flight's height, or from the start's over the
        // highest ground there is.
        let height = restored.as_ref().map_or(start.agl + HIGHEST_GROUND, |(flight, _)| sim::geodesy::from_ecef(flight.state.pos).height);
        let mut wanted: Vec<terrain::GeoidTile> = places.iter().flat_map(|&(lat, lon)| sea::wanted(lat, lon, height + SEA_ABOVE)).collect();
        wanted.sort();
        wanted.dedup();
        let ground: std::pin::Pin<Box<dyn Future<Output = Result<(Geoid, String), platform::Error>>>> = {
            let terrain = terrain.clone();
            Box::pin(async move {
                let ground = futures_util::future::try_join_all(places.iter().map(|&(lat, lon)| tiles::load_at(&terrain, lat, lon)));
                futures_util::future::try_join(ground, sea::load(wanted)).await.map(|(_, geoid)| geoid)
            })
        };
        Ok::<_, platform::Error>(((entries, entry, text, model, terrain, home, lands, index, base, loaded, loads, chosen, restored), ground))
    };
    // The clouds' noise is one of the start's files only under a sky
    // with cloud: a clear one asks for it once its picture is complete
    // (`cloud_noise`).
    let cloudy = start::weather(&start).clouds.any();
    if !cloudy {
        loading::skipped(assets::CLOUD_NOISE);
    }
    let cloud_noise = async move {
        match cloudy {
            true => assets::cloud_noise(assets::CLOUD_NOISE).await.map(Some),
            false => Ok(None),
        }
    };
    let large = futures_util::future::try_join(
        futures_util::future::try_join(cloud_noise, assets::load_packed(assets::WAVE_TILES)),
        futures_util::future::try_join5(
            assets::atmosphere(),
            assets::stars(),
            futures_util::future::try_join4(landmarks::open(start.vegetation), roads::open(), bridges::open(), buildings::open()),
            assets::credits(),
            land::open(),
        ),
    );
    let downloads = async {
        let mut large = Box::pin(futures_util::future::maybe_done(large));
        let (placed, ground) = beside(large.as_mut(), placed).await?;
        let mut ground = Box::pin(futures_util::future::maybe_done(ground));
        beside(ground.as_mut(), large.as_mut()).await;
        let large = large.as_mut().take_output().expect("taken once")?;
        Ok::<_, platform::Error>((placed, large, ground))
    };
    let (((entries, entry, text, model, terrain, home, lands, index, base, loaded, loads, chosen, restored), ((cloud_noise, wave_tiles), (atmosphere, stars, (landmarks, roads, bridges, buildings), credits, land)), mut ground), ()) =
        beside(making.as_mut(), futures_util::future::try_join(downloads, offered)).await?;
    mark(&window, "assets");
    lang::names(credits::names(&credits));
    audio.set_aircraft(&base, &text);
    let start::Chosen { code, airport, runway, site } = chosen;
    // The renderer takes these up where it waits for them (`render::Late`).
    let _ = late.set((model, render_atmosphere(&atmosphere, &start::weather(&start)), render_stars(&stars, utc)));
    let model = &late.get().expect("set above").0;
    let start = planned;
    // The start's own work that needs no renderer, done while the
    // browser makes the pipelines: that wait is the longest of the
    // start, and the page has nothing else to do in it. Not before the
    // pipelines are asked for, which this would hold up. The model is
    // the renderer's until it is made: the flight's is a copy.
    let flown = async {
        ground.as_mut().await;
        let (geoid, geoid_digest) = ground.as_mut().take_output().expect("taken once")?;
        let (flight, combat) = restored.unwrap_or_else(|| {
            let flight = with_earth(&geoid, &terrain.borrow().tiles, start::solved_in(&start), |earth| {
                flight::Flight { loads, ..start::flight(&start, &loaded, earth, &site, utc) }
            });
            (flight, None)
        });
        // A flight carried across a reload keeps its loading.
        let aircraft = flight.loads.and_then(|loads| base.load(&loads)).unwrap_or_else(|| base.clone());
        let visual = Visual::new(model.clone(), &aircraft);
        Ok::<_, platform::Error>(((geoid, geoid_digest), flight, combat, aircraft, visual))
    };
    // Either failing stops the start at once.
    let made = async {
        making.as_mut().await;
        making.as_mut().take_output().expect("taken once")
    };
    let (mut renderer, ((geoid, geoid_digest), flight, combat, aircraft, visual)) = futures_util::future::try_join(made, flown).await?;
    // It held the window and the canvas.
    drop(making);
    // With `telemetry`, what the page runs on is sent first.
    #[cfg(target_arch = "wasm32")]
    let telemetry = match start.telemetry {
        true => {
            let mut sender = beacon::start(&window, &build, renderer.size(), renderer.times_passes()).await;
            sender.every = start.survey.map_or(beacon::EVERY, |(_, _, every)| every);
            Some(sender)
        }
        false => None,
    };
    #[cfg(not(target_arch = "wasm32"))]
    let telemetry: Option<beacon::Sender> = None;
    if telemetry.is_some() {
        platform::set_text(&window, "telemetry", "telemetry");
    }
    renderer.set_clock(Box::new({
        let window = window.clone();
        move || clock(&window)
    }));
    renderer.set_road_styles(&roads::styles());
    if start.tuning != render::Tuning::default() {
        renderer.set_tuning(start.tuning).map_err(error)?;
    }
    if start.survey.is_some() && start.telemetry {
        // A survey takes every frame's GPU time, by frame.
        renderer.keep_gpu_frame_times();
    }
    if let Some(scale) = start.scale {
        renderer.set_scale(scale);
    }
    let fidelity = fidelity_for(&start, &renderer, renderer.size(), platform::pixel_ratio(&window), clock(&window), plan.most);
    if start.paint_cover != render::PaintShown::Lit {
        renderer.show_paint_cover(start.paint_cover).map_err(error)?;
    }
    let noise = match &cloud_noise {
        Some(bytes) => renderer.set_cloud_noise(bytes).map(|()| Noise::There).map_err(error)?,
        None => Noise::Absent,
    };
    if cloud_noise.is_some() {
        set_body(&window, "data-cloud-noise", Some("there"));
    }
    renderer.set_wave_tiles(&wave_tiles).map_err(|e| error(format!("{}: {e}", assets::WAVE_TILES)))?;

    mark(&window, "renderer");
    beacon::began("first frame", "");
    // The loading screen stays until the first complete picture
    // (`loading::marked`): its bar ends when the flight can begin.

    mark(&window, "ground");
    if start.bare {
        platform::set_body_class(&window, "bare", true);
    }
    let lights = lights::open(&landmarks.borrow().index);
    // Without the buildings, the ground's light is as it was before
    // there were any: the roads draw it all.
    if !start.buildings {
        buildings.borrow_mut().root.roots.clear();
    }
    roads.borrow_mut().buildings = buildings.borrow().root.roots.iter().map(|n| n.id()).collect();
    let hud = Hud::new(&window);
    let natural = natural_scrolling(&window);
    // The mouse yoke's tuning: the address's, else the one kept.
    let mut start = start;
    if start.settings.mouse == input::mouse::Tuning::default() {
        start.settings.mouse = gamepad::saved_mouse(&window).unwrap_or_default();
    }
    let tutorial_offer = tutorial::offer(&window, &start);
    let app = Rc::new(RefCell::new(App {
        flight,
        geoid: Arc::new(geoid),
        sun_illuminance: glam::DVec3::from_array(atmosphere.sun_illuminance).as_vec3(),
        atmosphere,
        terrain,
        lights,
        landmarks,
        solids: solids::open(&bridges, &buildings),
        bridges,
        buildings,
        roads,
        land,
        meshes: Default::default(),
        half_meshed: None,
        meshes_aside: Default::default(),
        last_used: Default::default(),
        frame: 0,
        code,
        airport,
        runway,
        site,
        home,
        lands,
        index,
        index_asked: false,
        cause: None,
        cause_asked: false,
        this: std::rc::Weak::new(),
        noise,
        sea: sea::Sea::of(geoid_digest),
        sea_tiles: 0,
        map: map::Map::default(),
        cockpit_map: cockpit_map::Display::default(),
        window,
        canvas,
        aircraft,
        base,
        entries,
        entry,
        stars,
        credits,
        pause: None,
        tutorial: tutorial::starting(&start),
        tutorial_chosen: false,
        tutorial_pressed: false,
        tutorial_shown: String::new(),
        tutorial_focus: 0,
        tutorial_hits: Default::default(),
        tutorial_before: None,
        tutorial_offer,
        tutorial_end: None,
        lesson: Default::default(),
        flight_shown: String::new(),
        placing: None,
        beginning: None,
        combat,
        sight: None,
        gaze: None,
        burning: Default::default(),
        combat_hits: Default::default(),
        combat_shown: None,
        on_ground: false,
        visual,
        keys: Keys::new(),
        touch: touch::Page::default(),
        mouse: mouse::Page::new(start.settings.mouse, natural),
        pads: input::Tracking::default(),
        raw_pads: Vec::new(),
        saved: input::Saved::new(),
        tunings: input::tuning::Tunings::new(),
        tune_hold: None,
        looked_up: HashSet::new(),
        setup: None,
        setup_note: "",
        pad_readout: start.pad,
        audio,
        controls_shown: None,
        renderer,
        hud,
        helped: None,
        last_frame: None,
        counts_drawn: false,
        frames: hud::FrameCounter::default(),
        counted: 0,
        keeps_flight: resume::kept(&start),
        kept_at: 0.0,
        stopped: false,
        targets_shown: 0,
        counted_bytes: 0,
        keep_tiles: KEEP_TILES,
        tiles_judged: 0.0,
        recovery,
        budget,
        most: plan.most,
        settled: false,
        completed: false,
        lacks: [""; 16],
        ready: false,
        shown: false,
        terrain_completed: false,
        rescened: false,
        rested: None,
        drawing: Vec::new(),
        // A flight's fidelity is chosen as it flies; a still picture, and
        // a page whose frames are asked for (the gallery's clips, /bench),
        // are drawn at the full size.
        fidelity,
        survey: start.survey.filter(|_| start.telemetry).map(|(settle, span, _)| {
            let (k, n) = start.survey_part;
            Survey {
                order: (0..SURVEY.len()).filter(|i| i % n == k - 1).collect(),
                step: None,
                done: false,
                now: 0.0,
                settle,
                span,
                settling: settle,
                submitted: Default::default(),
                arrived: 0,
                step_tally: Default::default(),
                steady: Default::default(),
                complete_at: None,
            }
        }),
        given: 0.0,
        finished: 0,
        rendered: false,
        unseen: false,
        frames_held: false,
        display: None,
        modes: Vec::new(),
        exposure: render::metering::Exposure::default(),
        picture_from: 0,
        scene_from: 0,
        field: None,
        heightfield: None,
        marine: None,
        marine_for: None,
        clouds_shown: String::new(),
        rain: 0.0,
        glow: None,
        field_building: None,
        field_whole: false,
        still: start.still,
        stepped: start.stepped,
        waited: false,
        replay_waiting: None,
        replay_hold: false,
        replay_gave: None,
        film: Film::No,
        film_draws: Vec::new(),
        shutter: start.shutter,
        hold_exposure: start.hold_exposure,
        redrawn: 0,
        detail: start.detail,
        detail_to: start.detail,
        reach: start.reach.unwrap_or(1.0),
        reach_to: start.reach.unwrap_or(1.0),
        gauge: reach::Gauge::default(),
        exposure_held: false,
        freeze: start.freeze,
        hide_aircraft: start.hide_aircraft,
        cpu_laps: Vec::new(),
        telemetry,
        buildings_drawn: Default::default(),
        windows_told: 0,
        decks_sought: (0, 0),
        terrain_drawn: Default::default(),
        pavement_drawn: Default::default(),
        driven: start.driven,
        pixels: start.pixels,
        gpu_ms: None,
        pass_gpu_ms: Vec::new(),
        frame_ms: (0.0, None),
        measuring: Measuring {
            overdraw: start.overdraw,
            probe: start.probe.clone(),
            ..Measuring::default()
        },
        start: start::Start { settings: address, ..start },
    }));
    {
        // A flight carried across a reload may be in other weather than
        // the page's address says.
        let mut a = app.borrow_mut();
        if a.flight.weather != start::weather(&a.start) {
            let atmosphere = render_atmosphere(&a.atmosphere, &a.flight.weather);
            a.renderer.set_atmosphere(&atmosphere);
        }
        // And at the time it had reached, not the address's.
        if a.flight.utc != utc {
            let stars = render_stars(&a.stars, a.flight.utc);
            a.renderer.set_stars(&stars);
        }
    }
    {
        let shared = Rc::downgrade(&app);
        let app = &mut *app.borrow_mut();
        app.this = shared;
        start_round(app);
        app.hud.set("backend", app.renderer.backend());
        // The automatic rudder as it was kept: the address says it from now
        // on, for the record and for a program that takes the flight up.
        if kept_rudder {
            remember(app, &[]);
        }
    }
    Ok(app)
}

/// What the page does besides drawing: its keys, menus and credits,
/// the flight kept across a reload, telemetry, a reload when the site
/// is rebuilt, a scene set in the page, and the frames, from now on.
#[cfg(target_arch = "wasm32")]
fn hooks(app: &Shared) {
    let app = app.clone();
    watch_keyboard(&app);
    // Before the menus' own: a touch on a control is the controls'.
    touch::install(&app);
    mouse::install(&app);
    fullscreen::install(&app);
    pause::watch_pointer(&app);
    if app.borrow().keeps_flight {
        resume::listen(&app);
    }
    if app.borrow().telemetry.is_some() {
        beacon::expose(&app);
    }
    watch_credits(&app);
    // A page of a build since replaced reloads, its flight written
    // first: the page of the new build resumes it.
    assets::on_stale({
        let app = Rc::downgrade(&app);
        move || {
            if let Some(app) = app.upgrade() {
                if let Ok(app) = app.try_borrow() {
                    resume::save(&app);
                }
            }
            if let Some(window) = web_sys::window() {
                let _ = window.location().reload();
            }
        }
    });
    // Another scene in the page that is loaded: `window.ezfsScene(
    // query)` is a promise of it, for the tests that look at several
    // (app/tests/sky.rs) and need not load the page for each.
    let scene = Closure::<dyn FnMut(String) -> js_sys::Promise>::new({
        let app = app.clone();
        move |query: String| {
            let app = app.clone();
            wasm_bindgen_futures::future_to_promise(async move {
                rescene(&app, &query).await?;
                Ok(JsValue::TRUE)
            })
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = js_sys::Reflect::set(&window, &JsValue::from_str("ezfsScene"), scene.as_ref());
    }
    scene.forget();
    // The fidelity's inputs, from a test (`fidelity=fed`): what it then
    // says, or null where the page chooses no fidelity or the inputs are
    // not inputs.
    let feed = Closure::<dyn FnMut(String) -> JsValue>::new({
        let app = app.clone();
        move |json: String| {
            let mut app = app.borrow_mut();
            let inputs: Result<Vec<fidelity::Fed>, _> = serde_json::from_str(&json);
            match (app.fidelity.as_mut(), inputs) {
                (Some(fidelity), Ok(inputs)) => {
                    fidelity.feed(&inputs);
                    JsValue::from_str(&fidelity.describe())
                }
                _ => JsValue::NULL,
            }
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = js_sys::Reflect::set(&window, &JsValue::from_str("ezfsFidelityFeed"), feed.as_ref());
    }
    feed.forget();
    animate(app);
}

/// Starts the page again as its address with `query` would start it,
/// in the page that is loaded: the flight at the query's place, time
/// and weather, the picture and what is measured of it begun afresh.
/// The wasm, the renderer and its pipelines, and the terrain, landmarks,
/// roads and bridges that are loaded stay. Another aircraft than the
/// one flying, and frames drawn on request (`driven`), are refused, and
/// whoever asks loads the page instead.
async fn rescene(shared: &Shared, query: &str) -> Result<(), platform::Error> {
    let start = start::parse(query).map_err(error)?;
    speak(&start).await?;
    let terrain = shared.borrow().terrain.clone();
    let window = shared.borrow().window.clone();
    let (start, _) = recorded::opened(&window, start, Some(terrain)).await?;
    let address = start::kept(&start);
    let start = start::flown(&start);
    let unindexed = {
        let app = shared.borrow();
        app.index.is_none() && start::indexed(&start, app.entries[app.entry].home.as_deref()).is_some()
    };
    if unindexed {
        let index = assets::airports().await?;
        shared.borrow_mut().index = Some(Rc::new(index));
    }
    let chosen = {
        let app = shared.borrow();
        start::chosen(&start, &app.home, app.entries[app.entry].home.as_deref(), app.index.as_deref()).map_err(error)?
    };
    let (terrain, (lat, lon)) = {
        let app = shared.borrow();
        let flying = &app.entries[app.entry].id;
        if start.settings.aircraft.as_ref().is_some_and(|id| id != flying) || (start.settings.aircraft.is_none() && app.entry != 0) {
            return Err(error("another aircraft"));
        }
        if start.driven != app.driven || start.manifest != app.start.manifest || start.buildings != app.start.buildings || start.vegetation != app.start.vegetation {
            return Err(error("another way of drawing"));
        }
        (app.terrain.clone(), start::place(&start, &chosen.site))
    };
    tiles::load_at(&terrain, lat, lon).await?;
    // And the geoid's tiles about it.
    let wanted = sea::wanted(lat, lon, start.agl + HIGHEST_GROUND + SEA_ABOVE);
    loop {
        let there = {
            let app = &mut *shared.borrow_mut();
            app.sea.there(&mut app.geoid, &wanted).map_err(error)?
        };
        if there {
            break;
        }
        platform::later().await;
    }
    let app = &mut *shared.borrow_mut();
    let utc = start::utc(&start, platform::utc_ms() / 1000.0);
    app.base = start.settings.armed(&app.base).map_err(error)?;
    let (loaded, loads) = start::loaded(&start, &app.base).map_err(error)?;
    let flight = with_earth(&app.geoid, &terrain.borrow().tiles, start::solved_in(&start), |earth| {
        flight::Flight { loads, ..start::flight(&start, &loaded, earth, &chosen.site, utc) }
    });
    app.code = chosen.code;
    app.airport = chosen.airport;
    app.runway = chosen.runway;
    app.site = chosen.site;
    app.renderer.set_atmosphere(&render_atmosphere(&app.atmosphere, &flight.weather));
    app.renderer.set_stars(&render_stars(&app.stars, utc));
    app.aircraft = loaded;
    app.visual = Visual::new(app.visual.model.clone(), &app.aircraft);
    app.flight = flight;
    app.pause = None;
    app.still = start.still;
    let size = start.pixels.unwrap_or_else(|| pixel_size(&app.window, &app.canvas));
    app.fidelity = fidelity_for(&start, &app.renderer, size, platform::pixel_ratio(&app.window), clock(&app.window), app.most);
    app.renderer.set_scale(first_scale(&start, size, platform::pixel_ratio(&app.window), app.most));
    // What draws it now: a fidelity's level is said on its first frame.
    if app.fidelity.is_none() {
        set_body(&app.window, "data-fidelity", None);
    }
    let (width, height) = app.renderer.picture_size();
    set_body(&app.window, "data-picture", Some(&format!("{width}x{height}")));
    // What the query switches off or changes to find where a GPU's time
    // goes (`render::Tuning`): a scene set in the page is drawn as its
    // address says, `/bench?steps=` and `//gallery:mac -- time --step`
    // among them.
    // The samples the device's memory chose, unless the address says.
    let tuning = if start.samples_asked { start.tuning } else { app.renderer.tuning().scene_samples().tuning(start.tuning) };
    // And the buildings' order timed on where it was.
    let tuning = render::Tuning { depth_timed: tuning.depth_timed || (app.renderer.tuning().depth_timed && start.times_order()), ..tuning };
    app.renderer.set_tuning(tuning).map_err(error)?;
    app.stepped = start.stepped;
    app.shutter = start.shutter;
    app.hold_exposure = start.hold_exposure;
    app.detail = start.detail;
    app.detail_to = start.detail;
    app.reach = start.reach.unwrap_or(1.0);
    app.reach_to = app.reach;
    app.gauge = reach::Gauge::default();
    app.hide_aircraft = start.hide_aircraft;
    app.pixels = start.pixels;
    app.pad_readout = start.pad;
    app.completed = false;
    app.ready = false;
    app.shown = false;
    app.terrain_completed = false;
    app.rescened = true;
    app.land.borrow_mut().date_again();
    app.lights.borrow_mut().look_again();
    app.field = None;
    app.heightfield = None;
    app.field_building = None;
    app.field_whole = false;
    app.marine = None;
    app.marine_for = None;
    app.last_frame = None;
    app.exposure = render::metering::Exposure::default();
    app.exposure_held = false;
    app.picture_from = app.renderer.frame();
    app.scene_from = app.picture_from;
    app.renderer.drop_kept_clouds();
    app.renderer.drop_drawing_order();
    app.measuring = Measuring {
        overdraw: start.overdraw,
        probe: start.probe.clone(),
        ..Measuring::default()
    };
    app.settled = false;
    set_body(&app.window, "data-settled", Some("false"));
    set_body(&app.window, "data-stats", None);
    set_body(&app.window, "data-probe", None);
    platform::set_body_class(&app.window, "bare", start.bare);
    platform::clear_marks(&app.window);
    mark(&app.window, "scene");
    app.tutorial = tutorial::starting(&start);
    app.tutorial_offer = tutorial::offer(&app.window, &start);
    app.start = start::Start { settings: address, ..start };
    app.combat = None;
    app.placing = None;
    start_round(app);
    Ok(())
}

/// The round of Air Combat a page starts with, if its address asks for
/// one and a reload has left none: from the start in the air of a round,
/// or from where the address puts the aircraft. Without guns to play it
/// the menu opens where another aircraft is chosen (`pause::unarmed`).
fn start_round(app: &mut App) {
    lesson::starting(app);
    if air_combat::plays(app) {
        if app.combat.is_none() {
            let placing = if app.start.place.is_some() && !lesson::runs(app) { Placing::Start } else { Placing::Round };
            place_for_now(app, placing);
        }
    } else {
        app.combat = None;
        if app.start.settings.mode == settings::Mode::Combat && app.tutorial.is_none() {
            pause::unarmed(app);
        }
        // A tutorial is free flight, and what is flown after it.
        if app.tutorial.is_some() {
            app.start.settings.mode = settings::Mode::Free;
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    // A panic stops the page's code: an uncaptured WebGPU error and a
    // lost device are panics (`render::gpu`). It is shown as the page's
    // end, in place of the loading screen, and sent where there is
    // telemetry, before anything else.
    std::panic::set_hook(Box::new(|info| {
        console_error_panic_hook::hook(info);
        beacon::stopped(info.to_string());
        fatal(&info.to_string());
    }));
    wasm_bindgen_futures::spawn_local(async {
        if let Err(e) = run().await {
            let message = e.as_string().unwrap_or_else(|| format!("{e:?}"));
            beacon::failed("start", &message);
            fatal(&message);
        }
    });
}

/// Shows why the page stopped, alone, in place of the loading screen.
#[cfg(target_arch = "wasm32")]
pub(crate) fn fatal(message: &str) {
    if let Some(document) = web_sys::window().and_then(|w| w.document()) {
        show_page(&document);
        if let Some(status) = document.get_element_by_id("status") {
            // The first reason it stopped, which is the cause: a panic
            // leaves what it had borrowed borrowed, and the next code to
            // borrow it panics too, saying nothing of the first.
            // The watchdog's word that drawing stopped is not a cause:
            // the cause replaces it.
            if status.class_list().contains("fatal") && !status.has_attribute("data-watchdog") {
                return;
            }
            let _ = status.remove_attribute("data-watchdog");
            // What only a developer reads has a sentence before it.
            let said = lang::say(message);
            status.set_text_content(Some(&match lang::code() {
                Some(_) if said == message => format!("{}\n\n{message}", lang::say("The simulator stopped. Reload the page.")),
                _ => said.into_owned(),
            }));
            // Nothing else is on the page to read.
            let _ = status.class_list().add_1("fatal");
        }
    }
}
