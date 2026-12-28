//! Data files the app needs at startup. Shaders are compiled in; what
//! the build makes (the aircraft's flight model and its shape among
//! them) is fetched.

use serde::Deserialize;
use crate::platform::Error;
#[cfg(target_arch = "wasm32")]
use crate::platform::connection::{Failed, QUIET, ask};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

/// The list of aircraft, which the build writes from the aircraft it
/// has (tools/aircraft/manifest.py, `//assets/aircraft:aircraft`).
pub const MANIFEST: &str = "assets/aircraft/aircraft.json";
pub const ATMOSPHERE: &str = "assets/sky/atmosphere.json";
pub const STARS: &str = "assets/sky/stars.bin";
/// The clouds' noise textures, `clouds::tables`, packed for the wire
/// (`packed`, `load_packed`).
pub const CLOUD_NOISE: &str = "assets/clouds/noise.bin.fspk";
/// The waves' tiles, `render::waves::tiles`, packed likewise.
pub const WAVE_TILES: &str = "assets/waves/tiles.bin.fspk";
/// The geoid model's tiles, `terrain::GeoidTile::name` each (`sea`).
pub const GEOID_TILES: &str = "assets/geoid/tiles/";
pub const TERRAIN_INDEX: &str = "assets/terrain/terrain.json";
/// The runways of the airport flights start at: `session::airport`.
pub const AIRPORT: &str = "assets/airports/kpao.runways.json";
/// Those of the airport the tutorial lands at: San Carlos.
#[cfg(not(stage))]
pub const LANDS: &str = "assets/airports/ksql.runways.json";
/// The index of every airport flights can start at: `session::index`.
/// Fetched only when an airport is asked for.
pub const AIRPORTS: &str = "assets/airports/airports.json";

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// What to do when the page finds itself of a build the server no
    /// longer serves: reload, with whatever the page wants kept across.
    static ON_STALE: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
}

/// Has `reload` called, instead of a plain reload, when the page finds
/// that its build has gone: see `fetch`.
#[cfg(target_arch = "wasm32")]
pub fn on_stale(reload: impl Fn() + 'static) {
    ON_STALE.with(|on| *on.borrow_mut() = Some(Box::new(reload)));
}

