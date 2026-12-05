//! The page's side of telemetry: with `telemetry` in its address the
//! page tells the server it was loaded from what it runs on, once, and
//! how it runs, about every second (`telemetry::Record` is the record
//! and its file; README, "Telemetry"). Each record is posted to the
//! page's own origin, `/telemetry`, with `navigator.sendBeacon`, which
//! sends it whatever the page does next; nothing else is sent, and
//! nothing at all without the setting.
//!
//! The session begins as soon as the page's code runs (`boot`), before
//! anything that could hang, and each stage of the start is sent as it
//! begins and ends (`began`, `ended`, `failed`): a start that never
//! finishes says where it stopped.

use std::cell::RefCell;

use std::collections::HashMap;

use telemetry::{Adapter, Body, Boot, End, Now, Phase, Record, Second, Stage, Start, Tally};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::Window;

use crate::App;

/// Where the records go, on the page's own origin.
const ENDPOINT: &str = "/telemetry";

/// How often a second's record is sent, ms.
pub const EVERY: f64 = 1000.0;

/// A session of telemetry: the page's run, and what it has counted
/// since the last record.
pub struct Sender {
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
    /// Whether the first frame has been drawn.
    pub first_frame: bool,
    /// Where the exposure stands, with the readings counted since the
    /// last record, and the meter's failures counted when that was sent.
    exposure: telemetry::Exposure,
    failures_sent: u32,
    failures_total: u32,
    /// Targets summed up and not yet sent (`?inspect`).
    inspected: std::collections::VecDeque<telemetry::Inspected>,
    /// How often a record is sent, ms: `EVERY`, or less for a quick
    /// survey (`start::Start::survey`).
    pub every: f64,
}

thread_local! {
    /// What went wrong since the last record: (level, text).
    static SAID: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    /// The session: its name, when the page began (UTC POSIX ms, and on
    /// the page's clock) and the next record's number. None without
    /// telemetry.
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    /// When each stage begun and not yet ended began, on the page's clock.
    static BEGUN: RefCell<HashMap<String, f64>> = RefCell::new(HashMap::new());
    /// The watchdog's worker, and when it was last told the page lives.
    static WATCHDOG: RefCell<Option<JsValue>> = const { RefCell::new(None) };
    /// The frame last drawn, and when, on the page's clock.
    static LAST_FRAME: std::cell::Cell<(u64, f64)> = const { std::cell::Cell::new((0, 0.0)) };
    /// Whether the browser refused the last record posted.
    static REFUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Clone)]
struct Session {
    name: String,
    started: f64,
    origin: f64,
    n: u64,
}

/// Whether a session is under way: whether the page sends telemetry.
pub fn on() -> bool {
    SESSION.with(|s| s.borrow().is_some())
}

/// Sends the session's next record, if there is a session, stamped now.
fn send(body: Body) -> Option<Record> {
    let window = web_sys::window()?;
    send_at(body, crate::clock(&window))
}

/// Sends the session's next record, if there is a session, stamped at
/// `at` on the page's clock: a second's record at the end of the time
/// it covers, read once for both, so that its length is the time since
/// the record before however long the page takes to make it.
fn send_at(body: Body, at: f64) -> Option<Record> {
    let window = web_sys::window()?;
    let record = SESSION.with(|s| {
        let mut s = s.borrow_mut();
        let session = s.as_mut()?;
        let record = Record { format: telemetry::FORMAT, session: session.name.clone(), started: session.started, n: session.n, time: at - session.origin, body };
        session.n += 1;
        Some(record)
    })?;
    post(&window, &record);
    Some(record)
}

