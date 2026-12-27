//! The page in a browser: `platform`.

use wasm_bindgen::prelude::*;
pub use web_sys::Window;

/// What the picture is drawn on.
pub type Canvas = web_sys::HtmlCanvasElement;

/// What loading fails with: a message, as the page's start shows it.
pub type Error = JsValue;

pub fn error(e: impl ToString) -> Error {
    JsValue::from_str(&e.to_string())
}

/// Runs work that waits, on the page's thread.
pub fn spawn(work: impl std::future::Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(work);
}

/// What `make` makes of a file's bytes: a page starts once, and makes
/// it (native.rs keeps it for the starts of one program).
pub fn kept<T, E>(_: &str, _: &[u8], make: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    make()
}

/// The page keeps no list of files that it could not read (native.rs).
pub fn may_be_absent(_: &str) {}

/// Says to the telemetry that a file could not be prepared, with why.
pub fn unread(why: &str) {
    crate::beacon::say("error", why.to_owned());
}

/// Ends in a task after this one. The browser is sent what a task
/// asked of its GPU when the task ends, and runs what other tasks wait
/// for.
pub async fn later() {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback(&resolve);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

/// Ends `ms` after it is first waited for.
pub async fn sleep(ms: u32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms as i32);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

/// A line in the browser's console, and in the session's telemetry.
pub fn log(text: &str) {
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = console)]
        fn warn(text: &str);
    }
    warn(&format!("ezfs: {text}"));
    crate::beacon::say("warn", text.to_string());
}

/// Has the requests that wait for a connection made as soon as the
/// browser is online again (`connection::online`).
pub fn listen_online(window: &Window) {
    let online = Closure::<dyn Fn()>::new(super::connection::online);
    let _ = window.add_event_listener_with_callback("online", online.as_ref().unchecked_ref());
    online.forget();
}

/// Sets or, with None, removes an attribute of the page's `<body>`.
pub fn set_body(window: &Window, name: &str, value: Option<&str>) {
    if let Some(body) = window.document().and_then(|d| d.body()) {
        let _ = match value {
            Some(value) => body.set_attribute(name, value),
            None => body.remove_attribute(name),
        };
    }
}

/// An attribute of the page's `<body>`.
pub fn body(window: &Window, name: &str) -> Option<String> {
    window.document()?.body()?.get_attribute(name)
}

/// Adds or removes a class of the page's `<body>`.
pub fn set_body_class(window: &Window, class: &str, on: bool) {
    if let Some(body) = window.document().and_then(|d| d.body()) {
        let _ = body.class_list().toggle_with_force(class, on);
    }
}

/// Sets the text of the page's element of that id.
pub fn set_text(window: &Window, id: &str, text: &str) {
    if let Some(element) = window.document().and_then(|d| d.get_element_by_id(id)) {
        element.set_text_content(Some(text));
    }
}

/// The browser's clock, ms.
pub fn clock(window: &Window) -> f64 {
    window.performance().map_or(0.0, |performance| performance.now())
}

/// The browser's clock, ms, wherever the page's code is called from.
pub fn now() -> f64 {
    web_sys::window().map_or(0.0, |window| clock(&window))
}

/// `now`: the page has one thread.
pub fn shared_clock() -> impl Fn() -> f64 + Clone + Send + 'static {
    now
}

/// The time, POSIX ms, UTC.
pub fn utc_ms() -> f64 {
    js_sys::Date::now()
}

/// Notes a moment of the page's start on the browser's own timeline, as
/// `ezfs:<name>`, where its tools and the tools that time the page
/// read it (`performance.getEntriesByType('mark')`).
pub fn mark(window: &Window, name: &str) {
    if let Some(performance) = window.performance() {
        let _ = performance.mark(&format!("ezfs:{name}"));
    }
    crate::loading::marked(window, name);
}

