//! A recorded flight (recording/README.md) as what the simulator flies:
//! the recording asked for or held on this device, the weather of its
//! hour, the start on its path, and the end of it when the player flies
//! elsewhere.
//!
//! The address names a recording (`trace`) by its aircraft and its time. A
//! link to a map (`adsb`) becomes that name. A file that the player opens
//! stays on the device: the page keeps it in the tab's session storage, and
//! the native program in memory.

use std::rc::Rc;

use recording::link::{self, Wanted};
use recording::path::World;
use recording::trace::Trace;
use recording::{DAY, legs, weather};

use crate::App;
use crate::assets::{self, Entry};
use crate::platform::{Error, Window, error};
use crate::settings::Settings;
use crate::start::Start;
use crate::tiles::{self, SharedTiles};

/// The keys that name a recording in the address.
pub const KEYS: [&str; 2] = ["trace", "adsb"];

/// How far the airport of a recorded flight may be from its start, nautical
/// miles: farther, it has the one that flights start at. Nor is the
/// weather taken from farther.
const NEAR: f64 = 100.0;

/// How long the player is told of the recording, s.
const TOLD: f64 = 12.0;

/// Aircraft that are not of a type we have but near relatives of one, as
/// type designators (ICAO Doc 8643), and that type: the other lengths and
/// engines of the 737 since the Next Generation, and of the CRJ.
const RELATIVES: [(&[&str], &str); 2] = [(&["B736", "B737", "B739", "B37M", "B38M", "B39M", "B3XM"], "B738"), (&["CRJ1", "CRJ2", "CRJ9", "CRJX"], "CRJ7")];

/// Something asked of who fetches recordings (`//adsb`), if there is one:
/// a server or a program is told to (`--fetch-recordings`).
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    /// The trace of an aircraft on a day, the start of it in POSIX seconds,
    /// or the latest.
    Trace { icao: String, day: Option<f64> },
    /// The weather reports of airports about an hour, POSIX seconds.
    Reports { stations: Vec<String>, hour: f64 },
}

/// The name of a recording in the address: its aircraft, and a time.
fn name(icao: &str, utc: f64) -> String {
    format!("{icao}-{:.0}", utc.floor())
}

/// The name of a file: its time is that of its first report.
fn name_of(trace: &Trace) -> String {
    name(&trace.icao, trace.reports.first().map_or(0.0, |r| r.utc))
}

/// The aircraft that flies a recording, and whether it is only a near
/// relative of the one recorded.
fn aircraft(entries: &[Entry], trace: &Trace) -> Result<(usize, bool), String> {
    let icao_type = trace.icao_type.as_deref().ok_or("The recording does not give the aircraft type.")?;
    let of = |wanted: &str| entries.iter().position(|e| e.icao_type.eq_ignore_ascii_case(wanted));
    let like = || entries.iter().position(|e| e.icao_types_like.iter().any(|t| t.eq_ignore_ascii_case(icao_type)));
    let near = || RELATIVES.iter().find(|(types, _)| types.contains(&icao_type)).and_then(|(_, ours)| of(ours));
    of(icao_type).or_else(like).map(|n| (n, false)).or_else(|| near().map(|n| (n, true))).ok_or_else(|| format!("The simulator does not have the aircraft type {icao_type}."))
}

/// Holds a recording to fly, and gives its name for the address.
#[cfg(not(target_arch = "wasm32"))]
pub fn hold(file: Vec<u8>) -> Result<String, String> {
    let name = name_of(&recording::trace::read(&file)?);
    HELD.set(Some(file));
    Ok(name)
}

/// Why there is no recording where none is fetched.
const ABSENT: &str = "This device does not have the recording.";

/// Whether recordings and their weather are fetched here.
pub fn fetched() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let said = || web_sys::window()?.document()?.query_selector(r#"meta[name="ezfs-recordings"]"#).ok()??.get_attribute("content");
        said().is_some_and(|content| !content.is_empty())
    }
    #[cfg(not(target_arch = "wasm32"))]
    SOURCE.with_borrow(Option::is_some)
}

