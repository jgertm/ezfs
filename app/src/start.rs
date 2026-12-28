//! Where and how a session starts, from the page's query string.
//!
//! With no query the flight starts on the runway. A query places the
//! aircraft anywhere, which is how the gallery's scenes are set up. The
//! settings the pause menu changes (`aircraft`, `airport`, `runway`,
//! `date`, `time`, the weather's, `load`, `sound`) are read and printed
//! by `settings`, whose table lists them; the rest are here:
//!
//! | Key | Meaning | Default |
//! |---|---|---|
//! | `lat`, `lon` | position, degrees | the runway, `DOWN_THE_RUNWAY` from its end |
//! | `agl` | height above the ground, m; 0 stands the aircraft on it | 0 |
//! | `heading` | true heading, degrees | the runway's |
//! | `pitch` | pitch when airborne, degrees up: from the cockpit, where the camera looks | 0 |
//! | `bank` | bank when airborne, degrees right, -180 to 180, after `pitch` | 0 |
//! | `speed` | true airspeed when airborne, m/s | 60, or more for an aircraft that needs it (`session::flight::approach_speed`) |
//! | `camera` | `chase`, `cockpit`, `locked` (the cockpit's, kept on the target chosen, in Air Combat) or `observer` | `chase` |
//! | `paused` | present: the flight starts paused | absent |
//! | `bare` | present: no panels over the picture | absent |
//! | `opt` | present: `index.html` loads the page's optimised build, `/app/opt/`, which `//server:opt` serves (README, Performance); nothing here | absent |
//! | `still` | present: nothing is drawn until the terrain is complete | absent |
//! | `stepped` | present: the flight moves only when asked, a tenth of a second for each step counted in the body's `data-steps`: for tests that fly the page. As `stepped=60`, a step is that fraction of a second, a sixtieth | absent |
//! | `carried` | present: the aircraft is not flown but carried straight on at `speed`, at its height and in its attitude, through anything (`session::flight::carry`); on the ground it rolls at `speed`. For the gallery's clips | absent |
//! | `turn` | carried, it turns at this many degrees a second to the right, about the vertical, its view with it: for a clip of the camera turning | 0 |
//! | `sway` | carried, it pitches up and banks right at these rates, degrees a second, as `6.7,20`, about its own axes: for a clip of the view pitched and rolled | 0,0 |
//! | `hold-exposure` | present: the exposure stays where it first settles, however the picture changes after: frames of a clip are then each a matter of where the aircraft is and nothing before | absent |
//! | `driven` | present: the page draws no frame of its own accord. Each call of `window.ezfsFrame()` is one frame, drawn before the call returns and on the canvas for the caller to take (`animate` in lib.rs); the page fires `ezfs-driven` on the document once they are there. For tools that film the page as fast as it draws, at no pace of the browser's (the gallery's clips) | absent |
//! | `hide-aircraft` | present: the aircraft flown is not drawn and casts no shadow: the view from the cockpit without the nose and propeller across it | absent |
//! | `rpm` | the propeller's speed the flight starts with, rev/min, as `1995`; and, carried, how fast it grows, e-folds a second, as `1,2.5` (from 1 rev/min to 1,800 in three seconds; negative for spooling down): for a still or a clip of the propeller at a speed, or spooling up | the flight's own |
//! | `propeller-angle` | how far the propeller has turned when the flight starts, degrees, the way it turns: where its blades stand | 0 |
//! | `gear` | `up` or `down`: where a start in the air has its gear, if it retracts, and its lever | down |
//! | `flaps` | the name of the flap position that a start in the air has set; on a runway the flaps are out for the take-off | up |
//! | `chase` | the chase camera's turn about the aircraft, degrees, as `yaw,pitch`: yaw to the right, pitch up (negative: from below, the view up). The right stick sets the same. As `yaw,pitch,distance,lens`, also its distance from the aircraft, m, and its vertical field of view, degrees: a long lens from far back. With `fit` as the distance, the camera stands where the aircraft fills the picture. With `camera=cockpit`, `yaw,pitch` turns the pilot's head | `0,0` |
//! | `fight` | with `mode=combat`: how many seconds, to 30, the aircraft has flown straight on with its guns firing when the flight starts, which they go on doing: for a picture of a fight | none |
//! | `broken` | the parts that are off the aircraft when the flight starts, by their names (`sim::Part`), as `left_wing,rudder`: for a picture or a test | none |
//! | `held-g` | the load, g, that the pilot has borne when the flight starts, and for how many seconds, to 60, as `7,5`: for a picture of what it does to the sight (`session::eyes`) | none |
//! | `shutter` | the exposure each frame's picture is the average of, s, as `0.0167`: what a turning propeller blurs over (`scene::view`) | a still's or a stepped page's sixtieth or step; otherwise the frame's time, 1/240 to 1/24 s |
//! | `pixels` | the canvas in device pixels, as `1280x720`, whatever the window | the window's |
//! | `overdraw` | present: how much of the picture each draw shades is counted once the terrain is complete | absent |
//! | `paint-cover` | present: an airport's pavement is drawn black and its paint as how much of each pixel it covers, for a test to read back with `probe` (`render::Renderer::show_paint_cover`); `paint-cover=black`, the paint black too, the same picture without it | absent |
//! | `buildings` | `none`: the ordinary buildings neither loaded nor drawn; `hidden`: loaded and not drawn; `full`: every house with all its detail, none drawn cheaply where it is a few pixels across; `depthfirst`: drawn before the ground, which is not shaded where they hide it; `groundfirst`: drawn after it; `timed`: the faster of the two by the GPU's times, on AMD's GPUs (`render/src/buildings_order.rs`) | drawn; `timed` in a flight in the program's window, `groundfirst` elsewhere |
//! | `a2c` | `off`: the buildings are drawn solid, without their cover as samples. This and the settings below it down to `meter` are for finding where a GPU's time goes on a machine of one's own (`render::Tuning`); telemetry's start record reports them with the rest of the address | on |
//! | `clouds-steps`, `cloud-resolve`, `cloud-weather` | `half`; `off`; `off`: the clouds' march with half its samples a ray, without its resolve, without its weather map made again: to split what the clouds cost | as drawn |
//! | `cloud-truth` | `on`: the clouds marched by brute force, 8 m steps everywhere at full detail: the reference the march is held to (slow) | as drawn |
//! | `haze-truth` | `on`: the haze in front of the land marched at each pixel in 32 steps, not read from the table: the reference the table is held to (slow) | as drawn |
//! | `cloud-history` | `off`: the clouds' resolve without what it kept from the frames before, one turn's rays alone (each a block apart, spread): with `cloud-truth`, the truth in motion | on |
//! | `day` | `off`: never the scene's day shaders, which leave out what is on below a photocell's switch (`render::gpu::DAY_DRAWS`), nor its night shaders, which leave out the sun (`NIGHT_DRAWS`), to compare them | chosen by the sun |
//! | `budget` | MiB, as `256`: the memory the renderer keeps to at the start whatever the device, its picture's size and samples chosen to fit (`render::memory`; README, "Memory"); a recovery from a lost device halves it | the device's class's: none on a computer |
//! | `lose` | `device`: the GPU device destroyed three frames into the flight, as a browser that takes it away would, on every start; `once`: on a start that is not the recovery from it: for tests of what the page does then (`recover`) | absent |
//! | `samples` | `hybrid`: the terrain, water, pavement and sky with one sample a pixel, their edges smoothed after; the buildings, landmarks, bridges and aircraft with four, laid over them; the lights after, with one (README, "The hybrid scene"). `4`: the whole scene with four samples a pixel, as it was drawn until 2026-12-01. `1`: the whole scene with one (WebGPU allows no other count), to find what multisampling costs; the buildings are then drawn solid (no samples to cover) | hybrid |
//! | `roads` | `off`: no roads on the terrain and the pavement; `far`: only their far field, no pixel looking at the segments of the cell it is in; `matt`: found as they are, shaded as the ground is in their colour, without their material or their own lighting; `near`: no far field, the segments walked at every distance, to measure the far field against | on |
//! | `tone` | `linear`: the picture is an eighth of the scene's exposed light in sRGB, without the tone curve, to measure light from | the tone curve |
//! | `terrain` | `flat`: the terrain shaded a flat colour, its haze still on it; `off`: not drawn; `sky`: not drawn, and sky in its place, without a horizon: an aircraft against an empty sky, lit by the softboxes of a studio (`studio` in aircraft.wgsl) | shaded |
//! | `water` | `flat`: the water a flat colour lit as the ground is, without its waves and what they mirror; `noclouds`: no clouds in its mirror; `noglitter`: no sun's or moon's glitter; `nobody`: no light from below (each left out of its shaders) | waves |
//! | `mirror` | `4`, `2`: of the water's 8 samples of the sky; `1`, `even` (the sky a constant) and `unshadowed` (its facets not shadowing each other) left out of its shaders | 8 |
//! | `foam` | `off`: no whitecaps, left out of the water's shaders; `unread`: worked out without the waves' elevations read; `fixed`: its share a constant; `unlit`: its light a constant; `linear`: its share without the error function | on |
//! | `registers` | `probe`: one more value held through the land's, the shore's, the open water's and the sea state's fragments, which costs nothing unless a fragment is at the GPU's limit of registers (`render::Tuning::live_probe`); `probeland`, `probeshore`, `probewater`, `probesea`: through that one alone | none |
//! | `dark` | `hybrid`: the hybrid scene in the dark too, where the whole scene has one sample a pixel (render/README.md) | one sample |
//! | `edges` | `off`: in the hybrid scene, the solid surfaces' edges left as drawn with one sample a pixel | on |
//! | `prepass` | `on`, `off`: the terrain's depth drawn first, so that only the terrain in sight is shaded, or never | on where it saves time (`render::terrain_order`) |
//! | `paving` | a level of the airports' pavement, the finest `0`: every chunk drawn at it, to look at what each level draws | each chunk's own |
//! | `detail` | a share, as `0.25`: the terrain chosen as for a picture that share as tall, far fewer triangles at the same pixels, to time what they cost; not for looking at | 1 |
//! | `reach` | a factor from 1 to 1.25, as `1.2`: the ordinary buildings chosen as for a picture that factor as tall, the houses drawn that much further out, and held there (`render::scale`, "Reach"). Without it a flight's reach is chosen as it flies where the GPU has room, and a still picture has none | chosen |
//! | `narrow` | `colour`, `distance`, `depth`, `all`, `nodistance` (the distance target left out of the scene's pass): the scene's multisampled targets in narrower formats, to time their bytes a sample; repeatable; not for looking at | off |
//! | `shadows` | `off`: no shadow looked up in the scene: the hills', the aircraft's, the landmarks', the clouds' | on |
//! | `aerial` | `off`: no aerial perspective looked up | on |
//! | `pavement` | `off`: the airports' pavement not drawn; `flat`: shaded a flat lit colour, no surface, paint, shadows or lights; `nopaint`: its paint left out; `nofar`: its far field not drawn, the levels' meshes drawn as far as they are seen (`landmark_paving::far_field`), to compare | drawn |
//! | `landmarks` | `off`: the landmarks not drawn (their shadows still cast) | drawn |
//! | `decks` | `off`: the bridges' decks not drawn | drawn |
//! | `lamps` | `off`: the lights drawn as points, and their glare, not drawn (`lights` is the aircraft's own) | drawn |
//! | `waves` | `off`: the water's waves not read from their tiles, its statistics only; `1` to `7`: only that many of its bands; `onecorner`: each band's regions at their nearest corner, not blended; `noreads`: the tiles not read (both left out of the shaders, to time) | read |
//! | `shadow` | `no-hills`, `no-aircraft`, `no-landmarks` or `no-clouds`: that one of the shadows looked up left out, the others kept | all |
//! | `mottle` | `off`: the ground's mottling not worked out, its colour plain | mottled |
//! | `spot` | `off`: the aircraft's own lights shine on nothing | shining |
//! | `casters` | `off`: nothing drawn into the shadow maps | drawn |
//! | `rotors` | `off`: the propellers' discs and their shadow not drawn, to time what they cost (a propeller turning is then not seen at all); `noshadow`: their shadow alone not drawn | drawn |
//! | `glare` | `off`: the glare's passes after the splat not drawn | drawn |
//! | `tables` | `off`: the tables made every frame not made again: the sky's, the haze's, the weather map, the hills' shadows | made |
//! | `meter` | `off`: the exposure not metered; it stays where it is | metered |
//! | `survey` | present, with `telemetry`: once the picture is complete the flight is held and the page steps by itself through the settings above, `SURVEY` in lib.rs, each drawn for 1.5 s and timed for 3.5, and telemetry labels each second with the step it timed; the panel says when it is done (README, "Telemetry"). `survey=quick`: 0.2 s and 1.0, a record every quarter second, for a test; `survey=quick:k/n`, every nth step from the kth | absent |
//! | `scale` | the share of the canvas's size the scene is drawn at, from 0.25 to 1, the picture scaled up to the canvas, as `0.75`; `off` for the full size always, at full detail. Without it a flight's scale, detail and rate are chosen as it flies to hold the display's rate or a whole fraction of it, 30 at the least (`render::scale`, README "Render scale"); a still picture is drawn at the full size | chosen |
//! | `fidelity` | `slow:K`: the GPU's times the fidelity is told are K times what they were, as on a GPU K times slower: for timing what it would choose on such a GPU (`//app:fidelity_trace_test`); `fed`: told nothing of the page's own frames, only what a test gives `window.ezfsFidelityFeed` (app/src/fidelity.rs); neither for flying; `least:S`: the rate is kept down to a picture of S of the full size, 0.5 to 1 | `least:0.75` |
//! | `telemetry` | present: the page sends the server it was loaded from what it runs on, once, and how it runs, about every second, and says `telemetry` in the panel at the top right (`beacon.rs`; README, "Telemetry"). Nothing is sent without it | absent |
//! | `trace` | the name of a recorded flight (`recorded`), its aircraft and its time, from a file on this device, or fetched where that is turned on (adsb/README.md): the aircraft of its type flies its path. `aircraft` puts another in its place, and `date` with `time` say the moment to start at | none |
//! | `adsb` | a link to a recorded flight on a map (`recording::link`), where recordings are fetched: the address then has its `trace` | none |
//! | `fresh` | present: the tab's recovery from a lost device (a smaller budget) and the flight a reload left are forgotten, and the page starts as in a new tab (`recover::forget`, `resume::forget`) | absent |
//! | `freeze` | seconds the page's thread is held, once, as its picture is complete: for a test that the watchdog says so (`beacon::watch`) | none |
//! | `break-shader` | a draw's name, as `terrain`: its shader is given a line that does not compile, so that the page's start fails there, for a test of what it then shows and sends; with `:internal` after it, as `terrain:internal`, its making is said to fail with an internal error of the browser's (`render::scopes`), as a browser's compiler that fails on a shader says | none |
//! | `pad` | present: a panel shows every gamepad as the browser reports it: id, mapping, each axis, the buttons that are down | absent |
//! | `probe` | pixels whose luminance to read once the picture is settled, as `10,20;30,40`: see `measure.rs` | none |
//! | `manifest` | the list of aircraft to offer, a path on the server: for tests | `assets/aircraft/aircraft.json` |
//! | `volume` | the sound's level, from 0 to 4: 1 maps 89 Pa (133 dB) to full scale (`sound::synth::FULL_SCALE`), 0.5 is 6 dB quieter | 1 |
//! | `lights` | the aircraft's own lights' switches that are on, `exterior` and `landing` (Controls, N and H), comma separated; `off` for none | both; none in a round of Air Combat |
//! | `autopilot` | present: the autopilot engages at the start, as its long press engages it (`session::autopilot`); it does not engage on the ground. As `autopilot=100`, in its HDG mode: it turns to that true heading, degrees, and holds it | off |
//! | `autothrottle` | present: the autothrottle engages at the start, at the speed there (`session::autothrottle`); it does not engage on the ground | off |
//! | `lang` | the language of the player's texts, as `de` (lang/README.md) | English |
//!
//! Once the picture is complete the page says so, and what drawing it
//! takes, in attributes of its `<body>` that tools read: `measure.rs`.

