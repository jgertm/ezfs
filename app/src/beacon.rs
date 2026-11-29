//! The page's side of telemetry: with `telemetry` in its address the
//! page tells the server it was loaded from what it runs on, once, and
//! how it runs, about every second (`telemetry::Record` is the record
//! and its file; README, "Telemetry"). Each record is posted to the
//! page's own origin, `/telemetry`, with `navigator.sendBeacon`, which
//! sends it whatever the page does next; nothing else is sent, and
//! nothing at all without the setting.

use std::cell::RefCell;

use telemetry::{Adapter, Body, End, Now, Record, Second, Start, Tally};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::Window;

use crate::App;

/// Where the records go, on the page's own origin.
const ENDPOINT: &str = "/telemetry";

/// How often a second's record is sent, ms.
const EVERY: f64 = 1000.0;

/// A session of telemetry: the page's run, and what it has counted
/// since the last record.
pub struct Sender {
    pub session: String,
    /// When the page began, UTC POSIX ms, and on the page's clock.
    started: f64,
    origin: f64,
    n: u64,
    pub tally: Tally,
    /// When the last record was sent, on the page's clock.
    last: f64,
    /// What the page last showed in its status line.
    status: String,
    /// The counts of the last frame drawn.
    pub drawn: (u64, u32, u64),
    /// Where the camera was in the last frame: degrees, and m above the
    /// ellipsoid.
    pub camera: [f64; 3],
}

thread_local! {
    /// What went wrong since the last record: (level, text).
    static SAID: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    /// The session and the next record's number, for a record sent as
    /// the page stops (`ended`).
    static SESSION: RefCell<Option<(String, f64, f64, u64)>> = const { RefCell::new(None) };
}

/// Notes something that went wrong, for the next record.
pub fn say(level: &str, text: String) {
    SAID.with(|said| said.borrow_mut().push((level.into(), text)));
}

fn take_said() -> Vec<(String, String)> {
    SAID.with(|said| std::mem::take(&mut *said.borrow_mut()))
}

/// Posts a record to the page's origin. A record that is not sent
/// (the browser refuses a beacon over its limit, 64 kB) is noted for
/// the next.
fn post(window: &Window, record: &Record) {
    let Ok(json) = serde_json::to_string(record) else { return };
    let sent = window.navigator().send_beacon_with_opt_str(ENDPOINT, Some(&json)).unwrap_or(false);
    if !sent {
        say("error", format!("telemetry: record {} of {} bytes was not sent", record.n, json.len()));
    }
}

/// Has every script error and every promise rejected with nobody to
/// catch it noted, and a panic of the page's code sent at once as the
/// session's end, since nothing is sent after it: an uncaptured WebGPU
/// error and a lost device are panics (`render::gpu`). The browser's
/// own console lines (Firefox's WebGPU warnings among them) are not
/// the page's to read.
pub fn listen(window: &Window) {
    let error = Closure::<dyn Fn(web_sys::Event)>::new(|event: web_sys::Event| {
        let text = |name: &str| js_sys::Reflect::get(&event, &JsValue::from_str(name)).ok().and_then(|v| v.as_string()).unwrap_or_default();
        say("error", format!("{} ({}:{})", text("message"), text("filename"), js_sys::Reflect::get(&event, &"lineno".into()).ok().and_then(|v| v.as_f64()).unwrap_or(0.0)));
    });
    let rejected = Closure::<dyn Fn(web_sys::Event)>::new(|event: web_sys::Event| {
        let reason = js_sys::Reflect::get(&event, &JsValue::from_str("reason")).unwrap_or(JsValue::UNDEFINED);
        let text = reason.as_string().or_else(|| js_sys::Reflect::get(&reason, &"message".into()).ok().and_then(|m| m.as_string())).unwrap_or_else(|| format!("{reason:?}"));
        say("error", format!("unhandled rejection: {text}"));
    });
    let _ = window.add_event_listener_with_callback("error", error.as_ref().unchecked_ref());
    let _ = window.add_event_listener_with_callback("unhandledrejection", rejected.as_ref().unchecked_ref());
    error.forget();
    rejected.forget();
    std::panic::set_hook(Box::new(|info| {
        console_error_panic_hook::hook(info);
        ended(info.to_string());
    }));
}

/// Sends the session's last record, with what stopped the page.
fn ended(text: String) {
    let Some((session, started, origin, n)) = SESSION.with(|s| s.borrow().clone()) else { return };
    let Some(window) = web_sys::window() else { return };
    let mut said = take_said();
    said.push(("panic".into(), text));
    let record = Record {
        format: telemetry::FORMAT,
        session,
        started,
        n,
        time: crate::clock(&window) - origin,
        body: Body::End(End { messages: telemetry::messages(&said) }),
    };
    post(&window, &record);
}

/// A string member of a JavaScript object, or "".
fn text(object: &JsValue, name: &str) -> String {
    js_sys::Reflect::get(object, &JsValue::from_str(name)).ok().and_then(|v| v.as_string()).unwrap_or_default()
}