/// Who a native program asks for recordings: it waits for the answer on
/// another thread.
#[cfg(not(target_arch = "wasm32"))]
pub type Source = std::sync::Arc<dyn Fn(Asked) -> Result<Vec<u8>, String> + Send + Sync>;

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static HELD: std::cell::Cell<Option<Vec<u8>>> = const { std::cell::Cell::new(None) };
    static SOURCE: std::cell::RefCell<Option<Source>> = const { std::cell::RefCell::new(None) };
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_source(source: Source) {
    SOURCE.set(Some(source));
}

#[cfg(not(target_arch = "wasm32"))]
fn held() -> Option<Vec<u8>> {
    let file = HELD.take();
    HELD.set(file.clone());
    file
}

#[cfg(not(target_arch = "wasm32"))]
async fn ask(asked: Asked) -> Result<Vec<u8>, String> {
    let source = SOURCE.with_borrow(Clone::clone).ok_or(ABSENT)?;
    crate::platform::worker::run(move || source(asked)).await
}

/// Asks the server of the page. It says itself why it has none.
#[cfg(target_arch = "wasm32")]
async fn ask(asked: Asked) -> Result<Vec<u8>, String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    if !fetched() {
        return Err(ABSENT.into());
    }
    let path = match asked {
        Asked::Trace { icao, day: None } => format!("/adsb/trace/{icao}/latest"),
        Asked::Trace { icao, day: Some(day) } => {
            let (year, month, date) = sky::time::civil_from_days((day / DAY).floor() as i64);
            format!("/adsb/trace/{icao}/{year:04}-{month:02}-{date:02}")
        }
        Asked::Reports { stations, hour } => format!("/adsb/weather/{}/{hour:.0}", stations.join("-")),
    };
    let lost = |_| "The recording is not available now.".to_string();
    let window = web_sys::window().ok_or("no window")?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_str(&path)).await.map_err(lost)?.dyn_into().map_err(lost)?;
    let bytes = JsFuture::from(response.array_buffer().map_err(lost)?).await.map(|b| js_sys::Uint8Array::new(&b).to_vec()).map_err(lost)?;
    if response.ok() {
        return Ok(bytes);
    }
    // Another's page is no reason.
    let ours = response.headers().get("content-type").ok().flatten().is_some_and(|t| t.starts_with("text/plain"));
    Err(String::from_utf8(bytes).ok().filter(|why| ours && !why.is_empty()).unwrap_or_else(|| "The recording is not available now.".into()))
}

/// The recording that a start names, and which part of it: the file held,
/// or else what is asked for.
async fn read(start: &Start) -> Result<(Trace, Wanted), String> {
    let settings = &start.settings;
    let at = settings.date.zip(settings.time).map(|_| crate::start::utc(start, 0.0));
    let (icao, day, wanted) = match (&start.adsb, &start.trace) {
        (Some(link), _) => {
            let link = link::read(link)?;
            (link.icao, link.day, Wanted { at: at.or(link.wanted.at), ..link.wanted })
        }
        (None, Some(named)) => {
            if let Some(trace) = held().and_then(|file| recording::trace::read(&file).ok()).filter(|trace| name_of(trace) == *named) {
                return Ok((trace, Wanted { at, ..Wanted::default() }));
            }
            let (icao, utc) = named.rsplit_once('-').and_then(|(icao, utc)| Some((link::icao(icao)?, utc.parse::<f64>().ok().filter(|t| t.is_finite())?))).ok_or("The address does not give a recording.")?;
            (icao, Some((utc / DAY).floor() * DAY), Wanted { at: at.or(Some(utc)), ..Wanted::default() })
        }
        (None, None) => return Err("The address does not give a recording.".into()),
    };
    let mut trace = recording::trace::read(&ask(Asked::Trace { icao: icao.clone(), day }).await?)?;
    if trace.icao != icao {
        return Err("The recording is for a different aircraft.".into());
    }
    // The last hours can have some of the day before.
    if let Some(day) = day {
        trace.reports.retain(|r| (day..day + DAY).contains(&r.utc));
    }
    Ok((trace, wanted))
}