use sim::atmosphere::Weather;
use sim::{Aircraft, Controls, Earth, Geodetic, State};

use crate::airport::{Airport, Site};
use crate::flight::{Beginning, Camera, Flight};

/// The least scale an address may hold.
pub const PINNED_LEAST: f32 = 0.25;

#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    /// Latitude and longitude, degrees.
    pub place: Option<(f64, f64)>,
    pub agl: f64,
    /// Degrees.
    pub heading: Option<f64>,
    /// Degrees up, when airborne.
    pub pitch: f64,
    /// Degrees right, when airborne.
    pub bank: f64,
    pub speed: Option<f64>,
    pub camera: Camera,
    /// The cockpit's camera is locked on the target chosen (`camera=locked`).
    pub locked: bool,
    pub paused: bool,
    pub bare: bool,
    /// Show the tutorial's prompt though the address says
    /// when it is (`tutorial::offer`): for its test.
    pub offer: bool,
    /// Air Combat: the round is so many seconds old, the guns firing on
    /// the way to the start and after it, for a picture of a fight.
    pub fight: Option<f64>,
    /// The parts off the aircraft at the start.
    pub broken: Vec<sim::Part>,
    /// The load the pilot has borne, g, and for how long, s.
    pub held_g: Option<(f64, f64)>,
    /// Draw nothing until the picture is complete. Loading is then not
    /// held up by frames nobody looks at, which matters where a frame
    /// takes a second to draw.
    pub still: bool,
    /// Frame-by-frame building selection and residency diagnostics.
    pub trace_buildings: bool,
    /// The flight moves only when the page is asked to step it, by this
    /// many seconds a step.
    pub stepped: Option<f64>,
    /// The aircraft is carried, not flown: `session::flight::carry`.
    pub carried: bool,
    /// How fast it turns, carried, degrees a second to the right.
    pub turn: f64,
    /// How fast it pitches up and banks right, carried, degrees a second.
    pub sway: (f64, f64),
    /// The exposure stays where it first settles.
    pub hold_exposure: bool,
    /// The terrain chosen as for a picture this share as tall: coarser
    /// tiles and strides at the same pixels, to time what its triangles
    /// cost a GPU. 1 as drawn.
    pub detail: f64,
    /// The buildings chosen as for a picture this factor as tall
    /// (`render::scale::REACH`), held; `None` where the fidelity chooses.
    pub reach: Option<f64>,
    /// The level every chunk of the airports' pavement is drawn at, the
    /// finest 0, in place of the one its footprint asks for: to look at
    /// what each level draws (`paving=2`).
    pub paving: Option<usize>,
    /// The airports' pavement drawn without its far field (`pavement=nofar`).
    pub no_far: bool,
    /// Frames are drawn when asked for, and not otherwise.
    pub driven: bool,
    /// The aircraft flown is not drawn, nor its shadow.
    pub hide_aircraft: bool,
    /// The propeller's speed to start with, rev/min, and how fast a
    /// carried flight's grows, e-folds a second; and its angle, degrees.
    pub rpm: Option<(f64, f64)>,
    pub propeller_angle: f64,
    /// A start in the air with its gear up (`gear=up`).
    pub gear_up: bool,
    /// The flap position that a start in the air has set (`flaps=30`), by
    /// its name in the aircraft's file.
    pub flaps: Option<String>,
    /// The chase camera's turn about the aircraft, degrees: yaw, pitch;
    /// and its distance, m, and vertical field of view, degrees.
    pub look: (f64, f64),
    pub lens: Option<(f64, f64)>,
    /// Its lens alone, degrees, where the aircraft is to fill the picture.
    pub fit: Option<f64>,
    /// Each frame's exposure, s, where the page fixes it.
    pub shutter: Option<f64>,
    /// The ordinary buildings are drawn (`buildings=none`: not, for
    /// timing what they cost).
    pub buildings: bool,
    /// The address says in which order the buildings and the ground are
    /// drawn (`buildings=depthfirst`, `groundfirst`).
    pub order_fixed: bool,
    pub vegetation: bool,
    /// The size of the canvas in device pixels, where it is not to
    /// follow the window: a picture of the same size on every screen.
    pub pixels: Option<(u32, u32)>,
    /// Count how much of the picture each draw shades.
    pub overdraw: bool,
    /// How the paint is drawn (`render::Renderer::show_paint_cover`).
    pub paint_cover: render::PaintShown,
    /// What the renderer leaves out to find where a GPU's time goes.
    pub tuning: render::Tuning,
    /// The render scale held, or None for one chosen (`render::scale`).
    pub scale: Option<f32>,
    /// The GPU's times as the fidelity is told them, times this
    /// (`fidelity=slow:K`); or the fidelity told only what a test feeds
    /// it (`fidelity=fed`).
    pub slow: f64,
    /// The least scale at which a rate is kept (`fidelity=least:S`).
    pub favoured: f64,
    pub fed: bool,
    /// Step through the settings that split a frame's time, once: how
    /// long each step is drawn before it is timed, how long it is timed,
    /// and how often telemetry sends a record meanwhile, ms.
    pub survey: Option<(f64, f64, f64)>,
    /// Which of the survey's steps: every `n`th from the `k`th, as
    /// (k, n), the first being 1; (1, 1) for all of them.
    pub survey_part: (usize, usize),
    /// Show every gamepad as the browser reports it.
    pub pad: bool,
    /// Send the server telemetry (`beacon`).
    pub telemetry: bool,
    /// The draw whose shader is to fail to compile.
    pub break_shader: Option<String>,
    /// The memory the page keeps to, MiB, whatever the device
    /// (`render::memory`): to try a budget on a device, or a phone's on a
    /// computer.
    pub budget: Option<u64>,
    /// Whether the address says the scene's samples (`samples`): a
    /// device's memory then chooses none (`render::memory::plan`).
    pub samples_asked: bool,
    /// When the device is to be lost on purpose, for a test of what the
    /// page does then (`recover`).
    pub lose: Option<Lose>,
    /// The recorded flight to fly, by its name, and its path once it is
    /// read (`recorded::opened`).
    pub trace: Option<String>,
    pub path: Option<std::rc::Rc<flightpath::Path>>,
    /// The link to the recorded flight to fly (`recording::link`).
    pub adsb: Option<String>,
    /// What the player is told of the recording as it begins, and until
    /// when, UTC.
    pub note: Option<(String, f64)>,
    /// The tab's recovery and the flight a reload left forgotten.
    pub fresh: bool,
    /// Seconds the page's thread is held once its picture is complete:
    /// for a test of the watchdog.
    pub freeze: Option<f64>,
    /// Pixels whose luminance to read.
    pub probe: Vec<(u32, u32)>,
    /// The code of the language of the player's texts; None for English.
    pub lang: Option<String>,
    /// Where the list of aircraft is.
    pub manifest: String,
    /// The aircraft's own lights' switches.
    pub lights: crate::flight::Switches,
    /// The autopilot engaged at the start, where it can be.
    pub autopilot: bool,
    /// The true heading it then turns to, degrees: none is LVL.
    pub autopilot_heading: Option<f64>,
    /// The autothrottle engaged at the start, where it can be.
    pub autothrottle: bool,
    /// The engine's sound's level (README, "Sound").
    pub volume: f64,
    /// What the pause menu changes: the aircraft, where, when, the
    /// weather, the loading and the sound (`settings`).
    pub settings: crate::settings::Settings,
}