/// The build this page is, as stamped into it (web/stamp.py).
#[cfg(target_arch = "wasm32")]
pub fn page_build(window: &web_sys::Window) -> Option<String> {
    let meta = window.document()?.query_selector(r#"meta[name="ezfs-build"]"#).ok()??;
    meta.get_attribute("content").filter(|b| !b.is_empty())
}

/// Whether an address names the file's own digest (`?v=`): a terrain
/// tile, a page of an index, a mesh. Such a file is the same bytes in
/// every build that has it, and the browser keeps it for good with the
/// headers it first came with (the server answers it `immutable`).
#[cfg(target_arch = "wasm32")]
fn versioned(path: &str) -> bool {
    path.split_once('?').is_some_and(|(_, query)| query.split('&').any(|pair| pair.starts_with("v=")))
}

/// The address of one of the start's files by its label, as the build
/// wrote it into the page (`<meta name="ezfs-labels">`, web/stamp.py):
/// `path?v=<label>`, or `path` where the page names none. A file asked
/// for after the start goes by it, so that a site rebuilt meanwhile
/// does not reload the page for it (`fetch`).
pub fn labelled(path: &str) -> String {
    match labels().and_then(|labels| labels[path].as_str().map(String::from)) {
        Some(label) => format!("{path}?v={label}"),
        None => path.to_string(),
    }
}

/// The labels the build wrote into the page.
#[cfg(target_arch = "wasm32")]
fn labels() -> Option<serde_json::Value> {
    let meta = web_sys::window()?.document()?.query_selector(r#"meta[name="ezfs-labels"]"#).ok()??;
    serde_json::from_str(&meta.get_attribute("content")?).ok()
}

/// The program has no page: it reads the labels from the page of its
/// site, so that it asks for a file as the page does.
#[cfg(not(target_arch = "wasm32"))]
fn labels() -> Option<serde_json::Value> {
    let page = String::from_utf8(crate::platform::read_optional("web/index.html")?).ok()?;
    let (_, rest) = page.split_once(r#"<meta name="ezfs-labels" content='"#)?;
    serde_json::from_str(rest.split_once('\'')?.0).ok()
}

/// Where the files asked for by their digest come from, as the page
/// names it (`<meta name="ezfs-data">`): none on a page served
/// with its data, as `//server` serves it; on the public site the data's
/// own origin, which the release fills in (deploy/README.md).
#[cfg(target_arch = "wasm32")]
fn data_origin(window: &web_sys::Window) -> Option<String> {
    thread_local! {
        static ORIGIN: std::cell::OnceCell<Option<String>> = const { std::cell::OnceCell::new() };
    }
    ORIGIN.with(|origin| {
        origin
            .get_or_init(|| {
                let meta = window.document()?.query_selector(r#"meta[name="ezfs-data"]"#).ok()??;
                meta.get_attribute("content").map(|o| o.trim_end_matches('/').to_string()).filter(|o| !o.is_empty())
            })
            .clone()
    })
}

/// The address of a file of the site, `path` as the page names it. A
/// file named by its digest (`path?v=<digest>`) is, where the page has
/// a data origin, `<origin>/<digest>/<path>` there: an object that is
/// those bytes and no others, kept while any build still served names
/// it, so that a page of the build before finds its own files while the
/// next goes up (deploy/README.md, "Builds side by side"). Anything
/// else is the page's own origin's.
pub fn address(path: &str, data_origin: Option<&str>) -> String {
    let digest = path.split_once('?').and_then(|(file, query)| {
        query.split('&').find_map(|pair| pair.strip_prefix("v=")).map(|digest| (file, digest))
    });
    match (data_origin, digest) {
        (Some(origin), Some((file, digest))) => format!("{origin}/{digest}/{file}"),
        _ => format!("/{path}"),
    }
}

/// Fetches a file of the site. Each asked for by name comes with the
/// build the server serves now (`x-ezfs-build`); one of another
/// build than the page's means the site has been rebuilt under a page
/// left open, and this page's code must not go on with its files. The
/// page reloads, and the fetch fails meanwhile. README, "One build at
/// a time".
///
/// A file asked for by its digest says nothing of the build served: it
/// comes from the browser's cache with the header of whichever build
/// first served it. Held to the page's build, every tile kept from the
/// build before reloaded the page, which found the same tile again:
/// the page of a new build loaded over and over in a browser that had
/// flown the last one. Its digest is in an index this build asked for
/// by name, so it is this build's file whatever its header says.
#[cfg(target_arch = "wasm32")]
async fn fetch(path: &str, signal: &JsValue) -> Result<web_sys::Response, Failed> {
    use js_sys::{Function, Object, Promise, Reflect};
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let request = || -> Result<Promise, JsValue> {
        let window = web_sys::window().ok_or("no window")?;
        let options = Object::new();
        Reflect::set(&options, &"signal".into(), signal)?;
        let fetch = Reflect::get(&window, &"fetch".into())?.dyn_into::<Function>()?;
        fetch.call2(&window, &address(path, data_origin(&window).as_deref()).into(), &options)?.dyn_into()
    };
    // A request the browser takes and that is refused has had no answer.
    let answered = JsFuture::from(request().map_err(Failed::Answer)?).await;
    let response: web_sys::Response = answered.map_err(dropped)?.dyn_into().map_err(Failed::Answer)?;
    heard();
    let served = response.headers().get("x-ezfs-build").ok().flatten();
    if let (Some(served), Some(page), false) = (served, web_sys::window().and_then(|w| page_build(&w)), versioned(path)) {
        if served != page {
            let reloaded = ON_STALE.with(|on| on.borrow().as_ref().map(|reload| reload()).is_some());
            if !reloaded {
                let _ = web_sys::window().map(|w| w.location().reload());
            }
            return Err(Failed::Answer(format!("{path}: of build {served}, and this page is of build {page}: reloading").into()));
        }
    }
    if !response.ok() {
        return Err(Failed::status(path, response.status()));
    }
    Ok(response)
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// When anything last came from the network, on the page's clock, ms.
    static HEARD: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

/// The browser's error for a request with no answer, or half of one: its
/// message alone, for its text has the stack too, and a drop is one line.
#[cfg(target_arch = "wasm32")]
fn dropped(e: JsValue) -> Failed {
    use wasm_bindgen::JsCast;
    Failed::Dropped(e.dyn_ref::<js_sys::Error>().map_or_else(|| crate::said(&e), |e| e.message().into()))
}

#[cfg(target_arch = "wasm32")]
fn heard() {
    HEARD.set(crate::platform::now());
}

/// Ends when nothing has come from the network for `QUIET`: a connection
/// can be gone and the browser not know. Any file's bytes count, so that a
/// slow connection that brings another file first is not taken for one
/// that is gone.
#[cfg(target_arch = "wasm32")]
async fn quiet() {
    let began = crate::platform::now();
    while crate::platform::now() - HEARD.get().max(began) < QUIET {
        crate::platform::sleep(1000).await;
    }
}

/// Fetches a binary data file. These are too large to compile in, so
/// they come over the network in every build.
/// It waits its turn at the gate (`gate`), and is asked for again as
/// `platform::connection` says.
#[cfg(target_arch = "wasm32")]
pub async fn load_bytes(path: &str) -> Result<Vec<u8>, JsValue> {
    use futures_util::future::{Either, select};
    use js_sys::{Array, Function, Reflect};
    use wasm_bindgen::JsCast;
    let slot = crate::gate::slot(path).await;
    let bytes = ask(path, async || {
        let make = Reflect::get(&js_sys::global(), &"AbortController".into()).and_then(|c| c.dyn_into::<Function>());
        let abort = make.and_then(|make| Reflect::construct(&make, &Array::new())).map_err(Failed::Answer)?;
        let signal = Reflect::get(&abort, &"signal".into()).map_err(Failed::Answer)?;
        let file = std::pin::pin!(async { body(path, fetch(path, &signal).await?).await });
        match select(file, std::pin::pin!(quiet())).await {
            Either::Left((file, _)) => file,
            Either::Right(_) => {
                if let Ok(stop) = Reflect::get(&abort, &"abort".into()).and_then(|stop| stop.dyn_into::<Function>()) {
                    let _ = stop.call0(&abort);
                }
                Err(Failed::Dropped(format!("nothing came for {} s", QUIET / 1000.0)))
            }
        }
    })
    .await?;
    slot.done(bytes.len());
    Ok(bytes)
}

/// A response's body, read as it comes, each piece counted for the
/// loading bar (`loading::arriving`), as the browser gives it: inflated.
/// One that ends early has dropped.
#[cfg(target_arch = "wasm32")]
async fn body(path: &str, response: web_sys::Response) -> Result<Vec<u8>, Failed> {
    use js_sys::{Function, Promise, Reflect, Uint8Array};
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    let stream = Reflect::get(&response, &"body".into()).map_err(Failed::Answer)?;
    if stream.is_null() || stream.is_undefined() {
        let whole = JsFuture::from(response.array_buffer().map_err(Failed::Answer)?).await;
        return Ok(Uint8Array::new(&whole.map_err(dropped)?).to_vec());
    }
    let method = |of: &JsValue, name: &str| Reflect::get(of, &name.into()).and_then(|f| f.dyn_into::<Function>()).map_err(Failed::Answer);
    let reader = method(&stream, "getReader")?.call0(&stream).map_err(Failed::Answer)?;
    let read = method(&reader, "read")?;
    let mut bytes = Vec::new();
    loop {
        let piece = read.call0(&reader).and_then(|piece| piece.dyn_into::<Promise>()).map_err(Failed::Answer)?;
        let piece = JsFuture::from(piece).await.map_err(dropped)?;
        heard();
        let part = |name: &str| Reflect::get(&piece, &name.into()).map_err(Failed::Answer);
        if part("done")?.as_bool().unwrap_or(true) {
            return Ok(bytes);
        }
        bytes.extend(part("value")?.dyn_into::<Uint8Array>().map_err(Failed::Answer)?.to_vec());
        crate::loading::arriving(path, bytes.len());
    }
}

/// A binary data file, read from the site on disk as the server would
/// serve it; in its turn at the gate, as the page's fetches are.
#[cfg(not(target_arch = "wasm32"))]
pub async fn load_bytes(path: &str) -> Result<Vec<u8>, Error> {
    let slot = crate::gate::slot(path).await;
    crate::platform::reach(path).await?;
    let bytes = if crate::platform::worker::wide() { crate::platform::read_decoded(path, Ok).await?.1 } else { crate::platform::read(path)? };
    slot.done(bytes.len());
    Ok(bytes)
}

/// A text file that is never compiled in.
pub async fn load_text(path: &str) -> Result<String, Error> {
    String::from_utf8(load_bytes(path).await?).map_err(|_| Error::from(format!("{path}: not UTF-8")))
}

/// Whether files are prepared off the frame thread: not in the page, which
/// has one thread.
pub fn elsewhere() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        !crate::platform::worker::inline()
    }
    #[cfg(target_arch = "wasm32")]
    false
}

/// Prepare an owned CPU asset. Native keeps the gate slot until preparation
/// finishes, bounding queued bytes as well as disk IO. The browser prepares it
/// on its own thread as before.
pub async fn load_decoded<T: Send + 'static>(
    path: &str,
    decode: impl FnOnce(Vec<u8>) -> Result<T, String> + Send + 'static,
) -> Result<T, Error> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !elsewhere() {
            let bytes = load_bytes(path).await?;
            crate::turn::heavy().await;
            return decoded(path, bytes, decode);
        }
        let slot = crate::gate::slot(path).await;
        crate::platform::reach(path).await?;
        let result = crate::platform::read_decoded(path, decode).await;
        if let Ok((size, _)) = &result { slot.done(*size); }
        result.map(|(_, value)| value).map_err(|e| Error::from(format!("{path}: {e}")))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let bytes = load_bytes(path).await?;
        crate::turn::heavy().await;
        decoded(path, bytes, decode)
    }
}

