//! The engine's sound in the page: what the app tells web/sound.js, which
//! runs the `sound` crate's synthesiser in an AudioWorklet. The app sends
//! the aircraft's words when it changes and an instant's words every
//! frame (`sound::Inputs` and the volume); nothing here waits for audio,
//! and where there is none (`sound=off`, no AudioWorklet, no gesture yet)
//! the words go nowhere. README, "Sound".

use js_sys::{Float64Array, Function, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::Window;

pub struct Audio {
    window: Window,
    /// `sound=off` turns it off; `volume=` sets its level, 0 to 1 (more
    /// is louder still, up to the limiter).
    enabled: bool,
    volume: f64,
    /// Muted with the key (J), and while the flight is paused.
    muted: bool,
    /// The aircraft's words, and whether web/sound.js has been told them
    /// and its configuration: it may load after the app.
    aircraft: [f64; sound::AIRCRAFT_WORDS],
    told: bool,
    /// Its level outside and in the cockpit (`session::sound::Table::gains`).
    gains: [f64; 2],
    /// The other aircraft whose words were sent last, while it is near.
    near: Option<(sound::Inputs, f64)>,
    /// Whether the browser waits for a click or a key (web/sound.js, `refused`).
    refused: bool,
}

impl Audio {
    pub fn new(window: &Window, enabled: bool, volume: f64) -> Audio {
        Audio { window: window.clone(), enabled, volume, muted: false, aircraft: [0.0; sound::AIRCRAFT_WORDS], told: false, gains: [1.0; 2], near: None, refused: false }
    }

    /// The aircraft's sound, from its flight model and its file's
    /// `[sound]` table; an aircraft without one is silent.
    pub fn set_aircraft(&mut self, ac: &sim::Aircraft, flight_json: &str) {
        (self.aircraft, self.gains) = match session::sound::table(flight_json) {
            Ok(Some(table)) => (session::sound::aircraft(ac, &table).words(), table.gains()),
            _ => ([0.0; sound::AIRCRAFT_WORDS], [1.0; 2]),
        };
        self.told = false;
    }

    /// Mutes or unmutes; with `sound=off`, turns it on, which asks the
    /// browser for audio at this gesture.
    pub fn toggle_mute(&mut self) {
        if self.enabled {
            self.muted = !self.muted;
        } else {
            self.enabled = true;
            self.told = false;
        }
    }

    /// Whether the sound is on: the settings' `sound`.
    pub fn on(&self) -> bool {
        self.enabled && !self.muted
    }

    /// Whether the sound waits for a click: the browser allows none yet.
    pub fn refused(&self) -> bool {
        self.refused
    }

    /// Silences a page that has stopped, which sends no more words.
    pub fn stop(&mut self) {
        if self.told
            && let Ok(sound) = Reflect::get(&self.window, &JsValue::from_str("ezfsSound"))
        {
            call(&sound, "configure", &JsValue::FALSE);
            self.told = false;
        }
        self.enabled = false;
    }

    /// Sends an instant's words, with the recording's gain where the camera
    /// is, and those of another aircraft near it with how much of it is
    /// heard: once a frame.
    pub fn frame(&mut self, inputs: &sound::Inputs, other: Option<&(sound::Inputs, f64)>, gain: f64, paused: bool) {
        self.refused = false;
        if !self.enabled {
            return;
        }
        let Some(sound) = Reflect::get(&self.window, &JsValue::from_str("ezfsSound")).ok().filter(|s| s.is_object()) else {
            return;
        };
        if !self.told {
            call(&sound, "configure", &JsValue::TRUE);
            call(&sound, "aircraft", &Float64Array::from(&self.aircraft[..]).into());
            self.told = true;
        }
        // What has passed is faded out with the words it had.
        if let Some((near, level)) = other.copied().or(self.near.map(|(near, _)| (near, 0.0))) {
            call(&sound, "other", &Float64Array::from(&near.words(level)[..]).into());
        }
        self.near = other.copied();
        let gain = gain * self.gains[inputs.inside as usize];
        let volume = if self.muted || paused { 0.0 } else { self.volume * gain };
        call(&sound, "inputs", &Float64Array::from(&inputs.at_gain(gain).words(volume)[..]).into());
        self.refused = call(&sound, "refused", &JsValue::UNDEFINED).is_some_and(|refused| refused.is_truthy());
    }
}

fn call(on: &JsValue, method: &str, argument: &JsValue) -> Option<JsValue> {
    let f = Reflect::get(on, &JsValue::from_str(method)).ok()?.dyn_into::<Function>().ok()?;
    f.call1(on, argument).ok()
}