impl Default for Start {
    fn default() -> Start {
        Start {
            place: None,
            agl: 0.0,
            heading: None,
            pitch: 0.0,
            bank: 0.0,
            speed: None,
            camera: Camera::Chase,
            locked: false,
            paused: false,
            bare: false,
            offer: false,
            fight: None,
            broken: Vec::new(),
            held_g: None,
            still: false,
            trace_buildings: false,
            stepped: None,
            carried: false,
            turn: 0.0,
            sway: (0.0, 0.0),
            hold_exposure: false,
            detail: 1.0,
            reach: None,
            slow: 1.0,
            favoured: render::scale::FAVOURED,
            fed: false,
            paving: None,
            no_far: false,
            driven: false,
            hide_aircraft: false,
            rpm: None,
            propeller_angle: 0.0,
            gear_up: false,
            flaps: None,
            look: (0.0, 0.0),
            lens: None,
            fit: None,
            shutter: None,
            buildings: true,
            order_fixed: false,
            vegetation: true,
            pixels: None,
            overdraw: false,
            paint_cover: render::PaintShown::Lit,
            tuning: render::Tuning::default(),
            scale: None,
            survey: None,
            survey_part: (1, 1),
            pad: false,
            telemetry: false,
            break_shader: None,
            samples_asked: false,
            budget: None,
            lose: None,
            freeze: None,
            fresh: false,
            trace: None,
            path: None,
            adsb: None,
            note: None,
            probe: Vec::new(),
            lang: None,
            manifest: crate::assets::MANIFEST.into(),
            lights: crate::flight::Switches::default(),
            autopilot: false,
            autopilot_heading: None,
            autothrottle: false,
            volume: 1.0,
            settings: crate::settings::Settings::default(),
        }
    }
}