/// What `decode` makes of a file that came. The picture leaves out a file
/// it cannot read, so why is said where someone sees it
/// (`platform::unread`).
fn decoded<T>(path: &str, bytes: Vec<u8>, decode: impl FnOnce(Vec<u8>) -> Result<T, String>) -> Result<T, Error> {
    decode(bytes).map_err(|e| {
        let why = format!("{path}: {e}");
        crate::platform::unread(&why);
        Error::from(why)
    })
}

/// What `make` makes, on a thread that prepares the assets where there is
/// one (`elsewhere`).
pub async fn aside<T: Send + 'static>(make: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    #[cfg(not(target_arch = "wasm32"))]
    return crate::platform::worker::run(move || Ok(make())).await;
    #[cfg(target_arch = "wasm32")]
    Ok(make())
}

/// `load_decoded` for what takes a page so little time that it waits for
/// no turn (`turn::heavy`).
pub async fn load_light<T: Send + 'static>(
    path: &str,
    decode: impl FnOnce(Vec<u8>) -> Result<T, String> + Send + 'static,
) -> Result<T, Error> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if elsewhere() {
            return load_decoded(path, decode).await;
        }
    }
    decoded(path, load_bytes(path).await?, decode)
}

/// A file the build packed for the wire (`packed`), as it was before:
/// the clouds' noise and the waves' tiles, which arrive at under half
/// their size and unpack to the same bytes, `aside`: the noise comes
/// under the flight.
pub async fn load_packed(path: &str) -> Result<Vec<u8>, Error> {
    let bytes = load_bytes(path).await?;
    let of = path.to_owned();
    let unpacked = aside(move || crate::platform::kept(&of, &bytes, || packed::unpack(&bytes)).map_err(|e| format!("{of}: {e}"))).await;
    unpacked.and_then(|unpacked| unpacked).map_err(Error::from)
}

