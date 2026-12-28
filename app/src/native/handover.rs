//! A flight handed over from one program to another that then flies on with
//! it (native/swap/README.md). The one that flies says all of it
//! (`Sim::hand_over`). The other starts with it (`Sim::take_up`), loads its
//! place unseen (`Sim::load`), is told where it has come to (`Sim::follow`),
//! and at last draws in a window (`Sim::show`) and flies (`Sim::release`).
//!
//! The two may be of different versions. A field that is missing takes its
//! default. Where the flight itself cannot be read, a plain flight starts at
//! its place.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Options, Sim};
use crate::{App, platform, scene::Visual};

/// The flight of a program, and what that program held about it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Handover {
    /// Of `session::snapshot`: how the flight and the round are written.
    format: u32,
    /// The page's address now: the settings, the aircraft and the airport.
    address: String,
    place: Place,
    /// `session::flight::Flight`; its strips and wheels, for which its state
    /// has values.
    flight: Value,
    shape: (usize, usize),
    /// `combat::Combat`, in a round.
    combat: Value,
    /// `lessons::Run` and `lessons::run::Known`, in a lesson.
    lesson: Value,
    /// `session::tutorial::Run`, in the tutorial.
    tutorial: Value,
    /// The pause menu is open.
    menu: bool,
    hands: Hands,
    /// The next frame's, EV at ISO 100.
    exposure: Option<f32>,
    /// The fidelity's: scale, rung, rate and reach.
    level: Option<(f32, usize, f64, usize)>,
}

/// Where the aircraft is: enough for a plain flight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Place {
    /// Degrees.
    lat: f64,
    lon: f64,
    heading: f64,
    /// Above the ground, m; 0 on it.
    agl: f64,
    /// True airspeed, m/s.
    speed: f64,
}

/// What the flight holds of the pilot's hands that a reload does not keep.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Hands {
    lever: input::lever::Lever,
    /// The id of the device whose lever that is.
    lever_on: Option<String>,
    /// Each lever by its device, as `input::Tracking::levers` has them.
    levers: Vec<(String, f64)>,
    gesture: input::throttle::Throttle,
    collective: input::throttle::Collective,
    rests: session::rotorcraft::Rests,
}

/// Flying lower than this, or this soon at the ground, is no time to stop.
const LOW: f64 = 100.0;
const SOON: f64 = 20.0;
/// Nor is rolling faster than this, m/s, or turning faster, rad/s.
const ROLLING: f64 = 10.0;
const TURNING: f64 = 0.35;

/// The address without the tutorial's step, which changes as it is flown.
fn lasting(address: &str) -> String {
    address.trim_start_matches('?').split('&').filter(|pair| pair.split('=').next() != Some("tutorial")).collect::<Vec<_>>().join("&")
}

impl Handover {
    pub fn parse(json: &str) -> Result<Handover, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    /// Whether a program that has loaded this one can take `next` up: the
    /// same aircraft with the same settings.
    pub fn leads_to(&self, next: &Handover) -> bool {
        lasting(&self.address) == lasting(&next.address) && self.shape == next.shape
    }

    /// The address of a plain flight at its place.
    fn plain(&self) -> String {
        let Place { lat, lon, heading, agl, speed } = self.place;
        let dropped = ["lat", "lon", "agl", "heading", "pitch", "bank", "speed", "tutorial", "lesson", "mode", "trace", "adsb"];
        let kept: Vec<&str> = self.address.trim_start_matches('?').split('&').filter(|pair| !pair.is_empty() && !dropped.contains(&pair.split('=').next().unwrap_or(""))).collect();
        format!("?{}&lat={lat}&lon={lon}&agl={agl}&heading={heading}&speed={speed}", kept.join("&"))
    }

    fn flown(&self) -> Result<(session::flight::Flight, Option<combat::Combat>), String> {
        if !session::snapshot::reads(self.format) {
            return Err(format!("a flight of format {}", self.format));
        }
        let hands = &self.hands;
        let flight: session::flight::Flight = Deserialize::deserialize(&self.flight).map_err(|e| format!("the flight: {e}"))?;
        let flight = session::flight::Flight { lever: hands.lever, throttle_gesture: hands.gesture, collective: hands.collective, rests: hands.rests, ..flight };
        Ok((flight, Deserialize::deserialize(&self.combat).map_err(|e| format!("the round: {e}"))?))
    }
}