/// The end of the runway that flights start from: Palo Alto's 31, the
/// one in use in the prevailing wind.
pub const RUNWAY: &str = "31";

/// The airport flights start at with no `airport` in the address and none
/// of the aircraft's own (`assets::Entry::home`), whose
/// runways the page has in a file of their own (`assets::AIRPORT`).
pub const HOME: &str = "KPAO";

/// The settings that define a flight: where and how it starts, what
/// flies, when and in what weather. A reload whose address has the same
/// ones resumes the flight (`resume`, `session::snapshot`); the others
/// (how it is drawn, what is measured, telemetry) can change across a
/// reload without starting it afresh.
pub const DEFINING: &[&str] = &[
    "airport", "runway", "mode", "lat", "lon", "agl", "heading", "pitch", "bank", "speed", "camera", "paused", "stepped", "carried", "turn", "sway", "date", "time",
    "wind", "temperature", "pressure", "visibility", "aerosol", "haze-height", "clouds", "marine", "turbulence", "aircraft", "armament", "manifest", "load", "lights", "rpm",
    "propeller-angle", "gear", "chase", "trace", "adsb",
];

/// Where a flight starts: the airport, by its location indicator, its
/// record, and the end of the runway taken off from, laid out.
#[derive(Clone, Debug)]
pub struct Chosen {
    pub code: String,
    pub airport: Airport,
    pub runway: String,
    pub site: Site,
}

/// The airport `start` needs the index for: the one it names, or `based`,
/// the aircraft's own, if it names no runway. A start at a place has the
/// airport for its next start on a runway, as after a crash.
pub fn indexed<'a>(start: &'a Start, based: Option<&'a str>) -> Option<&'a str> {
    start.settings.airport.as_deref().or(based.filter(|_| start.settings.runway.is_none()))
}

/// The airport and runway `start` asks for: Palo Alto from `home`, its
/// own file, or the one `indexed` gives, which is then looked up in
/// `index`, which the caller has fetched; the runway it names, or by
/// default 31 at Palo Alto and elsewhere the end most into the start's
/// wind.
pub fn chosen(start: &Start, home: &Airport, based: Option<&str>, index: Option<&session::index::Index>) -> Result<Chosen, String> {
    let asked = indexed(start, based);
    let (code, airport) = match asked {
        None => (HOME.to_string(), home.clone()),
        Some(code) => {
            let index = index.ok_or("The airport list is not available.")?;
            (code.to_string(), index.airport(code).ok_or(format!("airport={code}: the simulator does not have this airport"))?)
        }
    };
    let runway = match (&start.settings.runway, asked) {
        (Some(runway), _) => runway.clone(),
        (None, None) => RUNWAY.to_string(),
        (None, Some(_)) => airport.into_wind(start.settings.weather().wind).ok_or(format!("{code}: this airport has no runway"))?.id.clone(),
    };
    let site = airport.takeoff(&runway).ok_or(format!("runway={runway}: {code} does not have this runway"))?;
    Ok(Chosen { code, airport, runway, site })
}

/// The widest and the tallest canvas `pixels` may ask for: what WebGPU
/// guarantees for a texture (`maxTextureDimension2D`).
const MAX_PIXELS: u32 = 8192;

/// The fewest and the most steps a second `stepped` may ask for: a step
/// is never longer than the longest frame the page flies, `MAX_FRAME`.
const MIN_STEP_RATE: u32 = 10;
const MAX_STEP_RATE: u32 = 1000;

/// Whether a key is one that sites add to the addresses they link to, to
/// count who follows them.
fn counts(key: &str) -> bool {
    ["fbclid", "gclid", "msclkid"].contains(&key) || key.starts_with("utm_")
}