/// The clouds' noise, unpacked and given to the field that the
/// instruments read; the renderer is still to have it.
pub async fn cloud_noise(path: &str) -> Result<Vec<u8>, Error> {
    let (bytes, of) = (load_packed(path).await?, path.to_owned());
    let installed = aside(move || clouds::tables::install(&bytes).map(|()| bytes).map_err(|e| format!("{of}: {e}"))).await;
    installed.and_then(|installed| installed).map_err(Error::from)
}

/// The path a shader of `render::SHADERS` is served at.
fn shader_path(name: &str) -> String {
    format!("render/wgsl/{name}.wgsl")
}

/// The shaders and what the build prepared of them, from the site: a change
/// to a shader then compiles no Rust. For the native program without menus,
/// which draws the comparisons (//comparisons).
#[cfg(all(stage, not(target_arch = "wasm32")))]
async fn load(path: &str) -> Result<String, Error> {
    load_text(path).await
}

#[cfg(all(stage, not(target_arch = "wasm32")))]
async fn prepared() -> Result<String, Error> {
    load("render/shaders.prepared.txt").await
}

#[cfg(not(all(stage, not(target_arch = "wasm32"))))]
async fn prepared() -> Result<String, Error> {
    Ok(include_str!(env!("PREPARED_SHADERS")).into())
}