/// The adapter WebGPU gives the page, asked for as the renderer asks
/// for it (`powerPreference: "high-performance"`), as it describes
/// itself: its names, its features and the limits in
/// `telemetry::LIMITS`. None where the browser has no WebGPU or says
/// nothing of it.
async fn adapter(window: &Window) -> Option<Adapter> {
    let gpu = js_sys::Reflect::get(&window.navigator(), &"gpu".into()).ok().filter(|g| !g.is_undefined())?;
    let request: js_sys::Function = js_sys::Reflect::get(&gpu, &"requestAdapter".into()).ok()?.dyn_into().ok()?;
    let options = js_sys::Object::new();
    js_sys::Reflect::set(&options, &"powerPreference".into(), &"high-performance".into()).ok()?;
    let promise: js_sys::Promise = request.call1(&gpu, &options).ok()?.dyn_into().ok()?;
    let adapter = wasm_bindgen_futures::JsFuture::from(promise).await.ok().filter(|a| !a.is_null())?;
    let info = js_sys::Reflect::get(&adapter, &"info".into()).ok().unwrap_or(JsValue::UNDEFINED);
    let limits = js_sys::Reflect::get(&adapter, &"limits".into()).ok().unwrap_or(JsValue::UNDEFINED);
    let features = js_sys::Reflect::get(&adapter, &"features".into()).ok().unwrap_or(JsValue::UNDEFINED);
    let mut features: Vec<String> = js_sys::Array::from(&features).iter().filter_map(|f| f.as_string()).collect();
    features.sort();
    Some(Adapter {
        vendor: text(&info, "vendor"),
        architecture: text(&info, "architecture"),
        device: text(&info, "device"),
        description: text(&info, "description"),
        features,
        limits: telemetry::LIMITS
            .iter()
            .filter_map(|name| Some((name.to_string(), js_sys::Reflect::get(&limits, &JsValue::from_str(name)).ok()?.as_f64()?)))
            .collect(),
    })
}

/// Starts a session: sends what the page runs on, and the sender that
/// sends the rest. `build` is the page's build as `perf::Build`.
pub async fn start(window: &Window, build: &str, canvas: (u32, u32), timestamp_query: bool) -> Sender {
    let started = js_sys::Date::now();
    let origin = crate::clock(window);
    let start = Start {
        user_agent: window.navigator().user_agent().unwrap_or_default(),
        adapter: adapter(window).await,
        timestamp_query,
        canvas: [canvas.0, canvas.1],
        window: [
            window.inner_width().ok().and_then(|w| w.as_f64()).unwrap_or(0.0) as u32,
            window.inner_height().ok().and_then(|h| h.as_f64()).unwrap_or(0.0) as u32,
        ],
        device_pixel_ratio: window.device_pixel_ratio(),
        build: serde_json::from_str(build).unwrap_or(serde_json::Value::Null),
        settings: window.location().search().unwrap_or_default(),
    };
    let mut record = Record { format: telemetry::FORMAT, session: String::new(), started, n: 0, time: 0.0, body: Body::Start(start) };
    record.session = telemetry::session_id(&serde_json::to_string(&record).unwrap_or_default());
    post(window, &record);
    SESSION.with(|s| *s.borrow_mut() = Some((record.session.clone(), started, origin, 1)));
    Sender {
        session: record.session,
        started,
        origin,
        n: 1,
        tally: Tally::default(),
        last: origin,
        status: String::new(),
        drawn: (0, 0, 0),
        camera: [0.0; 3],
    }
}

/// Sends a second's record if one is due at `now`, the page's clock.
pub fn tick(app: &mut App, now: f64) {
    let Some(sender) = app.telemetry.as_ref() else { return };
    if now - sender.last < EVERY {
        return;
    }
    // What the page shows in its status line, when it changes: the
    // errors it reports there itself.
    let status = crate::element(&app.window, "status").and_then(|e| e.text_content()).unwrap_or_default();
    let (loaded, waited, failed) = {
        let cache = app.terrain.borrow();
        (cache.tiles.loaded().count(), cache.waited_for(), cache.failed())
    };
    let landmarks = app.landmarks.borrow().waited_for();
    let times = app.renderer.times_passes();
    let window = app.window.clone();
    let Some(sender) = app.telemetry.as_mut() else { return };
    if status != sender.status {
        if !status.is_empty() {
            say("status", status.clone());
        }
        sender.status = status;
    }
    let (triangles, draws, bytes) = sender.drawn;
    let second: Second = telemetry::second(
        &sender.tally,
        Now {
            seconds: (now - sender.last) / 1000.0,
            timestamp_query: times,
            triangles,
            draws,
            bytes,
            tiles_loaded: loaded as u32,
            tiles_waited_for: waited as u32,
            landmarks_waited_for: landmarks as u32,
            tiles_failed: failed as u32,
            camera: sender.camera,
            fetches: crate::gate::take(),
            scale: app.renderer.scale() as f64,
            said: take_said(),
        },
    );
    let record = Record {
        format: telemetry::FORMAT,
        session: sender.session.clone(),
        started: sender.started,
        n: sender.n,
        time: now - sender.origin,
        body: Body::Second(second),
    };
    post(&window, &record);
    sender.n += 1;
    sender.last = now;
    sender.tally = Tally::default();
    SESSION.with(|s| {
        if let Some(session) = s.borrow_mut().as_mut() {
            session.3 = sender.n;
        }
    });
}