/// Starts the watchdog (web/watchdog.js), once, with the session: a
/// worker the page's own thread tells it is alive every half second,
/// from a timer of its own, with what it is doing (the innermost stage
/// of the start open, or the frame it last drew, and when). A page
/// whose thread stops (blocked on the browser's GPU process, an
/// iPhone's Safari, 2026-12-05) cannot say so itself; the watchdog says
/// so for it, to telemetry and, if the page can still show it, on
/// screen. A start waiting on the GPU (its pipelines, for seconds)
/// leaves the thread free, and beats.
fn watch() {
    if WATCHDOG.with(|w| w.borrow().is_some()) {
        return;
    }
    let Some(window) = web_sys::window() else { return };
    let Some(worker) = start_watchdog(&window) else { return };
    WATCHDOG.with(|w| *w.borrow_mut() = Some(worker));
    let beat = Closure::<dyn Fn()>::new(beat);
    let _ = window.set_interval_with_callback_and_timeout_and_arguments_0(beat.as_ref().unchecked_ref(), 500);
    beat.forget();
}

/// Tells the watchdog the page's thread is alive, and what it is doing.
fn beat() {
    let Some(window) = web_sys::window() else { return };
    let at = crate::clock(&window);
    let Some((session, started, n, origin)) = SESSION.with(|s| s.borrow().as_ref().map(|s| (s.name.clone(), s.started, s.n, s.origin))) else { return };
    let open = BEGUN.with(|b| b.borrow().iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|(name, _)| name.clone()));
    let (frame, when) = LAST_FRAME.with(|l| l.get());
    let frames = if frame == 0 { "no frame yet".to_string() } else { format!("frame {frame} {:.1} s ago", (at - when) / 1000.0) };
    let doing = match open {
        Some(stage) => format!("{stage}; {frames}"),
        None => frames,
    };
    let message = serde_json::json!({"session": session, "started": started, "n": n, "time": at - origin, "doing": doing});
    WATCHDOG.with(|w| {
        let w = w.borrow();
        let Some(worker) = w.as_ref() else { return };
        let post = js_sys::Reflect::get(worker, &"postMessage".into()).ok().and_then(|f| f.dyn_into::<js_sys::Function>().ok());
        if let (Some(post), Ok(message)) = (post, js_sys::JSON::parse(&message.to_string())) {
            let _ = post.call1(worker, &message);
        }
    });
}

/// The watchdog's worker, with what it says shown in the status line.
fn start_watchdog(window: &Window) -> Option<JsValue> {
    let constructor = js_sys::Reflect::get(window, &"Worker".into()).ok()?.dyn_into::<js_sys::Function>().ok()?;
    let worker = js_sys::Reflect::construct(&constructor, &js_sys::Array::of1(&"/web/watchdog.js".into())).ok()?;
    let heard = Closure::<dyn Fn(JsValue)>::new(|event: JsValue| {
        let data = js_sys::Reflect::get(&event, &"data".into()).unwrap_or(JsValue::UNDEFINED);
        let hung = js_sys::Reflect::get(&data, &"hung".into()).ok().and_then(|v| v.as_bool()).unwrap_or(false);
        let text = if hung {
            let seconds = js_sys::Reflect::get(&data, &"seconds".into()).ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
            let doing = js_sys::Reflect::get(&data, &"doing".into()).ok().and_then(|v| v.as_string()).unwrap_or_default();
            format!("the page stopped for {seconds:.0} s, at {doing}")
        } else {
            String::new()
        };
        if let Some(status) = web_sys::window().and_then(|w| crate::element(&w, "status")) {
            status.set_text_content(Some(&text));
        }
    });
    let _ = js_sys::Reflect::set(&worker, &"onmessage".into(), heard.as_ref());
    heard.forget();
    Some(worker)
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
    REFUSED.with(|r| r.set(!sent));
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
}

/// Sends the session's last record, with what stopped the page.
pub fn stopped(text: String) {
    let mut said = take_said();
    said.push(("panic".into(), text));
    send(Body::End(End { messages: telemetry::messages(&said) }));
}

/// Sends why the renderer stopped drawing (`recover`), at once, as the
/// session's end: a new start, if there is one, is a session of its own.
pub fn lost(text: &str) {
    let mut said = take_said();
    // And what the start was at, if it had not finished.
    let open: Vec<String> = BEGUN.with(|b| b.borrow().keys().cloned().collect());
    let text = if open.is_empty() { text.to_string() } else { format!("{text}; during: {}", open.join(", ")) };
    said.push(("lost".into(), text));
    send(Body::End(End { messages: telemetry::messages(&said) }));
}