/// `settings` in the weather of a report. The simulator has one sea level
/// for its temperature and its clouds, and an airport is above it.
fn in_weather(settings: &Settings, report: &weather::Report) -> Settings {
    use recording::{FOOT, KNOT};
    let tenth = |x: f64| (x * 10.0).round() / 10.0;
    let default = Settings::default();
    // The standard atmosphere's lapse rate, K/m (`sim::atmosphere`).
    let sea_level = |t: f64| tenth(t + 0.0065 * report.elevation);
    // A wind that varies has no direction to say: it is light.
    let wind = report.wind.map_or(default.wind, |(from, speed)| (from.unwrap_or(0.0), (speed / KNOT).round()));
    let group = |c: &weather::Cloud| format!("{}{:03}{}", c.amount, (((c.base + report.elevation) / FOOT / 100.0).round() as u32).clamp(1, 999), if c.towers { "CU" } else { "" });
    let groups: Vec<String> = report.clouds.iter().take(clouds::MAX_LAYERS).map(group).collect();
    Settings {
        wind,
        temperature: report.temperature.map_or(default.temperature, sea_level),
        pressure: report.qnh.map_or(default.pressure, |p| tenth(p / 100.0)),
        // A report that says so many or more says nothing of a clear day.
        visibility: match report.visibility {
            Some((m, more)) if !more || m / 1000.0 > default.visibility => tenth(m / 1000.0).max(crate::settings::MIN_VISIBILITY),
            _ => default.visibility,
        },
        clouds: crate::settings::clouds(&groups.join("+")).unwrap_or_default(),
        ..settings.clone()
    }
}

/// The settings in the weather that was at a place and a time, unless the
/// address says one; None if nobody reported it.
async fn weathered(settings: &Settings, airports: &session::index::Index, lat: f64, lon: f64, utc: f64) -> Option<Settings> {
    if settings.weather() != Settings::default().weather() {
        return Some(settings.clone());
    }
    let place = sim::Geodetic::from_degrees(lat, lon, 0.0);
    let stations: Vec<String> = airports.within_radius_nm(place, NEAR).iter().filter_map(|(airport, _)| weather::station(&airport.icao)).take(weather::STATIONS).collect();
    let answer = ask(Asked::Reports { stations: stations.clone(), hour: weather::hour(utc) }).await.ok()?;
    let reports = weather::read(std::str::from_utf8(&answer).ok()?).ok()?;
    Some(in_weather(settings, weather::at(&reports, &stations, utc)?))
}

/// Whether a region's set of tiles, below the world's, may hold a place.
fn detailed(index: &terrain::Index, lat: f64, lon: f64) -> bool {
    index.sets.iter().filter(|set| set.root_level > 0).any(|set| {
        let id = terrain::TileId::containing(set.root_level, lat, lon);
        set.roots.contains_key(&(id.x, id.y))
    })
}