/// Forgets the marks: a scene set in the page starts them again.
pub fn clear_marks(window: &Window) {
    if let Some(performance) = window.performance() {
        performance.clear_marks();
    }
}

thread_local! {
    /// The most canvas pixels to a CSS pixel (`cap_ratio`).
    static RATIO_CAP: std::cell::Cell<f64> = const { std::cell::Cell::new(f64::INFINITY) };
}

/// Holds the canvas to at most `cap` of its pixels to a CSS pixel,
/// whatever the screen's: a device with a memory budget keeps a canvas
/// of two to one where its screen has three, and the browser scales it
/// up (`render::memory`). The picture is drawn at no more than two to
/// one anyway (`render::scale`).
pub fn cap_ratio(cap: f64) {
    RATIO_CAP.with(|c| c.set(cap));
}

/// Canvas pixels to a CSS pixel: the device's, or less (`cap_ratio`).
pub fn pixel_ratio(window: &Window) -> f64 {
    window.device_pixel_ratio().min(RATIO_CAP.with(|c| c.get()))
}

/// The canvas's size in its pixels (`pixel_ratio`), no larger than the
/// textures that the page asks WebGPU for.
pub fn pixel_size(window: &Window, canvas: &Canvas) -> (u32, u32) {
    let ratio = pixel_ratio(window);
    let size = ((canvas.client_width() as f64 * ratio) as u32, (canvas.client_height() as f64 * ratio) as u32);
    render::fitted(size, wgpu::Limits::defaults().max_texture_dimension_2d)
}

/// Gives the canvas the size the picture is drawn at.
pub fn size_canvas(canvas: &Canvas, (width, height): (u32, u32)) {
    canvas.set_width(width);
    canvas.set_height(height);
}

/// The commit the build is of, as the page names it
/// (`<meta name="ezfs-commit">`); empty where the site has none.
pub fn commit() -> String {
    thread_local! {
        static COMMIT: std::cell::OnceCell<String> = const { std::cell::OnceCell::new() };
    }
    let meta = || web_sys::window()?.document()?.query_selector(r#"meta[name="ezfs-commit"]"#).ok()??.get_attribute("content");
    COMMIT.with(|commit| commit.get_or_init(|| meta().unwrap_or_default()).clone())
}

/// The About page (//about), from the pause menu's About row: the
/// site's own, in a tab of its own, so that the flight goes on in this one.
pub const ABOUT: &str = "/about/";

/// Follow a credit's source or licence when the pilot selects its row.
pub fn open_url(window: &Window, url: &str) -> Result<(), Error> {
    window.open_with_url_and_target(url, "_blank").map(|_| ())
}

/// Whether the page can close its window: one of its own, without tabs,
/// as the Deck bundle's Chrome and an installed page have. A browser
/// closes a window for the page in it only if the page opened it or no
/// other was in it before (`LocalDOMWindow::close` in Chromium). An
/// iPhone's never does; its page alone has `navigator.standalone`. A tab
/// is the browser's to close, and one whose page went full screen is
/// still a tab.
pub fn can_exit(window: &Window) -> bool {
    let get = |object: &wasm_bindgen::JsValue, name: &str| js_sys::Reflect::get(object, &name.into()).ok();
    let shown = |mode: &str| {
        let query = get(window, "matchMedia").and_then(|f| js_sys::Function::from(f).call1(window, &format!("(display-mode: {mode})").into()).ok());
        query.and_then(|list| get(&list, "matches")).and_then(|m| m.as_bool()).unwrap_or(false)
    };
    let own = shown("standalone") || (shown("fullscreen") && !crate::fullscreen::active(window));
    let first = window.history().and_then(|h| h.length()).is_ok_and(|n| n <= 1);
    let iphone = js_sys::Reflect::has(&window.navigator(), &"standalone".into()).unwrap_or(false);
    own && first && !iphone
}

/// Closes the page's window.
pub fn exit(window: &Window) {
    let _ = window.close();
}