/// Says the page was hidden or left (`resume::listen`): a session whose
/// records stop after this was closed, put away or reloaded, not lost.
pub fn left(why: &str) {
    if on() {
        send(Body::Stage(Stage { name: "left".into(), phase: Phase::Began, detail: why.into(), ..Stage::default() }));
    }
}

/// Begins the session, as soon as the page's code runs: what it knows
/// then, and the adapter asked for on the side, as `adapter info`.
pub fn boot(window: &Window, build: &str, canvas: (u32, u32)) {
    let boot = Boot {
        user_agent: window.navigator().user_agent().unwrap_or_default(),
        secure_context: window.is_secure_context(),
        webgpu: js_sys::Reflect::get(&window.navigator(), &"gpu".into()).is_ok_and(|g| !g.is_undefined()),
        window: [
            window.inner_width().ok().and_then(|w| w.as_f64()).unwrap_or(0.0) as u32,
            window.inner_height().ok().and_then(|h| h.as_f64()).unwrap_or(0.0) as u32,
        ],
        canvas: [canvas.0, canvas.1],
        device_pixel_ratio: window.device_pixel_ratio(),
        build: serde_json::from_str(build).unwrap_or(serde_json::Value::Null),
        settings: window.location().search().unwrap_or_default(),
    };
    let started = js_sys::Date::now();
    let mut record = Record { format: telemetry::FORMAT, session: String::new(), started, n: 0, time: 0.0, body: Body::Boot(boot) };
    record.session = telemetry::session_id(&serde_json::to_string(&record).unwrap_or_default());
    post(window, &record);
    SESSION.with(|s| *s.borrow_mut() = Some(Session { name: record.session, started, origin: crate::clock(window), n: 1 }));
    let window = window.clone();
    wasm_bindgen_futures::spawn_local(async move {
        began("adapter info", "navigator.gpu.requestAdapter, high-performance");
        let found = adapter(&window).await;
        ended_with("adapter info", if found.is_some() { "" } else { "the browser gives no adapter, or says nothing of it" }, found);
    });
}

/// A stage of the start begins.
pub fn began(name: &str, detail: &str) {
    if !on() {
        return;
    }
    if let Some(window) = web_sys::window() {
        BEGUN.with(|b| b.borrow_mut().insert(name.into(), crate::clock(&window)));
    }
    watch();
    send(Body::Stage(Stage { name: name.into(), phase: Phase::Began, detail: detail.into(), ..Stage::default() }));
}

/// A stage begins of which nothing is sent yet: its time is kept, for
/// `ended` to say how long it took.
pub fn began_quietly(name: &str) {
    if !on() {
        return;
    }
    if let Some(window) = web_sys::window() {
        BEGUN.with(|b| b.borrow_mut().insert(name.into(), crate::clock(&window)));
    }
}

/// A stage ends that began quietly: sent only if it took `least` ms or
/// has something to say.
pub fn ended_if_slow(name: &str, detail: &str, least: f64) {
    if !on() {
        return;
    }
    let ms = took(name);
    if ms.is_some_and(|ms| ms >= least) || !detail.is_empty() {
        send(Body::Stage(Stage { name: name.into(), phase: Phase::Ended, ms, detail: detail.into(), adapter: None }));
    }
}

/// How long a stage took, if it was begun.
fn took(name: &str) -> Option<f64> {
    let window = web_sys::window()?;
    let at = BEGUN.with(|b| b.borrow_mut().remove(name))?;
    Some(((crate::clock(&window) - at) * 10.0).round() / 10.0)
}

/// A stage of the start ends.
pub fn ended(name: &str, detail: &str) {
    ended_with(name, detail, None);
}

fn ended_with(name: &str, detail: &str, adapter: Option<Adapter>) {
    if !on() {
        return;
    }
    send(Body::Stage(Stage { name: name.into(), phase: Phase::Ended, ms: took(name), detail: detail.into(), adapter }));
}