/// `start` in the air on the path of its recording, if it names one, and
/// the terrain opened for that. What the address says itself stays: a date
/// with a time is the moment of the recording to start at.
pub async fn opened(window: &Window, start: Start, terrain: Option<SharedTiles>) -> Result<(Start, Option<SharedTiles>), Error> {
    if start.trace.is_none() && start.adsb.is_none() {
        return Ok((start, terrain));
    }
    crate::loading::began(window, "recording", "");
    let asks_terrain = async {
        match terrain {
            Some(terrain) => Ok(terrain),
            None => tiles::open().await,
        }
    };
    // The search can take a while: what the flight needs comes meanwhile.
    let (read, terrain, entries, airports) = futures_util::future::join4(read(&start), asks_terrain, assets::manifest(&start.manifest), assets::airports()).await;
    let ((trace, wanted), terrain, entries, airports) = (read.map_err(error)?, terrain?, entries?, airports?);
    let flown = match &start.settings.aircraft {
        Some(id) => entries.iter().position(|e| e.id == *id).map(|n| (n, false)),
        None => Some(aircraft(&entries, &trace).map_err(error)?),
    };
    let detailed = |lat: f64, lon: f64| detailed(&terrain.borrow().tiles.index, lat, lon);
    let sound = legs::sound(&trace);
    let chosen = legs::choose(&legs::legs(&sound), &wanted, detailed).ok_or_else(|| error("The recording has no flight."))?;
    let begins = chosen.reports.iter().min_by(|a, b| (a.utc - chosen.start).abs().total_cmp(&(b.utc - chosen.start).abs())).expect("a leg has reports");
    let weather = weathered(&start.settings, &airports, begins.lat, begins.lon, chosen.start).await;
    let unsaid = weather.is_none();
    let settings = &weather.unwrap_or_else(|| start.settings.clone());

    // Sea level along all of it, from the same tiles every time.
    let mut wanted_tiles: Vec<terrain::GeoidTile> = chosen.reports.iter().map(|r| terrain::GeoidTile::at(r.lat, r.lon)).collect();
    wanted_tiles.sort();
    wanted_tiles.dedup();
    let (geoid, _) = crate::sea::load(wanted_tiles).await?;
    let world = World { weather: settings.weather(), sea_level: &|lat, lon| geoid.height(lat.to_degrees(), lon.to_degrees()), ground: &|_, _| None };
    let path = recording::path::path(&chosen.reports, &world).map_err(error)?;

    // The address says a time to the second.
    let (first, last) = path.span();
    let utc = wanted.at.unwrap_or(chosen.start.ceil()).clamp(first, last);
    let (day, time) = ((utc / DAY).floor(), utc.rem_euclid(DAY));
    let on = path.at(utc);
    let (lat, lon) = (on.place.lat.to_degrees(), on.place.lon.to_degrees());
    tiles::load_at(&terrain, lat, lon).await?;
    let ground = terrain.borrow().tiles.height(lat, lon).unwrap_or(0.0);
    let airport = match &settings.airport {
        Some(code) => Some(code.clone()),
        None => airports.within_radius_nm(on.place, NEAR).first().map(|(airport, _)| airport.icao.clone()),
    };
    // What is not as it was is said.
    let relative = flown.filter(|(_, near)| *near).map(|(n, _)| format!("Recorded aircraft: {}. Aircraft in this flight: {}.", trace.icao_type.as_deref().unwrap_or(""), entries[n].name));
    let note: Vec<String> = relative.into_iter().chain(unsaid.then(|| if fetched() { "There is no weather report for that hour." } else { "The weather is not from that hour." }.to_string())).collect();
    let settings = Settings {
        aircraft: flown.map(|(n, _)| entries[n].id.clone()).or(settings.aircraft.clone()),
        airport,
        mode: crate::settings::Mode::Free,
        date: Some(sky::time::civil_from_days(day as i64)),
        time: Some(time),
        tutorial: None,
        ..settings.clone()
    };
    let start = Start {
        place: Some((lat, lon)),
        agl: (on.place.height - ground).max(1.0),
        heading: Some(on.velocity.y.atan2(on.velocity.x).to_degrees().rem_euclid(360.0)),
        speed: Some(on.velocity.length()),
        path: Some(Rc::new(path)),
        trace: match (&start.adsb, &start.trace) {
            (None, Some(named)) => Some(named.clone()),
            _ => Some(name(&trace.icao, utc)),
        },
        note: (!note.is_empty()).then(|| (note.join("\n"), utc + TOLD)),
        settings,
        ..start
    };
    crate::loading::ended("recording", "");
    Ok((start, Some(terrain)))
}

/// Writes the recording's name and the flight into the address, in place
/// of the link: the address opens the same flight for others.
pub fn address(window: &Window, start: &Start) {
    let Some(trace) = start.trace.as_ref().filter(|_| start.path.is_some()) else { return };
    let named = |query: &str| {
        let query = crate::settings::address(query, &crate::start::kept(start), &KEYS);
        format!("{query}{}trace={trace}", if query.is_empty() { "?" } else { "&" })
    };
    #[cfg(target_arch = "wasm32")]
    if let (Ok(path), Ok(search), Ok(hash), Ok(history)) = (window.location().pathname(), window.location().search(), window.location().hash(), window.history()) {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&format!("{path}{}{hash}", named(&search))));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let query = named(&window.address.borrow());
        *window.address.borrow_mut() = query;
    }
}

/// Ends the recorded flight: from here on the flight is the player's own.
/// The address keys that go with it.
pub fn leave(app: &mut App) -> &'static [&'static str] {
    if app.start.path.take().is_none() {
        return &[];
    }
    app.start.trace = None;
    app.start.note = None;
    &KEYS
}