/// The shaders in the program, as it is shipped.
#[cfg(not(all(stage, not(target_arch = "wasm32"))))]
async fn load(path: &str) -> Result<String, Error> {
    macro_rules! shaders {
        ($($name:literal),*) => {
            match path {
                $(concat!("render/wgsl/", $name, ".wgsl") => Ok(include_str!(concat!(env!("SHADERS"), "/", $name, ".wgsl"))),)*
                _ => Err(format!("{path}: unknown asset")),
            }
        };
    }
    // Every one of `render::SHADERS`: `shaders` below asks for each, and
    // a name left out here fails the page's start, which every test of
    // the page and every scene of the gallery would show.
    shaders!(
        "common", "clouds", "cloud_weather", "rain_along", "rain_map", "cloud_march", "cloud_resolve", "composite", "atmosphere", "lut", "noise",
        "transmittance", "multiple_scattering", "irradiance", "waves", "water", "water_sky", "water_pass", "hybrid",
        "water_reflectance", "sky_view", "aerial_perspective", "sun_shadow", "aircraft_shadow", "rotor_decal", "world",
        "traffic", "roads", "terrain", "pavement", "aircraft", "targets", "effects", "materials", "parts", "landmark", "landmark_shadow", "lights", "glare", "stars",
        "meter", "tonemap", "rain"
    )
    .map(String::from)
    .map_err(Error::from)
}

pub async fn shaders() -> Result<render::Shaders, Error> {
    let sources = futures_util::future::try_join_all(render::SHADERS.iter().map(|name| load_shader(name))).await?;
    let mut shaders = render::Shaders::default();
    for (name, source) in render::SHADERS.iter().zip(sources) {
        shaders.insert(name, source);
    }
    // Without naga the page is given what the build worked out of the
    // shaders it was built with.
    shaders.prepare(render::shader::Prepared::from_text(&prepared().await?).map_err(Error::from)?);
    Ok(shaders)
}

async fn load_shader(name: &str) -> Result<String, Error> {
    load(&shader_path(name)).await
}