/// A stage of the start fails: the innermost begun, or `name` if none
/// is, with why.
pub fn failed(name: &str, why: &str) {
    if !on() {
        return;
    }
    let innermost = BEGUN.with(|b| b.borrow().iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|(name, _)| name.clone()));
    let name = innermost.unwrap_or_else(|| name.into());
    send(Body::Stage(Stage { name: name.clone(), phase: Phase::Failed, ms: took(&name), detail: why.into(), adapter: None }));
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

/// Sends what the page runs on once the renderer is up, and makes the
/// sender that sends the rest. `build` is the page's build as
/// `perf::Build`.
pub async fn start(window: &Window, build: &str, canvas: (u32, u32), timestamp_query: bool) -> Sender {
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
    // The first second's record covers the time since this one, read
    // once for both.
    let now = crate::clock(window);
    send_at(Body::Start(start), now);
    Sender {
        tally: Tally::default(),
        last: now,
        status: String::new(),
        drawn: (0, 0, 0),
        camera: [0.0; 3],
        first_frame: false,
        every: EVERY,
        exposure: telemetry::Exposure::default(),
        failures_sent: 0,
        failures_total: 0,
        inspected: Default::default(),
    }
}

/// Sends a second's record if one is due at `now`, the page's clock.
///
/// A second is timed on the clock its record is stamped with, not by
/// the frame's time `_frame` (when the frame began, which a frame run
/// late is behind by as much): a record covers exactly the time since
/// the last.
pub fn tick(app: &mut App, _frame: f64) {
    let Some(sender) = app.telemetry.as_ref() else { return };
    LAST_FRAME.with(|l| l.set((app.renderer.frame(), crate::clock(&app.window))));
    if crate::clock(&app.window) - sender.last >= sender.every {
        send_second(app);
    }
}