/// A value of an address with its `%2C` and the like read (RFC 3986,
/// section 2.1); a `%` that begins none stays.
fn decoded(value: &str) -> String {
    let bytes = value.as_bytes();
    let digit = |i: usize| bytes.get(i).and_then(|&b| (b as char).to_digit(16)).map(|d| d as u8);
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while i < bytes.len() {
        match (bytes[i], digit(i + 1), digit(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push(high << 4 | low);
                i += 3;
            }
            (byte, ..) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads a query string, with or without its leading `?`.
pub fn parse(query: &str) -> Result<Start, String> {
    let number = |key: &str, value: &str| {
        value
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| format!("{key}={value}: not a number"))
    };
    let mut start = Start::default();
    let (mut lat, mut lon) = (None, None);
    for pair in query.trim_start_matches('?').split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = &*decoded(value);
        match key {
            _ if counts(key) => {}
            "lat" => lat = Some(number(key, value)?),
            "lon" => lon = Some(number(key, value)?),
            "agl" => start.agl = number(key, value)?.max(0.0),
            "heading" => start.heading = Some(number(key, value)?),
            "pitch" => start.pitch = number(key, value)?.clamp(-90.0, 90.0),
            "bank" => start.bank = number(key, value)?.clamp(-180.0, 180.0),
            "probe" => {
                let pixel = |p: &str| {
                    let (x, y) = p.split_once(',')?;
                    Some((x.parse().ok()?, y.parse().ok()?))
                };
                start.probe = value
                    .split(';')
                    .map(|p| pixel(p).ok_or_else(|| format!("probe={value}: pixels, as 10,20;30,40")))
                    .collect::<Result<_, _>>()?;
            }
            "speed" => start.speed = Some(number(key, value)?),
            "camera" => {
                start.camera = match value {
                    "chase" => Camera::Chase,
                    "cockpit" => Camera::Cockpit,
                    "locked" => Camera::Cockpit,
                    "observer" => Camera::Observer,
                    _ => return Err(format!("camera={value}: chase, cockpit, locked or observer")),
                };
                start.locked = value == "locked";
            }
            "paused" => start.paused = true,
            "autothrottle" => start.autothrottle = true,
            "autopilot" => {
                start.autopilot = true;
                start.autopilot_heading = if value.is_empty() { None } else { Some(number(key, value)?) };
            }
            "bare" => start.bare = true,
            "offer" => start.offer = true,
            "fight" => start.fight = Some(number(key, value)?.clamp(0.0, 30.0)),
            "broken" => {
                let part = |name: &str| serde_json::from_value(name.into()).map_err(|_| format!("broken={value}: no part is called {name}"));
                start.broken = value.split(',').map(part).collect::<Result<_, _>>()?;
            }
            "held-g" => {
                let (g, seconds) = value.split_once(',').ok_or_else(|| format!("held-g={value}: g and seconds, as 7,5"))?;
                start.held_g = Some((number(key, g)?, number(key, seconds)?.clamp(0.0, 60.0)));
            }
            "opt" => {}
            "lang" => {
                let code = Some(value).filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_lowercase()));
                start.lang = Some(code.ok_or_else(|| format!("lang={value}: a language, as de"))?.to_string());
            }
            "still" => start.still = true,
            "trace-buildings" => start.trace_buildings = true,
            "stepped" if value.is_empty() => start.stepped = Some(crate::MAX_FRAME),
            "stepped" => {
                let rate = value.parse::<u32>().ok().filter(|rate| (MIN_STEP_RATE..=MAX_STEP_RATE).contains(rate));
                start.stepped = Some(1.0 / rate.ok_or_else(|| format!("stepped={value}: steps a second, {MIN_STEP_RATE} to {MAX_STEP_RATE}"))? as f64);
            }
            "carried" => start.carried = true,
            "turn" => start.turn = number(key, value)?,
            "sway" => {
                let (pitch, bank) = value.split_once(',').ok_or_else(|| format!("sway={value}: two rates, as 6.7,20"))?;
                start.sway = (number(key, pitch)?, number(key, bank)?);
            }
            "hold-exposure" => start.hold_exposure = true,
            "driven" => start.driven = true,
            "hide-aircraft" => start.hide_aircraft = true,
            "rpm" => {
                let (speed, rate) = value.split_once(',').unwrap_or((value, "0"));
                start.rpm = Some((number(key, speed)?.max(0.0), number(key, rate)?));
            }
            "propeller-angle" => start.propeller_angle = number(key, value)?,
            "gear" => {
                start.gear_up = match value {
                    "up" => true,
                    "down" => false,
                    _ => return Err(format!("gear={value}: up or down")),
                }
            }
            "flaps" => start.flaps = Some(value.to_string()),
            "chase" => {
                let parts: Vec<&str> = value.split(',').collect();
                let fits = parts.len() == 4 && parts[2] == "fit";
                let numbers = parts.iter().enumerate().filter(|&(n, _)| !(fits && n == 2)).map(|(_, p)| number(key, p)).collect::<Result<Vec<f64>, _>>()?;
                (start.lens, start.fit) = (None, None);
                match numbers[..] {
                    [yaw, pitch, lens] if fits && lens > 0.0 && lens < 180.0 => {
                        start.look = (yaw, pitch);
                        start.fit = Some(lens);
                    }
                    [yaw, pitch] => start.look = (yaw, pitch),
                    [yaw, pitch, distance, lens] if distance > 0.0 && lens > 0.0 && lens < 180.0 => {
                        start.look = (yaw, pitch);
                        start.lens = Some((distance, lens));
                    }
                    _ => return Err(format!("chase={value}: yaw,pitch in degrees, or yaw,pitch,distance in m or fit,lens in degrees")),
                }
            }
            "shutter" => match number(key, value)? {
                t if t > 0.0 && t <= 1.0 => start.shutter = Some(t),
                _ => return Err(format!("shutter={value}: an exposure, s, over 0 and at most 1")),
            },
            "buildings" if value.starts_with("room:") => {
                let mib = value.strip_prefix("room:").and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=1024).contains(n));
                start.tuning.city_room = mib.ok_or_else(|| format!("buildings={value}: room:N, the most each buffer of the buildings may hold, MiB, 1 to 1024"))?;
            }
            "vegetation" if value == "none" => start.vegetation = false,
            "buildings" if value == "none" => start.buildings = false,
            "buildings" if value == "hidden" => start.tuning.no_buildings = true,
            "buildings" if value == "solid" => start.tuning.solid_buildings = true,
            "buildings" if value == "full" => start.tuning.houses_full = true,
            "buildings" if value == "depthfirst" => (start.tuning.depth_first, start.order_fixed) = (true, true),
            "buildings" if value == "groundfirst" => start.order_fixed = true,
            "buildings" if value == "timed" => start.tuning.depth_timed = true,
            "buildings" if value == "farthin" => start.tuning.far_thin = true,
            "buildings" if value == "crawl" => start.tuning.far_crawl = true,
            "buildings" if value.starts_with("onesample:") => {
                let pixels = value.strip_prefix("onesample:").and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=64).contains(n));
                start.tuning.large_pixels = pixels.ok_or_else(|| format!("buildings={value}: onesample:N, the pixels across a building is drawn with one sample from, 1 to 64 (16 the default's)"))?;
            }
            "a2c" if value == "off" => start.tuning.coverage = false,
            "clouds-steps" if value == "half" => start.tuning.cloud_half_steps = true,
            "clouds-steps" => return Err(format!("clouds-steps={value}: half")),
            "cloud-resolve" if value == "off" => start.tuning.no_cloud_resolve = true,
            "cloud-resolve" => return Err(format!("cloud-resolve={value}: off")),
            "cloud-weather" if value == "off" => start.tuning.no_cloud_weather = true,
            "cloud-history" if value == "off" => start.tuning.no_cloud_history = true,
            "cloud-history" => return Err(format!("cloud-history={value}: off")),
            "cloud-truth" if value == "on" => start.tuning.cloud_truth = true,
            "cloud-truth" => return Err(format!("cloud-truth={value}: on")),
            "haze-truth" if value == "on" => start.tuning.haze_truth = true,
            "haze-truth" => return Err(format!("haze-truth={value}: on")),
            "cloud-weather" => return Err(format!("cloud-weather={value}: off")),
            // WebGPU allows 1 and 4 (a texture of 2 samples is refused).
            // A count is the whole scene with that many, not the hybrid.
            "samples" if ["1", "4"].contains(&value) => {
                start.tuning.samples = value.parse().expect("a number");
                start.tuning.hybrid = false;
                start.samples_asked = true;
            }
            // The solid surfaces with one sample a pixel, what is thin
            // with four, laid over them (`render::Tuning::hybrid`).
            "samples" if value == "hybrid" => {
                start.tuning.hybrid = true;
                start.samples_asked = true;
            }
            "edges" if value == "off" => start.tuning.no_edges = true,
            "edges" => return Err(format!("edges={value}: off")),
            "samples" => return Err(format!("samples={value}: 1 or 4, the counts WebGPU allows, or hybrid")),
            // The scene's multisampled targets narrowed, to time their
            // bytes a sample (`render::Tuning::narrow`): not for looking at.
            "narrow" => {
                start.tuning.narrow |= match value {
                    "colour" => 1,
                    "distance" => 2,
                    "depth" => 4,
                    "all" => 7,
                    // The distance target not drawn at all.
                    "nodistance" => 8,
                    _ => return Err(format!("narrow={value}: colour, distance, depth, all or nodistance")),
                }
            }
            "a2c" => return Err(format!("a2c={value}: off")),
            "roads" if value == "far" => start.tuning.far_roads = true,
            "roads" if value == "skipempty" => start.tuning.roads_skip = true,
            "roadsfar" => {
                let samples = value.parse::<f32>().ok().filter(|n| (0.5..=2.8).contains(n));
                let samples = samples.ok_or_else(|| format!("roadsfar={value}: the samples of the roads' table a pixel from which the far field has it whole, 0.5 to 2.8 (the default's 2.8)"))?;
                start.tuning.roads_far = (samples * 10.0).round() as u32;
            }
            "roads" if value == "off" => start.tuning.roads_off = true,
            "roads" if value == "matt" => start.tuning.roads_matt = true,
            "roads" if value == "no-traffic" => start.tuning.no_traffic = true,
            "roads" if value == "near" => start.tuning.near_roads = true,
            "tone" if value == "linear" => start.tuning.linear_picture = true,
            "tone" => return Err(format!("tone={value}: linear")),
            // A part of the vehicles' work left out, to time it: `TRAFFIC_*` in roads.wgsl.
            "traffic" => {
                start.tuning.traffic_part = ["walk", "drawing", "slots", "lamps", "mean"].iter().position(|&part| part == value).map(|n| n as u32 + 1).ok_or_else(|| format!("traffic={value}: walk, drawing, slots, lamps or mean"))?;
            }
            "roads" => return Err(format!("roads={value}: far, near, skipempty, matt, no-traffic or off")),
            "shadow" if value == "no-hills" => start.tuning.no_hill_shadow = true,
            "shadow" if value == "no-aircraft" => start.tuning.no_aircraft_shadow = true,
            "shadow" if value == "no-landmarks" => start.tuning.no_landmark_shadow = true,
            "shadow" if value == "no-clouds" => start.tuning.no_cloud_shadow = true,
            "shadow" => return Err(format!("shadow={value}: no-hills, no-aircraft, no-landmarks or no-clouds")),
            "night" if value == "no-points" => start.tuning.no_land_points = true,
            "night" if value == "no-pools" => start.tuning.no_pools = true,
            "night" if value == "no-windows" => start.tuning.no_windows = true,
            "night" => return Err(format!("night={value}: no-points, no-pools or no-windows")),
            "day" if value == "off" => start.tuning.no_day = true,
            "day" => return Err(format!("day={value}: off")),
            "dark" if value == "hybrid" => start.tuning.no_dark = true,
            "dark" => return Err(format!("dark={value}: hybrid")),
            "spare" if value == "late" => start.tuning.spare_late = true,
            "spare" => return Err(format!("spare={value}: late")),
            "anisotropy" => {
                start.tuning.anisotropy = value.parse().ok().filter(|a| [1, 2, 4, 8, 16].contains(a)).ok_or_else(|| format!("anisotropy={value}: 1, 2, 4, 8 or 16"))?;
            }
            "terrain" if value == "flat" => start.tuning.terrain_flat = true,
            "terrain" if value == "off" => start.tuning.no_terrain = true,
            "terrain" if value == "sky" => {
                start.tuning.no_terrain = true;
                start.tuning.sky_all_round = true;
            }
            "terrain" => return Err(format!("terrain={value}: flat, off or sky")),
            "scale" if value == "off" => start.scale = Some(1.0),
            "scale" => match value.parse::<f32>() {
                Ok(scale) if (PINNED_LEAST..=1.0).contains(&scale) => start.scale = Some(scale),
                _ => return Err(format!("scale={value}: a share from {PINNED_LEAST} to 1, or off")),
            },
            "fidelity" if value == "fed" => start.fed = true,
            "fidelity" if value.starts_with("least:") => match value["least:".len()..].parse::<f64>() {
                Ok(least) if (0.5..=1.0).contains(&least) => start.favoured = least,
                _ => return Err(format!("fidelity={value}: least:S, S from 0.5 to 1")),
            },
            "fidelity" => match value.strip_prefix("slow:").and_then(|k| k.parse::<f64>().ok()) {
                Some(k) if k > 0.0 && k.is_finite() => start.slow = k,
                _ => return Err(format!("fidelity={value}: slow:K, K above 0, least:S, or fed")),
            },
            "water" if value == "flat" => start.tuning.water_flat = true,
            "water" if value == "noclouds" => start.tuning.water_no_clouds = true,
            "water" if value == "noglitter" => start.tuning.water_no_glitter = true,
            "water" if value == "nobody" => start.tuning.water_no_body = true,
            "water" if value == "fixedfetch" => start.tuning.water_fixed_fetch = true,
            "water" if value == "fixedreflectance" => start.tuning.water_fixed_reflectance = true,
            "water" if value == "noseen" => start.tuning.water_no_seen = true,
            "water" if value == "noshadows" => start.tuning.water_no_shadows = true,
            "water" if value == "counts" => start.tuning.water_counts = true,
            "water" if value == "counts2" => (start.tuning.water_counts, start.tuning.water_counts_second) = (true, true),
            "water" if value == "noterrainshadow" => start.tuning.water_no_terrain_shadow = true,
            "water" if value == "noaircraftshadow" => start.tuning.water_no_aircraft_shadow = true,
            "water" if value == "nolandmarkshadow" => start.tuning.water_no_landmark_shadow = true,
            "water" if value == "nocloudshadow" => start.tuning.water_no_cloud_shadow = true,
            "water" => return Err(format!("water={value}: flat, noclouds, noglitter or nobody")),
            "mirror" if value == "even" => start.tuning.mirror_even = true,
            "mirror" if value == "unshadowed" => start.tuning.mirror_unshadowed = true,
            "mirror" => match value.parse::<u32>() {
                Ok(n @ (1 | 2 | 4 | 8)) => start.tuning.mirror_samples = n,
                _ => return Err(format!("mirror={value}: 8, 4, 2 or 1 samples, or even")),
            },
            "foam" if value == "off" => start.tuning.no_foam = true,
            "foam" if value == "unread" => start.tuning.foam_unread = true,
            "registers" if value == "probe" => start.tuning.live_probe = 15,
            "registers" if value == "probeland" => start.tuning.live_probe = 1,
            "registers" if value == "probeshore" => start.tuning.live_probe = 2,
            "registers" if value == "probewater" => start.tuning.live_probe = 4,
            "registers" if value == "probesea" => start.tuning.live_probe = 8,
            "registers" => return Err(format!("registers={value}: probe")),
            "foam" if value == "fixed" => start.tuning.foam_fixed = true,
            "foam" if value == "unlit" => start.tuning.foam_unlit = true,
            "foam" if value == "linear" => start.tuning.foam_linear = true,
            "prepass" if value == "on" || value == "off" => start.tuning.prepass = Some(value == "on"),
            "prepass" => return Err(format!("prepass={value}: on or off")),
            "paving" => match value.parse::<usize>() {
                Ok(level) => start.paving = Some(level),
                _ => return Err(format!("paving={value}: a level of the pavement, the finest 0")),
            },
            "reach" => match value.parse::<f64>() {
                Ok(factor) if (1.0..=render::scale::farthest()).contains(&factor) => start.reach = Some(factor),
                _ => return Err(format!("reach={value}: a factor from 1 to {:.2}", render::scale::farthest())),
            },
            "detail" => match value.parse::<f64>() {
                Ok(share) if share > 0.0 && share <= 1.0 => start.detail = share,
                _ => return Err(format!("detail={value}: a share above 0, at most 1")),
            },
            "shadows" if value == "off" => start.tuning.no_shadows = true,
            "aerial" if value == "off" => start.tuning.no_aerial = true,
            "pavement" if value == "off" => start.tuning.no_pavement = true,
            "pavement" if value == "flat" => start.tuning.pavement_flat = true,
            "pavement" if value == "nopaint" => start.tuning.pavement_no_paint = true,
            "pavement" if value == "nofar" => start.no_far = true,
            "pavement" => return Err(format!("pavement={value}: off, flat, nopaint or nofar")),
            "landmarks" if value == "off" => start.tuning.no_landmarks = true,
            "decks" if value == "off" => start.tuning.no_decks = true,
            "lamps" if value == "off" => start.tuning.no_lights = true,
            "waves" if value == "off" => start.tuning.no_waves = true,
            "waves" if value == "onecorner" => start.tuning.wave_corners = 1,
            "waves" if value == "noreads" => start.tuning.wave_reads_off = true,
            "waves" if value.parse::<u32>().is_ok_and(|n| (1..=7).contains(&n)) => start.tuning.wave_bands = value.parse().unwrap_or(0),
            "mottle" if value == "off" => start.tuning.no_mottle = true,
            "spot" if value == "off" => start.tuning.no_spot = true,
            "spot" if value == "once" => start.tuning.spot_once = true,
            "casters" if value == "off" => start.tuning.no_casters = true,
            "rotors" if value == "off" => start.tuning.no_rotor_discs = true,
            "rotors" if value == "noshadow" => start.tuning.rotor_shadow_off = true,
            "glare" if value == "off" => start.tuning.no_glare = true,
            "tables" if value == "off" => start.tuning.no_tables = true,
            "tables" if value == "noskyview" => start.tuning.no_sky_view = true,
            "tables" if value == "noaerial" => start.tuning.no_aerial_table = true,
            "tables" if value == "noshadow" => start.tuning.no_sun_shadow = true,
            "meter" if value == "off" => start.tuning.no_meter = true,
            "spot" => return Err(format!("spot={value}: off, or once (the landing lights on land and road worked out together)")),
            "shadows" | "aerial" | "landmarks" | "decks" | "lamps" | "foam" | "mottle" | "casters" | "rotors" | "glare" | "tables" | "meter" => {
                return Err(format!("{key}={value}: off"));
            }
            "waves" => return Err(format!("waves={value}: off, onecorner, noreads, or 1 to 7 bands")),
            "survey" if value.is_empty() => start.survey = Some((1500.0, 3500.0, 1000.0)),
            "survey" if value == "quick" || value.starts_with("quick:") => {
                start.survey = Some((200.0, 1000.0, 250.0));
                if let Some(part) = value.strip_prefix("quick:") {
                    let parsed = part.split_once('/').and_then(|(k, n)| Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?)));
                    start.survey_part = parsed.filter(|&(k, n)| (1..=n).contains(&k)).ok_or_else(|| format!("survey={value}: quick:k/n, the kth of every n steps"))?;
                }
            }
            "survey" => return Err(format!("survey={value}: quick, quick:k/n or nothing")),
            "buildings" => return Err(format!("buildings={value}: none, hidden, solid (in the hybrid scene's solid pass), full (every house with all its detail), depthfirst (the ground under what the thin pass covers whole not shaded), groundfirst (the ground shaded before the buildings), timed (the one or the other of those, by the GPU's times), farthin (far buildings with four samples), crawl (far buildings not calmed by day), onesample:N (buildings N pixels across or more with one sample) or room:N (no buffer of the buildings over N MiB)")),
            "pixels" => {
                let size = value.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                let fits = |(w, h): &(u32, u32)| (1..=MAX_PIXELS).contains(w) && (1..=MAX_PIXELS).contains(h);
                start.pixels = Some(size.filter(fits).ok_or_else(|| format!("pixels={value}: a size, as 1280x720"))?);
            }
            "overdraw" => start.overdraw = true,
            "paint-cover" => {
                start.paint_cover = match value {
                    "" => render::PaintShown::Cover,
                    "black" => render::PaintShown::Black,
                    _ => return Err(format!("paint-cover={value}: nothing, or black")),
                }
            }
            "pad" => start.pad = true,
            "volume" => {
                start.volume = value
                    .parse::<f64>()
                    .ok()
                    .filter(|v| (0.0..=4.0).contains(v))
                    .ok_or_else(|| format!("volume={value}: a level from 0 to 4, 1 as it is made"))?
            }
            "telemetry" => start.telemetry = true,
            "trace" if value.is_empty() => return Err("trace=: a recording's name".into()),
            "trace" => start.trace = Some(value.into()),
            "adsb" => start.adsb = Some(value.into()),
            "fresh" if value.is_empty() => start.fresh = true,
            "freeze" => start.freeze = Some(value.parse::<f64>().ok().filter(|s| (0.0..=60.0).contains(s)).ok_or_else(|| format!("freeze={value}: seconds, up to 60"))?),
            "break-shader" if value.is_empty() => return Err("break-shader=: a draw's name, as terrain".into()),
            "break-shader" => start.break_shader = Some(value.into()),
            "budget" => start.budget = Some(value.parse::<u64>().ok().filter(|&mib| mib > 0).ok_or_else(|| format!("budget={value}: MiB, as 256"))?),
            "lose" if value == "device" => start.lose = Some(Lose::Always),
            "lose" if value == "once" => start.lose = Some(Lose::Once),
            "lose" => return Err(format!("lose={value}: device, or once")),
            "manifest" if value.is_empty() => return Err(format!("{key}=: needs a value")),
            "manifest" => start.manifest = value.into(),
            "lights" => {
                let mut on = crate::flight::Switches { exterior: false, landing: false };
                for switch in value.split(',').filter(|s| !s.is_empty() && *s != "off") {
                    match switch {
                        "exterior" => on.exterior = true,
                        "landing" => on.landing = true,
                        _ => return Err(format!("lights={value}: exterior, landing or off")),
                    }
                }
                start.lights = on;
            }
            _ => start.settings.read(key, value).unwrap_or_else(|| Err(format!("{key}: not a known setting")))?,
        }
    }
    start.place = match (lat, lon) {
        (Some(lat), Some(lon)) => Some((lat, lon)),
        (None, None) => None,
        _ => return Err("lat and lon go together".into()),
    };
    Ok(start)
}