/// The atmosphere the build worked out: `sky::atmosphere`.
pub async fn atmosphere() -> Result<sky::atmosphere::Atmosphere, Error> {
    let text = load_text(ATMOSPHERE).await?;
    serde_json::from_str(&text).map_err(|e| Error::from(format!("{ATMOSPHERE}: {e}")))
}

/// Whose work the simulator is made from: `crate::credits`.
pub async fn credits() -> Result<crate::credits::Credits, Error> {
    // A program without menus shows none (//comparisons:draw). It does not
    // read them, so that a new dependency draws no picture again.
    if cfg!(all(stage, not(target_arch = "wasm32"))) {
        return Ok(Default::default());
    }
    let path = crate::credits::PATH;
    serde_json::from_str(&load_text(path).await?).map_err(|e| Error::from(format!("{path}: {e}")))
}

/// The index of airports: `session::index`.
pub async fn airports() -> Result<session::index::Index, Error> {
    session::index::Index::from_json(&load_text(AIRPORTS).await?).map_err(|e| Error::from(format!("{AIRPORTS}: {e}")))
}

/// The stars: `sky::stars`.
pub async fn stars() -> Result<Vec<sky::stars::Star>, Error> {
    sky::stars::decode(&load_bytes(STARS).await?).map_err(|e| Error::from(format!("{STARS}: {e}")))
}

/// An aircraft the build provides: an entry of the list of aircraft.
#[derive(Clone, Debug, Deserialize, serde::Serialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// The type designator of ICAO Doc 8643, which the menu shows. The
    /// F4U's is `CORS`, in `icao_types_like`.
    pub icao_type: String,
    /// The designators of other variants of the same aircraft, which a
    /// recorded flight of one flies with this one.
    #[serde(default)]
    pub icao_types_like: Vec<String>,
    /// Where its model, its flight model and a picture of it are served.
    pub model: String,
    pub flight: String,
    pub preview: Option<String>,
    /// The airport it starts at where none is chosen, by its location
    /// indicator; None for `start::HOME`.
    #[serde(default)]
    pub home: Option<String>,
    /// What the pilot is told of its speeds, as its airframe file gives
    /// them (tools/aircraft/manifest.py).
    #[serde(default)]
    pub speeds: Vec<Speed>,
    /// Its cockpit panel. None for an aircraft whose cockpit has no drawn
    /// panel.
    #[serde(default)]
    pub panel: Option<crate::instruments::Panel>,
    /// What it can be armed with, its usual armament first. Without one
    /// that has guns it cannot play Air Combat.
    #[serde(default)]
    pub armaments: Vec<Choice>,
}

/// One of an aircraft's armaments (`sim::armament::Armament`).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
    pub guns: bool,
}

impl Entry {
    /// Whether it has guns, in one of its armaments.
    pub fn has_guns(&self) -> bool {
        self.armaments.iter().any(|a| a.guns)
    }
}

/// One of an aircraft's speeds: `kind` is `rotation`, `best_climb`,
/// `approach`, `cruise` or `never_exceed`; `unit` is `KIAS`, `KCAS`,
/// `KEAS` or `KTAS`; `low` and `high` are equal but for a range. Where
/// each comes from is in the aircraft's `airframe.toml` and the manifest,
/// which the page does not read.
#[derive(Clone, Debug, Deserialize, serde::Serialize)]
pub struct Speed {
    pub kind: String,
    pub symbol: Option<String>,
    pub unit: String,
    pub low: f64,
    pub high: f64,
    /// The limit as a Mach number too.
    pub mach: Option<f64>,
    /// The pressure altitude a cruise is for, ft.
    pub altitude_ft: Option<f64>,
}

/// The list of aircraft at `path`. The first is the default.
pub async fn manifest(path: &str) -> Result<Vec<Entry>, Error> {
    let text = load_text(path).await?;
    let entries: Vec<Entry> = serde_json::from_str(&text).map_err(|e| Error::from(format!("{path}: {e}")))?;
    if entries.is_empty() {
        return Err(format!("{path}: no aircraft").into());
    }
    Ok(entries)
}