/// Has `window.ezfsTelemetry()` send a second's record at once,
/// covering the time since the last, and give it back with the frames
/// the panel's rate has counted since the page began
/// (`{"record": .., "counted": ..}`). Called in the same task as the
/// panel is read, nothing is drawn between: a test holds the record to
/// what the panel shows then, and the records' frames to the page's own
/// running count, whatever the frame rate does. Only with telemetry.
pub fn expose(app: &crate::Shared) {
    let send = Closure::<dyn FnMut() -> JsValue>::new({
        let app = app.clone();
        move || {
            let app = &mut *app.borrow_mut();
            let record = send_second(app);
            let answer = serde_json::json!({"record": record, "counted": app.counted});
            JsValue::from_str(&answer.to_string())
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = js_sys::Reflect::set(&window, &JsValue::from_str("ezfsTelemetry"), send.as_ref());
    }
    send.forget();
}

/// Sends a survey step's record: the GPU times of the frames that step
/// drew (`tally`, labelled with it), over the `seconds` it was timed.
/// One record a step, whatever wall-clock seconds its frames fell in: a
/// second labelled only when all its frames were one step's could miss a
/// short step altogether (`//app:survey_test` failed so, 2026-11-30).
pub fn send_step(app: &mut App, tally: &Tally, seconds: f64) -> Option<Record> {
    app.telemetry.as_ref()?;
    let now = crate::clock(&app.window);
    let (loaded, waited, failed) = {
        let cache = app.terrain.borrow();
        (cache.tiles.loaded().count(), cache.waited_for(), cache.failed())
    };
    let landmarks = app.landmarks.borrow().waited_for();
    let times = app.renderer.times_passes();
    let scale = app.renderer.scale() as f64;
    let sender = app.telemetry.as_ref()?;
    let (triangles, draws, bytes) = sender.drawn;
    let second: Second = telemetry::second(
        tally,
        Now {
            seconds,
            timestamp_query: times,
            triangles,
            draws,
            bytes,
            tiles_loaded: loaded as u32,
            tiles_waited_for: waited as u32,
            landmarks_waited_for: landmarks as u32,
            tiles_failed: failed as u32,
            camera: sender.camera,
            stick: app.flight.state.stick.to_array(),
            fetches: Default::default(),
            scale,
            fidelity: app.fidelity.as_ref().map(crate::fidelity::Fidelity::telemetry),
            said: Default::default(),
        },
    );
    send_at(Body::Second(second), now)
}

fn failures_now(sender: &Sender) -> u32 {
    sender.failures_total.saturating_sub(sender.failures_sent)
}

impl Sender {
    /// Notes where the exposure stands after a frame, and the meter's
    /// reading if one came.
    pub fn exposure(&mut self, exposure: render::metering::Exposure, held: bool, reading: Option<render::Metered>, failures: u32) {
        let e = &mut self.exposure;
        e.ev100 = exposure.ev100 as f64;
        e.factor = render::exposure(exposure.ev100) as f64;
        e.metered = exposure.metered;
        e.settled = exposure.settled;
        e.held = held;
        if let Some(r) = reading {
            e.readings += 1;
            e.reading = Some([r.picture, r.incident, r.highlight, r.lights, r.ev100 as f64, render::metering::target(r) as f64]);
        }
        self.failures_total = failures;
    }

    /// Queues targets summed up, to be sent a few to a record.
    pub fn inspected(&mut self, summaries: Vec<render::inspect::Summary>) {
        let finite = |v: f64| v.is_finite().then_some(v);
        self.inspected.extend(summaries.into_iter().map(|s| telemetry::Inspected {
            label: s.label,
            format: s.format,
            size: s.size,
            frame: s.frame,
            exposure: s.exposure as f64,
            failed: s.failed,
            channels: s
                .channels
                .into_iter()
                .map(|c| telemetry::InspectedChannel {
                    min: c.min.map(f64::from).and_then(finite),
                    max: c.max.map(f64::from).and_then(finite),
                    mean: c.mean.and_then(finite),
                    nan: c.nan,
                    inf: c.inf,
                    zero: c.zero,
                    thumbnail: c.thumbnail.into_iter().map(|v| v.filter(|v| v.is_finite()).map(round4)).collect(),
                })
                .collect(),
        }));
    }
}

/// A float to four significant digits: the thumbnails' JSON kept short.
fn round4(v: f32) -> f32 {
    if v == 0.0 {
        return 0.0;
    }
    let scale = 10f64.powi(3 - v.abs().log10().floor() as i32);
    ((v as f64 * scale).round() / scale) as f32
}

/// Sends a second's record, covering the time since the last.
fn send_second(app: &mut App) -> Option<Record> {
    app.telemetry.as_ref()?;
    let now = crate::clock(&app.window);
    // What the page shows in its status line, when it changes: the
    // errors it reports there itself.
    let status = crate::element(&app.window, "status").and_then(|e| e.text_content()).unwrap_or_default();
    let (loaded, waited, failed) = {
        let cache = app.terrain.borrow();
        (cache.tiles.loaded().count(), cache.waited_for(), cache.failed())
    };
    let landmarks = app.landmarks.borrow().waited_for();
    let times = app.renderer.times_passes();
    let fidelity = app.fidelity.as_ref().map(crate::fidelity::Fidelity::telemetry);
    let sender = app.telemetry.as_mut()?;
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
            stick: app.flight.state.stick.to_array(),
            fetches: crate::gate::take(),
            scale: app.renderer.scale() as f64,
            fidelity,
            said: take_said(),
        },
    );
    let mut second = second;
    sender.exposure.failed = failures_now(sender);
    sender.failures_sent += sender.exposure.failed;
    second.exposure = Some(std::mem::take(&mut sender.exposure));
    // Each target a few kB: four to a record.
    second.inspected = (0..4).map_while(|_| sender.inspected.pop_front()).collect();
    sender.exposure = telemetry::Exposure { reading: second.exposure.as_ref().and_then(|e| e.reading), ..Default::default() };
    sender.last = now;
    sender.tally = Tally::default();
    let record = send_at(Body::Second(second), now);
    // Targets in a record the browser refused (a beacon over its quota
    // of bytes in flight) go again in the next.
    if REFUSED.with(|r| r.get())
        && let Some(Record { body: Body::Second(s), .. }) = &record
        && let Some(sender) = app.telemetry.as_mut()
    {
        for t in s.inspected.iter().rev() {
            sender.inspected.push_front(t.clone());
        }
    }
    record
}