/// Palo Alto's longitude, degrees east: where the tutorial's sun is at
/// its highest (`flown`).
const HOME_LONGITUDE: f64 = -122.1150;

/// The start a page flies: `start` itself, or with a tutorial in its
/// address the tutorial's flight in place of the address's (the 172 on
/// Palo Alto's runway 31, in the chase view, calm and clear, today at
/// the sun's highest there). The page prints the address's (`kept`), and
/// a tutorial ended leaves those.
pub fn flown(start: &Start) -> Start {
    let Some(tutorial) = &start.settings.tutorial else { return start.clone() };
    let address = &start.settings;
    let noon = (12.0 - HOME_LONGITUDE / 15.0) * 3600.0;
    let settings = crate::settings::Settings {
        aircraft: None,
        airport: None,
        runway: Some(RUNWAY.to_string()),
        date: None,
        time: Some(noon.rem_euclid(sky::time::DAY)),
        wind: (0.0, 0.0),
        clouds: String::new(),
        marine: None,
        turbulence: sim::atmosphere::Turbulence::Auto,
        load: None,
        sound: address.sound,
        damage: address.damage,
        tutorial: Some(tutorial.clone()),
        ..crate::settings::Settings::default()
    };
    Start { settings, place: None, agl: 0.0, heading: None, camera: Camera::Chase, paused: false, ..start.clone() }
}