/// Puts the simulator's flight where `handover` says; `first`: it is the one
/// that it started with.
fn apply(app: &mut App, handover: &Handover, first: bool) -> Result<(), String> {
    if handover.shape != (app.base.strips.len(), app.base.contacts.len()) {
        return Err("the aircraft has other strips or wheels".into());
    }
    let (flight, combat) = handover.flown()?;
    let lesson: Option<crate::lesson::Carried> = Deserialize::deserialize(&handover.lesson).map_err(|e| format!("the lesson: {e}"))?;
    let tutorial: Option<session::tutorial::Run> = Deserialize::deserialize(&handover.tutorial).map_err(|e| format!("the tutorial: {e}"))?;
    if *app.window.address.borrow() != handover.address {
        app.start.settings = crate::start::kept(&crate::start::parse(&handover.address)?);
        *app.window.address.borrow_mut() = handover.address.clone();
    }
    if flight.loads != app.flight.loads {
        app.aircraft = flight.loads.and_then(|loads| app.base.load(&loads)).unwrap_or_else(|| app.base.clone());
        app.visual = Visual::new(app.visual.model.clone(), &app.aircraft);
    }
    if first || flight.weather != app.flight.weather {
        app.renderer.set_atmosphere(&crate::render_atmosphere(&app.atmosphere, &flight.weather));
    }
    if first || (flight.utc - app.flight.utc).abs() > 60.0 {
        app.renderer.set_stars(&crate::render_stars(&app.stars, flight.utc));
    }
    (app.flight, app.combat) = (flight, combat);
    (app.placing, app.beginning) = (None, None);
    app.tutorial = tutorial;
    crate::lesson::take_up(app, lesson);
    if let Some(ev100) = handover.exposure.filter(|ev| ev.is_finite()) {
        (app.exposure.ev100, app.exposure.metered) = (ev100, true);
    }
    Ok(())
}

impl Sim {
    /// All of the flight, for another program.
    pub fn hand_over(&self) -> Handover {
        let app = self.app.borrow();
        let on = |index: u32| app.raw_pads.iter().find(|pad| pad.index == index).map(|pad| pad.id.clone());
        let cache = app.terrain.borrow();
        let t = crate::with_earth_for_now(&app.geoid, &cache.tiles, crate::air(&app.flight), |earth| sim::telemetry(&app.aircraft, earth, &app.flight.state));
        let value = |v: Result<Value, serde_json::Error>| v.unwrap_or_default();
        Handover {
            format: session::snapshot::FORMAT,
            address: self.address(),
            place: Place { lat: t.lat.to_degrees(), lon: t.lon.to_degrees(), heading: t.heading.to_degrees(), agl: if t.on_ground { 0.0 } else { t.height }, speed: t.tas },
            flight: value(serde_json::to_value(app.flight)),
            shape: (app.base.strips.len(), app.base.contacts.len()),
            combat: value(serde_json::to_value(&app.combat)),
            lesson: value(serde_json::to_value(crate::lesson::carried(&app))),
            tutorial: value(serde_json::to_value(app.tutorial)),
            menu: app.pause.is_some(),
            hands: Hands {
                lever: app.flight.lever,
                lever_on: on(app.flight.lever.of()),
                levers: app.pads.levers.iter().filter_map(|&(of, at)| Some((on(of)?, at))).collect(),
                gesture: app.flight.throttle_gesture,
                collective: app.flight.collective,
                rests: app.flight.rests,
            },
            exposure: Some(app.exposure.ev100),
            level: app.fidelity.as_ref().map(|f| f.state.level).map(|l| (l.scale, l.rung, l.rate, l.reach)),
        }
    }

    /// Whether the flight is one that can be handed over: nothing about it
    /// is being worked out.
    pub fn may_hand_over(&self) -> bool {
        let app = self.app.borrow();
        let places = app.placing.is_some() || app.tutorial.is_some_and(|run| run.place) || crate::lesson::places(&app);
        !places && app.setup.is_none() && app.flight.leveling.is_none() && !app.pause.as_ref().is_some_and(crate::pause::busy)
    }