/// Whether the player can choose a file here: a page can ask for one.
#[cfg(not(stage))]
pub fn picks() -> bool {
    cfg!(target_arch = "wasm32")
}

#[cfg(not(any(target_arch = "wasm32", stage)))]
pub fn pick(_: &App) {}

#[cfg(not(any(target_arch = "wasm32", stage)))]
pub fn paste(_: &App) {}

/// The recording in the tab's session storage, base64.
#[cfg(target_arch = "wasm32")]
const KEY: &str = "ezfs-trace";

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok()?
}

#[cfg(target_arch = "wasm32")]
fn held() -> Option<Vec<u8>> {
    let text = storage()?.get_item(KEY).ok()??;
    let bytes = web_sys::window()?.atob(&text).ok()?;
    bytes.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect()
}

#[cfg(all(target_arch = "wasm32", not(stage)))]
mod page {
    use wasm_bindgen::{JsCast, closure::Closure};
    use wasm_bindgen_futures::JsFuture;

    use super::{KEY, storage};
    use crate::App;
    use crate::settings::Settings;

    /// Checks a file and keeps it: its name for the address.
    fn hold(file: &[u8], entries: &[crate::assets::Entry]) -> Result<String, String> {
        let trace = recording::trace::read(file)?;
        super::aircraft(entries, &trace)?;
        let binary: String = file.iter().map(|&b| char::from(b)).collect();
        let kept = web_sys::window().and_then(|w| w.btoa(&binary).ok()).and_then(|text| storage()?.set_item(KEY, &text).ok());
        kept.ok_or("The file is too large.")?;
        Ok(super::name_of(&trace))
    }

    /// Asks for a file and starts the page again with it.
    pub fn pick(app: &App) {
        let weak = app.this.clone();
        let Some(document) = app.window.document() else { return };
        let Ok(input) = document.create_element("input").map(|e| e.unchecked_into::<web_sys::HtmlInputElement>()) else { return };
        input.set_type("file");
        let chosen = Closure::once_into_js({
            let input = input.clone();
            move || {
                let Some(file) = input.files().and_then(|files| files.get(0)) else { return };
                wasm_bindgen_futures::spawn_local(async move {
                    let bytes = JsFuture::from(file.array_buffer()).await.map(|b| js_sys::Uint8Array::new(&b).to_vec());
                    let Some(shared) = weak.upgrade() else { return };
                    let app = &mut *shared.borrow_mut();
                    match bytes.map_err(|_| "The program cannot read the file.".to_string()).and_then(|b| hold(&b, &app.entries)) {
                        Ok(name) => open(app, "trace", &name),
                        Err(why) => crate::pause::note(app, why),
                    }
                });
            }
        });
        input.set_onchange(Some(chosen.unchecked_ref()));
        input.click();
    }

    /// Asks for a link to a map and starts the page again with it.
    pub fn paste(app: &mut App) {
        let Some(link) = app.window.prompt_with_message(&lang::say("ADS-B Exchange link")).ok().flatten().filter(|link| !link.trim().is_empty()) else { return };
        match recording::link::read(link.trim()) {
            Ok(_) => open(app, "adsb", &recording::link::encoded(link.trim())),
            Err(why) => crate::pause::note(app, why),
        }
    }

    /// The page again, flying a recording: with how it is played as
    /// it is, and nothing of the flight before.
    fn open(app: &mut App, key: &str, value: &str) {
        let now = &app.start.settings;
        let settings = Settings { sound: now.sound, damage: now.damage, auto_rudder: now.auto_rudder, tuning: now.tuning, mouse: now.mouse, ..Settings::default() };
        let location = app.window.location();
        let query = crate::settings::address(&location.search().unwrap_or_default(), &settings, &[crate::start::DEFINING, &super::KEYS].concat());
        let joined = if query.is_empty() { "?" } else { "&" };
        // The flight now is not to be resumed by it.
        app.keeps_flight = false;
        crate::resume::forget();
        let _ = location.set_search(&format!("{query}{joined}{key}={value}"));
    }
}

#[cfg(all(target_arch = "wasm32", not(stage)))]
pub use page::{paste, pick};