/// The settings the address keeps: its own, but in a tutorial not those
/// of another aircraft than the 172 it flies, which are not the 172's.
pub fn kept(start: &Start) -> crate::settings::Settings {
    let settings = start.settings.clone();
    match settings.tutorial {
        Some(_) => crate::settings::Settings { aircraft: None, armament: None, load: None, ..settings },
        None => settings,
    }
}

/// The time to start at, UTC POSIX seconds: the date and time asked
/// for, each defaulting to that of `now`.
pub fn utc(start: &Start, now: f64) -> f64 {
    let today = (now / sky::time::DAY).floor();
    let day = start.settings.date.map_or(today, |(y, m, d)| sky::time::days_from_civil(y, m, d) as f64);
    let time = start.settings.time.unwrap_or(now - today * sky::time::DAY);
    day * sky::time::DAY + time
}

/// The weather to start in.
pub fn weather(start: &Start) -> Weather {
    start.settings.weather()
}

/// The air a start is solved in: a recorded flight's is at its ground
/// speed, in its wind at its time.
pub fn solved_in(start: &Start) -> (Weather, Option<f64>) {
    if start.path.is_some() { (weather(start), Some(utc(start, 0.0))) } else { (Weather::STANDARD, None) }
}

/// The aircraft as the settings load it (`load`), and its loads, kg a
/// station: `base` and None at its reference loading.
pub fn loaded(start: &Start, base: &Aircraft) -> Result<(Aircraft, Option<sim::loading::Loads>), String> {
    let loads = start.settings.loads(base.description.loading.as_ref())?;
    if let Some(name) = &start.flaps {
        base.flap_position(name).ok_or_else(|| format!("flaps={name}: the aircraft has no such position"))?;
    }
    Ok(match loads.and_then(|l| base.load(&l)) {
        Some(ac) => (ac, loads),
        None => (base.clone(), None),
    })
}