    /// Whether the player can do without the flight for some seconds: a
    /// pause, or a quiet stretch with the ground far off.
    pub fn quiet(&self) -> bool {
        let app = self.app.borrow();
        let flight = &app.flight;
        if let Some(pause) = &app.pause {
            return crate::pause::at_root(pause);
        }
        if flight.paused || crate::lesson::stands(&app.lesson) || crate::tutorial::stands(&app) {
            return true;
        }
        if flight.state.crashed || flight.trigger || flight.state.omega.length() > TURNING {
            return false;
        }
        let cache = app.terrain.borrow();
        let t = crate::with_earth_for_now(&app.geoid, &cache.tiles, crate::air(flight), |earth| sim::telemetry(&app.aircraft, earth, &flight.state));
        match t.on_ground {
            true => t.ground_speed < ROLLING,
            false => t.height > LOW && t.height + t.vertical_speed * SOON > 0.0,
        }
    }

    /// Holds the flight, its sound too, or lets it go on.
    pub fn hold(&mut self, held: bool) {
        self.app.borrow_mut().replay_hold = held;
    }

    /// Whether the flight is held.
    pub fn held(&self) -> bool {
        self.app.borrow().replay_hold
    }

    /// Says `words` over the flight until told otherwise.
    pub fn say(&mut self, words: Option<&str>) {
        self.app.borrow_mut().start.note = words.map(|words| (words.to_string(), f64::INFINITY));
    }

    /// Starts with another program's flight, held. Whether it is that flight:
    /// else it is a plain one at its place, and why.
    pub fn take_up(options: Options, again: impl FnOnce() -> Result<Options, String>, handover: &Handover) -> Result<(Sim, Option<String>), String> {
        let whole = |options| {
            crate::resume::leave(Some(handover.flown()?));
            let sim = Sim::start(options, &handover.address)?;
            apply(&mut sim.app.borrow_mut(), handover, true)?;
            Ok::<_, String>(sim)
        };
        let (mut sim, why) = match whole(options) {
            Ok(sim) => (sim, None),
            Err(why) => {
                crate::resume::leave(None);
                (Sim::start(again()?, &handover.plain())?, Some(why))
            }
        };
        sim.hold(true);
        sim.pin_level(handover.level, true);
        Ok((sim, why))
    }

    /// The flight has come to where `handover` says.
    pub fn follow(&mut self, handover: &Handover) -> Result<(), String> {
        apply(&mut self.app.borrow_mut(), handover, false)
    }

    /// One frame while nothing is shown, drawn if `draw`: loads what the
    /// picture needs. Whether all of it is there.
    pub fn load(&mut self, draw: bool) -> bool {
        self.app.borrow_mut().replay_gave = Some(draw);
        self.fly();
        let mut app = self.app.borrow_mut();
        app.replay_gave = None;
        app.completed && !app.waited && app.lacks.iter().all(|part| part.is_empty())
    }

    /// Draws in a window from now on.
    pub fn show(&mut self, window: wgpu::SurfaceTarget<'static>) -> Result<(), String> {
        let mut app = self.app.borrow_mut();
        app.renderer.show_in(window)
    }

    /// Draws at the level that the program before had come to, in the time
    /// that the flight stands.
    pub fn settle(&mut self, handover: &Handover) {
        self.pin_level(handover.level, true);
    }

    /// Flies on: each lever is where it was for the program before, or the
    /// throttle runs to it.
    pub fn release(&mut self, handover: &Handover) {
        {
            let app = &mut *self.app.borrow_mut();
            let index = |id: &String| app.raw_pads.iter().find(|pad| pad.id == *id).map(|pad| pad.index);
            let hands = &handover.hands;
            app.flight = app.flight.taken_up();
            if let Some(of) = hands.lever_on.as_ref().and_then(index) {
                app.flight.lever = app.flight.lever.handed(of);
            }
            app.pads.levers = hands.levers.iter().filter_map(|(id, at)| Some((index(id)?, *at))).collect();
        }
        self.pin_level(handover.level, false);
        self.hold(false);
        if handover.menu {
            let app = &mut *self.app.borrow_mut();
            if app.pause.is_none() {
                crate::pause::back(app);
            }
        }
    }

    fn pin_level(&mut self, level: Option<(f32, usize, f64, usize)>, held: bool) {
        if let Some(fidelity) = self.app.borrow_mut().fidelity.as_mut() {
            fidelity.hold(platform::now(), level.map(|(scale, rung, rate, reach)| render::scale::Level { scale, rung, rate, reach }), held);
        }
    }
}