/// The point whose terrain must be loaded before `flight` can be called.
pub fn place(start: &Start, site: &Site) -> (f64, f64) {
    start.place.unwrap_or_else(|| {
        let runway = site.start();
        (runway.lat.to_degrees(), runway.lon.to_degrees())
    })
}

/// The flight to start with, at `utc` (POSIX seconds), solved at once.
pub fn flight(start: &Start, ac: &Aircraft, earth: &Earth, site: &Site, utc: f64) -> Flight {
    finished(start, ac, earth, begin(start, ac, earth, site).solved(ac, earth), utc)
}

/// The flight to start with where it is asked for, nothing solved yet:
/// `finished` makes the rest of it.
pub fn begin(start: &Start, ac: &Aircraft, earth: &Earth, site: &Site) -> Beginning {
    if let Some(begun) = start.path.as_ref().and_then(|path| session::flight::begin_on(ac, earth, path, utc(start, 0.0))) {
        return begun;
    }
    let heading = start.heading.map_or(site.heading, f64::to_radians);
    let (lat, lon) = place(start, site);
    let (lat, lon) = (lat.to_radians(), lon.to_radians());
    // The start's own place: a start far from the site has no tiles there.
    let on_runway = || Flight::standing(ac, earth, lat, lon, heading);
    if start.agl > 0.0 {
        let height = (earth.ground)(lat, lon) + start.agl;
        let flaps = start.flaps.as_ref().and_then(|name| ac.flap_position(name)).unwrap_or(0.0);
        let controls = Controls { throttle: 0.6, flaps, gear: if start.gear_up { 1.0 } else { 0.0 }, ..Controls::default() };
        let state = State::at(Geodetic { lat, lon, height }, heading, speed(start, ac)).airborne(ac, &controls);
        session::flight::begin_as_put(ac, earth, Flight { state, controls, parking_brake: false, ..on_runway() })
    } else if start.carried {
        // It rolls the way it faces, standing on its wheels as
        // `flight::carry` stands it.
        let rolling = State::at(Geodetic { lat, lon, height: 0.0 }, heading, speed(start, ac)).vel;
        let standing = on_runway();
        Beginning::made(Flight { state: State { vel: rolling, ..standing.state }, ..standing })
    } else {
        session::flight::begin_at_rest(ac, earth, lat, lon, heading)
    }
}

/// The true airspeed to start with, m/s.
fn speed(start: &Start, ac: &Aircraft) -> f64 {
    let least = if ac.helicopter.is_some() { 0.0 } else { 60.0 };
    start.speed.unwrap_or_else(|| session::flight::approach_speed(ac).max(least))
}

/// The flight `placed` (`begin`), with all else that the start asks for.
pub fn finished(start: &Start, ac: &Aircraft, earth: &Earth, placed: Flight, utc: f64) -> Flight {
    let placed = if start.path.is_some() {
        placed
    } else if start.agl > 0.0 {
        // Nose up is a turn about the body's right, its y axis; a bank
        // to the right then one about its forward x axis.
        let level = placed.state.att;
        let att = level * glam::DQuat::from_rotation_y(start.pitch.to_radians()) * glam::DQuat::from_rotation_x(start.bank.to_radians());
        // Carried, it goes level whatever way it looks.
        let along = if start.carried { level } else { att };
        // The speed is through the air; the picture of a carried aircraft
        // has no wind.
        let wind = if start.carried { glam::DVec3::ZERO } else { earth.wind(placed.state.pos) };
        // A helicopter does not fly where its nose points.
        let vel = if ac.helicopter.is_some() { along * level.inverse() * placed.state.vel } else { along * glam::DVec3::new(speed(start, ac), 0.0, 0.0) };
        Flight { state: State { att, vel: vel + wind, ..placed.state }, ..placed }
    } else {
        placed
    };
    let rad = sim::propulsion::rad_per_s;
    let placed = Flight {
        state: State {
            engine_speed: start.rpm.map_or(placed.state.engine_speed, |(rpm, _)| rad(rpm)),
            propeller_angle: start.propeller_angle.to_radians().rem_euclid(std::f64::consts::TAU),
            damage: start.broken.iter().fold(placed.state.damage, |d, &part| d.struck(ac, part, 1.0)),
            ..placed.state
        },
        spool: start.rpm.map_or(0.0, |(_, rate)| rate),
        eyes: start.held_g.map_or(placed.eyes, |(g, seconds)| session::eyes::Eyes::held(ac, g, seconds)),
        ..placed
    };
    let placed = if start.autopilot && start.path.is_none() {
        let off = session::autopilot::Autopilot { heading: start.autopilot_heading.map(|h| h.to_radians().rem_euclid(std::f64::consts::TAU)), ..placed.autopilot };
        Flight { autopilot: session::autopilot::toggle(ac, earth, &off, &placed.state, &placed.controls), ..placed }
    } else {
        placed
    };
    let placed = if start.autothrottle {
        Flight { autothrottle: session::autothrottle::toggle(ac, earth, &placed.autothrottle, &placed.state, &placed.controls), ..placed }
    } else {
        placed
    };
    Flight {
        camera: start.camera,
        paused: start.paused,
        carried: start.carried,
        turn: start.turn.to_radians(),
        sway: [start.sway.0.to_radians(), start.sway.1.to_radians()],
        weather: weather(start),
        utc: if start.path.is_some() { placed.utc } else { utc },
        lights: start.lights,
        look: session::look::Look {
            cockpit: if start.camera == Camera::Cockpit { session::look::Offset { yaw: start.look.0.to_radians(), pitch: start.look.1.to_radians() } } else { placed.look.cockpit },
            chase: session::look::Offset { yaw: start.look.0.to_radians(), pitch: start.look.1.to_radians() },
            chase_lens: start.lens.map(|(distance, lens)| (distance, lens.to_radians())),
            chase_fit: start.fit.map(f64::to_radians),
            lock: start.locked.then(|| session::head::Head::turned(Default::default())),
            ..placed.look
        },
        ..placed
    }
}

/// When a test loses the device on purpose (`lose`), three frames
/// into the flight: `device`, on every start, so that the start after
/// it loses it too; `once`, on a start that is not a recovery from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lose {
    Always,
    Once,
}

impl Lose {
    /// Whether a start that is (or is not) a recovery loses it.
    pub fn now(self, recovering: bool) -> bool {
        self == Lose::Always || !recovering
    }
}
