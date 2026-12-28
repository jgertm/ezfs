//! Shared pause transaction, navigation and GPU layout for browser and native.
//! Screen navigation never mutates the flight. Resume prepares every asset
//! before committing the draft; failures leave the draft available to correct.
use crate::{App, Visual, assets, credits, editors, menus, platform};
use crate::settings::Mode;
use input::Function;
use render::ui::Frame;
use std::collections::HashMap;
use std::rc::Rc;

pub(crate) const INK: [f32; 4] = [0.91, 0.94, 0.97, 1.0];
pub(crate) const DIM: [f32; 4] = [0.58, 0.67, 0.75, 1.0];
pub(crate) const GOLD: [f32; 4] = [1.0, 0.73, 0.34, 1.0];
/// An autopilot engaged, as avionics annunciate it.
const GREEN: [f32; 4] = [0.42, 0.9, 0.52, 1.0];
/// The panels the menus' text is on, #090E14 at 92%, and the scrim over
/// the frozen scene, #05090E at 58%: text never on the scrim.
pub(crate) const PANEL: [f32; 4] = [0.035, 0.055, 0.078, 0.92];
pub(crate) const SCRIM: [f32; 4] = [0.02, 0.035, 0.055, 0.58];
/// The focused row's fill, #1E2B38, and the text on the amber chip.
pub(crate) const FOCUS: [f32; 4] = [0.118, 0.169, 0.22, 1.0];
pub(crate) const INK_ON_GOLD: [f32; 4] = [0.043, 0.067, 0.094, 1.0];

/// What a joystick calls a control of the legend's.
fn on_stick(own: &input::device::Own, key: &'static str) -> &'static str {
    let function = match key {
        "A" => Function::Select,
        "B" => Function::Back,
        "START" => Function::Pause,
        _ => return if key == "D-PAD" { "HAT" } else { key },
    };
    own.name(function).unwrap_or(key)
}

/// The keycaps at the foot of a menu: the keys, or the pad's buttons
/// once a pad flies; others while a value is typed, or a date's or a
/// time's parts are stepped.
fn legend(app: &App, p: &State) -> &'static [(&'static str, &'static str)] {
    let (pad, map) = (crate::gamepad_flies(app), map_place(app, p).is_some());
    if crate::roam::aims(app) {
        return &[("R STICK", "MOVE"), ("L2 R2", "ZOOM"), ("A", "SELECT"), ("B", "BACK"), ("START", "RESUME")];
    }
    match (pad, p.edit.is_some(), typing(p)) {
        (false, false, _) if map => &[("↑ ↓", "MOVE"), ("← →", "CHANGE"), ("↵", "SELECT"), ("ESC", "BACK"), ("P", "RESUME"), ("+ -", "ZOOM")],
        (true, false, _) if map => &[("D-PAD", "MOVE"), ("A", "SELECT"), ("B", "BACK"), ("START", "RESUME"), ("R STICK", "MAP")],
        (false, false, _) => &[("↑ ↓", "MOVE"), ("← →", "CHANGE"), ("↵", "SELECT"), ("ESC", "BACK"), ("P", "RESUME")],
        (true, false, _) => &[("D-PAD", "MOVE"), ("A", "SELECT"), ("B", "BACK"), ("START", "RESUME")],
        (false, true, true) => &[("A-Z 0-9", "TYPE"), ("←", "ERASE"), ("↵", "DONE"), ("ESC", "CANCEL")],
        (true, true, true) => &[("D-PAD", "KEY"), ("A", "TYPE"), ("B", "CANCEL")],
        (false, true, false) => &[("← →", "PART"), ("↑ ↓", "STEP"), ("0-9", "TYPE"), ("↵", "DONE"), ("ESC", "CANCEL")],
        (true, true, false) => &[("D-PAD", "PART, STEP"), ("A", "DONE"), ("B", "CANCEL")],
    }
}
const NEARBY_AIRPORT_RADIUS_NM: f64 = 25.0;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Screen {
    Root,
    Aircraft,
    Airport,
    NearbyAirports,
    Weather,
    /// The haze: its type, its height and the optical depth they give.
    Haze,
    Time,
    Loading,
    /// The fighter lessons, and which are done.
    Lessons,
    Help,
    /// The key and pad bindings, a table (Controls).
    Keys,
    /// The pad that flies, live, and its tuning (`readout.rs`).
    Pad,
    Credits,
    /// One credited source: who, its licence, what it is used for, its
    /// links. `None` is the menu's font, which is not a build's source.
    Source(Option<usize>),
    /// The crates linked into the page.
    Crates,
}
impl Screen {
    fn title(self) -> &'static str {
        match self {
            Self::Root => "Paused",
            Self::Aircraft => "Aircraft",
            Self::Airport => "Airport",
            Self::NearbyAirports => "Nearby",
            Self::Weather => "Weather",
            Self::Haze => "Haze",
            Self::Time => "Time",
            Self::Loading => "Weight & balance",
            Self::Lessons => "Fighter lessons",
            Self::Help => "Controls",
            Self::Keys => "Keys",
            Self::Pad => "Gamepad",
            Self::Credits => "Credits",
            Self::Source(_) => "Source",
            Self::Crates => "Rust crates",
        }
    }
    /// The screen Back goes to, and the crumb names.
    fn parent(self) -> Option<Screen> {
        match self {
            Self::Root => None,
            Self::NearbyAirports => Some(Self::Airport),
            Self::Keys | Self::Pad => Some(Self::Help),
            Self::Haze => Some(Self::Weather),
            Self::Source(_) | Self::Crates => Some(Self::Credits),
            _ => Some(Self::Root),
        }
    }
}
/// A screen's name as its title and its crumb draw it: a source's own.
fn heading(app: &App, screen: Screen) -> String {
    match screen {
        Screen::Source(None) => credits::FONT.0.into(),
        Screen::Source(Some(i)) => app.credits.sources.get(i).map_or("Source".into(), |s| s.name.clone()),
        s => s.title().into(),
    }
}
/// Where a screen is, from the menu: MENU / CREDITS / OPENSTREETMAP.
fn crumb(app: &App, screen: Screen) -> String {
    // Not "Airport / runway", which read as two levels.
    let name = |s: Screen| lang::say(&if s == Screen::Airport { "Airport".into() } else { heading(app, s) }).into_owned();
    let mut path = vec![name(screen)];
    let mut at = screen;
    while let Some(up) = at.parent().filter(|&s| s != Screen::Root) {
        path.push(name(up));
        at = up;
    }
    path.push(lang::say("Menu").into_owned());
    path.reverse();
    path.join(" / ")
}
#[derive(Clone)]
struct Draft {
    entry: usize,
    base: sim::Aircraft,
    fields: HashMap<String, String>,
    loads: sim::loading::Loads,
    /// What the load fields were filled with, for the aircraft staged:
    /// a field that differs has been changed.
    shown: Vec<String>,
    /// The clouds' field as filled: the groups with their tops.
    clouds: String,
    airport: Option<(String, session::airport::Airport, String)>,
    /// `airport` is the staged aircraft's own, and not the player's choice.
    based: bool,
    restart: bool,
    aircraft_restart: bool,
    /// The place, degrees, that the map's marker takes the flight to.
    there: Option<[f64; 2]>,
    utc: f64,
    mode: Mode,
    /// The fighter lesson to begin.
    lesson: Option<usize>,
}
pub(crate) struct State {
    screen: Screen,
    focus: HashMap<Screen, usize>,
    /// The first row shown on a screen a drag has scrolled (`touch_move`);
    /// the focus scrolls it on from there (`geometry`).
    top: HashMap<Screen, usize>,
    /// A finger down on the menu: a tap where it lifts unless it has
    /// dragged the rows (`touch_down`).
    press: Option<Press>,
    draft: Draft,
    edit: Option<(String, String, usize)>,
    pub(crate) busy: bool,
    /// The work it is busy with. Another once that is given up (`back`):
    /// what then comes of it is not taken.
    work: Rc<()>,
    note: String,
    previews: HashMap<usize, Option<(u32, u32)>>,
    nearby_airports: Option<Vec<Row>>,
    /// Where the player has the map.
    pub(crate) roam: crate::roam::Roam,
}
struct WeatherPreset {
    name: &'static str,
    fields: &'static [(&'static str, &'static str)],
}

/// The weather's preset picker's field: no setting, the presets' fields.
const PRESET: &str = "weather-preset";
/// The preset the draft's weather is, field for field.
fn weather_preset(d: &Draft) -> Option<&'static WeatherPreset> {
    WEATHER_PRESETS.iter().find(|p| p.fields.iter().all(|&(k, v)| field(d, k) == v))
}
const WEATHER_PRESETS: &[WeatherPreset] = &[
    WeatherPreset {
        name: "Clear and calm",
        fields: &[
            ("wind-from", "0"), ("wind-speed", "0"), ("temperature", "18"),
            ("pressure", "1013"), ("visibility", "80"), ("aerosol", "continental-clean"),
            ("haze-height", "1200"), ("clouds", ""), ("marine", "none"), ("turbulence", "auto"),
        ],
    },
    WeatherPreset {
        name: "Coastal marine layer",
        fields: &[
            ("wind-from", "280"), ("wind-speed", "12"), ("temperature", "14"),
            ("pressure", "1016"), ("visibility", "12"), ("aerosol", "maritime-clean"),
            ("haze-height", "600"), ("clouds", ""), ("marine", "427,300"), ("turbulence", "auto"),
        ],
    },
    WeatherPreset {
        name: "Scattered cumulus",
        fields: &[
            ("wind-from", "280"), ("wind-speed", "8"), ("temperature", "20"),
            ("pressure", "1015"), ("visibility", "60"), ("aerosol", "continental-average"),
            ("haze-height", "1200"), ("clouds", "SCT035CU/065"), ("marine", "none"), ("turbulence", "auto"),
        ],
    },
    WeatherPreset {
        name: "Rain showers",
        fields: &[
            ("wind-from", "240"), ("wind-speed", "14"), ("temperature", "14"),
            ("pressure", "1006"), ("visibility", "40"), ("aerosol", "maritime-clean"),
            ("haze-height", "1200"), ("clouds", "BKN025CU/130"), ("marine", "none"), ("turbulence", "auto"),
        ],
    },
    WeatherPreset {
        name: "High scattered cirrus",
        fields: &[
            ("wind-from", "270"), ("wind-speed", "5"), ("temperature", "18"),
            ("pressure", "1016"), ("visibility", "80"), ("aerosol", "continental-clean"),
            ("haze-height", "1200"), ("clouds", "SCT250CI/300"), ("marine", "none"), ("turbulence", "auto"),
        ],
    },
];

#[derive(Clone)]
enum Action {
    Screen(Screen),
    Resume,
    /// What is played: free flight or Air Combat, the next of them.
    Mode,
    /// Whether Air Combat's enemies shoot.
    EnemyFire,
    /// The armament of the aircraft chosen: the next.
    Armament,
    Setup,
    Url(String),
    /// Ends the program, or closes the page's own window.
    Exit,
    Sound,
    Damage,
    Fullscreen,
    /// A row of the pad's tuning (`tune.rs`).
    Tune(crate::tune::Knob),
    Discard,
    Aircraft(usize),
    Field(String),
    Runway(String),
    Lookup,
    NearbyAirport(String),
    Preset(&'static str),
    Restart(bool),
    /// A recorded flight, from a file.
    Recording,
    /// A recorded flight, by a link to a map.
    RecordingLink,
    Tutorial(crate::tutorial::Row),
    /// A fighter lesson, and the end of the one that runs.
    Lesson(usize),
    EndLesson,
    Char(char),
    Erase,
    Done,
    None,
}
#[derive(Clone)]
struct Row {
    label: String,
    action: Action,
    /// What the row holds, drawn at its right, and its unit after it,
    /// dim; empty for a row that only does something.
    value: String,
    unit: String,
    /// Changed and not yet applied: an amber mark and an amber value.
    staged: bool,
    /// Outside a limit: an amber value, no mark.
    warn: bool,
    /// A switch, on or off: its value drawn as ON | OFF, the one it
    /// is lit (`render::ui::Frame::switch`).
    switch: Option<bool>,
    /// How full a station is of its limit, a meter under the row.
    meter: Option<f32>,
    /// A table's row: its cells, in the screen's columns (`tables`); the
    /// label is the first's text. Empty for every other row.
    cells: Vec<Cell>,
}
/// The About page's address, in the language that is set.
fn about() -> String {
    lang::code().map_or(platform::ABOUT.into(), |code| format!("{}?lang={code}", platform::ABOUT))
}

fn row(label: impl Into<String>, action: Action) -> Row {
    Row {
        label: label.into(),
        action,
        value: String::new(),
        unit: String::new(),
        staged: false,
        warn: false,
        switch: None,
        meter: None,
        cells: Vec::new(),
    }
}
/// A row of a table: its cells, each in a column of the screen's.
fn table_row(action: Action, cells: Vec<Cell>) -> Row {
    Row { cells, ..row(String::new(), action) }.labelled()
}
/// A table's cell: its text, and how its column is drawn. `tables` lays
/// it out: where its column starts and how wide it is, characters, and
/// its text in lines of that width.
#[derive(Clone, Default)]
struct Cell {
    text: String,
    /// Drawn dim: what describes the row, not what it is.
    dim: bool,
    /// Drawn at its column's right: a number.
    right: bool,
    /// The column that takes the width the others leave: one a table.
    flex: bool,
    at: usize,
    width: usize,
    lines: Vec<String>,
}
fn cell(text: impl Into<String>) -> Cell {
    Cell { text: text.into(), ..Cell::default() }
}
impl Cell {
    fn dim(self) -> Cell {
        Cell { dim: true, ..self }
    }
    fn right(self) -> Cell {
        Cell { right: true, ..self }
    }
    fn flex(self) -> Cell {
        Cell { flex: true, ..self }
    }
}
impl Row {
    fn with(mut self, value: impl Into<String>, unit: impl Into<String>) -> Row {
        self.value = value.into();
        self.unit = unit.into();
        self
    }
    fn switch(self, on: bool) -> Row {
        Row { switch: Some(on), ..self.with(if on { "on" } else { "off" }, "") }
    }
    fn staged(mut self, staged: bool) -> Row {
        self.staged = staged;
        self
    }
    /// A table's row is known by its first cell's text.
    fn labelled(mut self) -> Row {
        self.label = self.cells.first().map(|c| c.text.clone()).unwrap_or_default();
        self
    }
    /// The row in the player's language, before it is laid out.
    fn said(mut self) -> Row {
        for text in [&mut self.label, &mut self.value, &mut self.unit].into_iter().chain(self.cells.iter_mut().map(|c| &mut c.text)) {
            if let std::borrow::Cow::Owned(said) = lang::say(text) {
                *text = said;
            }
        }
        self
    }
    /// The row as the page tells tests: its label, and its value and
    /// unit after three spaces where it has one; a table's, its cells
    /// two spaces apart.
    fn text(&self) -> String {
        if !self.cells.is_empty() {
            return self.cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("  ");
        }
        match (self.value.is_empty(), self.unit.is_empty()) {
            (true, _) => self.label.clone(),
            (false, true) => format!("{}   {}", self.label, self.value),
            (false, false) => format!("{}   {} {}", self.label, self.value, self.unit),
        }
    }
}
/// The menu's fields as the session's settings are (`settings`): each
/// number as it is, so that a field left alone is the setting unchanged.
/// What is staged: the screens whose changes Resume will apply, each
/// once.
/// The pad that flies, by its name, or else the last one to have
/// changed; none.
fn gamepad_name(app: &App) -> String {
    let flying = app.pads.pad.as_ref().map(|pad| pad.index);
    app.raw_pads
        .iter()
        .find(|pad| Some(pad.index) == flying)
        .or_else(|| app.raw_pads.iter().max_by(|a, b| a.timestamp.total_cmp(&b.timestamp)))
        .map_or_else(|| "none".into(), |pad| match usb_ids(&pad.id) {
            // The pad's USB vendor and product, and the layout the browser
            // reports it in: 045E 0B13 · STANDARD.
            Some((vendor, product)) => {
                let mapping = if pad.mapping.is_empty() { "unmapped" } else { pad.mapping.as_str() };
                format!("{vendor} {product} · {mapping}")
            }
            None => input::gamepad::name(&pad.id).to_string(),
        })
}
/// A pad's USB vendor and product ids, from the browser's description of
/// it: Chrome's "… (STANDARD GAMEPAD Vendor: 045e Product: 0b13)",
/// Firefox's "045e-0b13-…".
fn usb_ids(id: &str) -> Option<(String, String)> {
    let hex = |s: &str| s.len() == 4 && s.chars().all(|c| c.is_ascii_hexdigit());
    let after = |key: &str| id.split_once(key).map(|(_, rest)| rest.trim_start().chars().take(4).collect::<String>());
    match (after("Vendor:"), after("Product:")) {
        (Some(v), Some(p)) if hex(&v) && hex(&p) => Some((v, p)),
        _ => {
            let mut parts = id.splitn(3, '-');
            match (parts.next(), parts.next()) {
                (Some(v), Some(p)) if hex(v) && hex(p) => Some((v.to_string(), p.to_string())),
                _ => None,
            }
        }
    }
}
fn staged_screens(app: &App, d: &Draft) -> Vec<Screen> {
    let (now, _) = fields_now(app);
    let differs = |keys: &[&str]| keys.iter().any(|k| field(d, k) != now.get(*k).cloned().unwrap_or_default());
    let mut out = Vec::new();
    // The mode is a row of the menu's own.
    if d.mode != app.start.settings.mode {
        out.push(Screen::Root);
    }
    if d.entry != app.entry || d.base.description.fitted != app.base.description.fitted {
        out.push(Screen::Aircraft);
    }
    if d.airport.is_some() || differs(&["airport-code"]) {
        out.push(Screen::Airport);
    }
    if differs(&["wind-from", "wind-speed", "temperature", "pressure", "visibility", "aerosol", "haze-height", "clouds", "marine", "turbulence"]) {
        out.push(Screen::Weather);
    }
    if differs(&["date", "time"]) {
        out.push(Screen::Time);
    }
    let loads: Vec<String> = now.keys().filter(|k| k.starts_with("load-")).cloned().collect();
    if d.entry == app.entry && loads.iter().any(|k| field(d, k) != now[k]) {
        out.push(Screen::Loading);
    }
    out
}
/// The menu's fields as the flight is now, and which loads are shown
/// (`load_fields`).
fn fields_now(app: &App) -> (HashMap<String, String>, Vec<String>) {
    let s = &app.start.settings;
    let (date, time) = menus::fields_for(app.flight.utc);
    let mut fields: HashMap<String, String> = [
        ("date", date),
        ("time", time),
        ("airport-code", app.code.clone()),
        ("wind-from", s.wind.0.to_string()),
        ("wind-speed", s.wind.1.to_string()),
        ("temperature", s.temperature.to_string()),
        ("pressure", s.pressure.to_string()),
        ("visibility", s.visibility.to_string()),
        ("aerosol", s.aerosol.id().into()),
        ("haze-height", s.haze_height.to_string()),
        ("clouds", s.weather().clouds.layers_text()),
        ("marine", s.marine.map_or("none".into(), |m| format!("{},{}", m.inversion, m.thickness))),
        ("turbulence", s.turbulence.id().into()),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v))
    .collect();
    let mut shown = load_fields(&app.base, s.load.as_deref(), &mut fields);
    // The tanks as they are, not as they were filled.
    if let Some(l) = &app.base.description.loading {
        let loads = crate::current_loads(app);
        for (tank, _) in app.aircraft.tanks.iter().zip(app.flight.state.used).filter(|&(_, used)| used > 0.0) {
            shown[tank.station] = tenths(l, tank.station, loads[tank.station]);
            fields.insert(format!("load-{}", tank.station), shown[tank.station].clone());
        }
    }
    (fields, shown)
}
fn draft(app: &App) -> Draft {
    let s = &app.start.settings;
    let (fields, shown) = fields_now(app);
    let loads = crate::current_loads(app);
    Draft {
        entry: app.entry,
        base: app.base.clone(),
        fields,
        loads,
        shown,
        clouds: s.weather().clouds.layers_text(),
        airport: None,
        based: false,
        restart: false,
        aircraft_restart: false,
        there: None,
        lesson: None,
        utc: app.flight.utc,
        mode: s.mode,
    }
}
/// Fills the load fields with the settings' loads, `load`, or the
/// aircraft's reference loading in tenths of its units, and says what
/// they were filled with.
fn load_fields(
    base: &sim::Aircraft,
    load: Option<&[f64]>,
    fields: &mut HashMap<String, String>,
) -> Vec<String> {
    let shown = match (&base.description.loading, load) {
        (Some(l), Some(load)) => sim::loading::split(l, load).unwrap_or_default().iter().map(f64::to_string).collect(),
        (Some(l), None) => reference(l),
        (None, _) => Vec::new(),
    };
    for (i, text) in shown.iter().enumerate() {
        fields.insert(format!("load-{i}"), text.clone());
    }
    shown
}
/// The reference loading as the load fields show it: tenths of each
/// station's unit.
fn reference(l: &sim::loading::Loading) -> Vec<String> {
    l.reference
        .iter()
        .enumerate()
        .map(|(i, &kg)| tenths(l, i, kg))
        .collect()
}
/// A load at station `i`, kg, in tenths of the station's unit.
fn tenths(l: &sim::loading::Loading, i: usize, kg: f64) -> String {
    ((kg / crate::settings::per(l, i) * 10.0).round() / 10.0).to_string()
}
/// Whether a load field was changed.
fn reloaded(d: &Draft) -> bool {
    let stations = d.base.description.loading.as_ref().map_or(0, |l| l.stations.len());
    (0..stations).any(|i| Some(&field(d, &format!("load-{i}"))) != d.shown.get(i))
}
pub(crate) fn open(app: &mut App, screen: Screen) {
    if app.pause.is_none() {
        app.flight.reset_menu_input();
        app.renderer.reset_ui_capture();
        app.pause = Some(State {
            screen,
            focus: HashMap::new(),
            top: HashMap::new(),
            press: None,
            draft: draft(app),
            edit: None,
            busy: false,
            work: Rc::default(),
            note: String::new(),
            previews: HashMap::new(),
            nearby_airports: None,
            roam: Default::default(),
        });
    } else if let Some(p) = &mut app.pause {
        if !p.busy {
            p.screen = screen;
            p.edit = None;
        }
    }
    // Nearby's list, and the count on Airport's row that opens it.
    if matches!(screen, Screen::NearbyAirports | Screen::Airport) {
        refresh_nearby_airports(app);
    }
    let options = rows(app);
    let p = app.pause.as_mut().unwrap();
    if !options.get(focus(p)).is_some_and(|r| !matches!(r.action, Action::None)) {
        if let Some(first) = options.iter().position(|r| !matches!(r.action, Action::None)) {
            set_focus(p, first);
        }
    }
    app.keys.clear();
    app.rested = None;
    platform::set_body(&app.window, "data-menu", Some(screen.title()));
    if matches!(screen, Screen::Airport | Screen::NearbyAirports) {
        ask_index(app);
    }
    if screen == Screen::Aircraft {
        thumbnails(app);
    }
    publish(app);
}
/// Asks for the index of airports, unless it is there or on its way.
pub(crate) fn ask_index(app: &mut App) {
    if app.index.is_some() || app.index_asked {
        return;
    }
    app.index_asked = true;
    let weak = app.this.clone();
    platform::spawn(async move {
        let result = assets::airports().await;
        if let Some(shared) = weak.upgrade() {
            let mut app = shared.borrow_mut();
            app.index_asked = false;
            match result {
                Ok(index) => {
                    app.index = Some(std::rc::Rc::new(index));
                    if let Some(p) = &mut app.pause {
                        if p.screen == Screen::NearbyAirports {
                            set_focus(p, 0);
                            open(&mut app, Screen::NearbyAirports);
                            return;
                        }
                    }
                    if app.pause.as_ref().is_some_and(|p| p.screen == Screen::Airport) {
                        refresh_nearby_airports(&mut app);
                    }
                    // A code typed before the index came, looked up now.
                    let asked = app.pause.as_ref().is_some_and(|p| p.draft.airport.is_none() && p.edit.is_none() && field(&p.draft, "airport-code") != app.code);
                    if asked {
                        activate(&mut app, Action::Lookup);
                    }
                }
                Err(e) => {
                    if let Some(p) = &mut app.pause {
                        p.note = format!("The simulator cannot load the airport list: {e:?}");
                    }
                }
            }
            app.rested = None;
            publish(&app);
        }
    });
}

fn refresh_nearby_airports(app: &mut App) {
    app.pause.as_mut().unwrap().nearby_airports = app.index.as_ref().map(|index| {
        let position = sim::geodesy::from_ecef(app.flight.state.pos);
        let airports = index.within_radius_nm(position, NEARBY_AIRPORT_RADIUS_NM);
        if airports.is_empty() {
            return vec![row(format!("No airports within {NEARBY_AIRPORT_RADIUS_NM} NM"), Action::None)];
        }
        airports
            .into_iter()
            .map(|(airport, nm)| {
                table_row(
                    Action::NearbyAirport(airport.icao.clone()),
                    vec![cell(airport.icao.clone()), cell(format!("{nm:.1}")).dim().right(), cell(airport.name.clone()).flex()],
                )
            })
            .collect()
    });
}
fn decode_thumbnail(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), platform::Error> {
    if bytes.starts_with(b"RIFF") {
        let mut decoder =
            image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(platform::error)?;
        let (w, h) = decoder.dimensions();
        let mut pixels = vec![
            0;
            decoder
                .output_buffer_size()
                .ok_or_else(|| platform::error("The picture is too large."))?
        ];
        decoder.read_image(&mut pixels).map_err(platform::error)?;
        let rgba = if decoder.has_alpha() {
            pixels
        } else {
            pixels
                .chunks_exact(3)
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect()
        };
        return Ok((w, h, rgba));
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(platform::error)?;
    let mut buffer = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| platform::error("The picture is too large."))?
    ];
    let info = reader.next_frame(&mut buffer).map_err(platform::error)?;
    let mut rgba = Vec::with_capacity(info.width as usize * info.height as usize * 4);
    for p in buffer[..info.buffer_size()].chunks_exact(info.color_type.samples()) {
        match info.color_type {
            png::ColorType::Rgb => rgba.extend([p[0], p[1], p[2], 255]),
            png::ColorType::Rgba => rgba.extend(p),
            png::ColorType::Grayscale => rgba.extend([p[0], p[0], p[0], 255]),
            png::ColorType::GrayscaleAlpha => rgba.extend([p[0], p[0], p[0], p[1]]),
            _ => return Err(platform::error("The program cannot read this picture format.")),
        }
    }
    Ok((info.width, info.height, rgba))
}
fn thumbnails(app: &mut App) {
    let entries = app
        .entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| Some((i, e.preview.clone()?)))
        .collect::<Vec<_>>();
    for (i, path) in entries {
        if app.pause.as_ref().unwrap().previews.contains_key(&i) {
            continue;
        }
        app.pause.as_mut().unwrap().previews.insert(i, None);
        let weak = app.this.clone();
        platform::spawn(async move {
            let result = assets::load_bytes(&path)
                .await
                .and_then(|bytes| decode_thumbnail(&bytes));
            if let Some(shared) = weak.upgrade() {
                let app = &mut *shared.borrow_mut();
                if app.pause.is_none() {
                    return;
                }
                match result {
                    Ok((w, h, rgba)) => {
                        app.renderer.set_ui_image(i as u64, (w, h), &rgba);
                        app.pause.as_mut().unwrap().previews.insert(i, Some((w, h)));
                    }
                    Err(e) => app.pause.as_mut().unwrap().note = format!("The simulator cannot show the picture: {e:?}"),
                }
                app.rested = None;
                publish(app);
            }
        });
    }
}
pub(crate) fn menu(app: &mut App, menu: input::Menu) {
    open(
        app,
        match menu {
            input::Menu::Loading => Screen::Loading,
            input::Menu::Weather => Screen::Weather,
            input::Menu::Aircraft => Screen::Aircraft,
            input::Menu::Airport => Screen::Airport,
            input::Menu::Credits => Screen::Credits,
        },
    );
}
/// The note under the rows. A screen that waits for a file says when there
/// is no connection to bring it.
fn noted<'a>(app: &App, p: &'a State) -> &'a str {
    let waits = p.busy || app.index_asked && matches!(p.screen, Screen::Airport | Screen::NearbyAirports);
    if waits && platform::connection::lost() { "No connection" } else { &p.note }
}

/// Whether the menu works at something that ends later.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn busy(p: &State) -> bool {
    p.busy
}

/// Whether the first menu is open, and nothing in it is being changed.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn at_root(p: &State) -> bool {
    p.screen == Screen::Root && p.edit.is_none()
}

pub(crate) fn back(app: &mut App) {
    if let Some(p) = &mut app.pause {
        if p.busy {
            // Without a connection there is no end to it.
            if platform::connection::lost() {
                p.busy = false;
                p.work = Rc::default();
                p.note.clear();
            }
            return;
        }
        if p.edit.take().is_some() {
            return;
        }
        // A note belongs to the screen it was said on, and the gamepad's
        // to the Controls screen it was asked from.
        p.note.clear();
        app.setup_note = "";
        match p.screen.parent() {
            None => resume(app),
            Some(up) => open(app, up),
        }
    } else {
        open(app, Screen::Root)
    }
}
fn field(d: &Draft, key: &str) -> String {
    d.fields.get(key).cloned().unwrap_or_default()
}
/// Whether a value is being typed on the key grid: its field's row and
/// the grid are then the rows. A date or a time is edited part by part
/// in its row, among the screen's (`editors::parts`).
fn typing(p: &State) -> bool {
    matches!(&p.edit, Some((id, _, _)) if editors::parts(id).is_empty())
}
fn rows(app: &App) -> Vec<Row> {
    let p = app.pause.as_ref().unwrap();
    match &p.edit {
        Some((id, text, _)) if typing(p) => edit_rows(app, id, text),
        _ => screen_rows(app),
    }
}
/// Typing a value: the field's row, by its name, the text typed and,
/// for an airport's code, the airport it finds as it is typed; and the
/// key grid under it (`editors::grid`).
fn edit_rows(app: &App, id: &str, text: &str) -> Vec<Row> {
    let label = screen_rows(app)
        .into_iter()
        .find(|r| matches!(&r.action, Action::Field(f) if f == id))
        .map_or_else(|| id.to_string(), |r| r.label);
    let found = if id == "airport-code" {
        session::index::code(text).and_then(|c| app.index.as_ref()?.airport(&c)).map(|a| a.name.clone()).unwrap_or_default()
    } else {
        String::new()
    };
    let mut rows = vec![row(label, Action::None).with(text, found)];
    rows.extend(editors::grid().into_iter().map(|(key, ..)| {
        row(key.label(), match key {
            editors::Key::Char(c) => Action::Char(c),
            editors::Key::Erase => Action::Erase,
            editors::Key::Done => Action::Done,
        })
        .said()
    }));
    rows
}
fn screen_rows(app: &App) -> Vec<Row> {
    // The gamepad setup takes the keys and the pads on whatever screen is
    // open: its questions are what it shows.
    if let Some(setup) = &app.setup {
        return input::setup::panel(setup, app.saved.contains_key(&setup.id)).lines().map(|s| row(s, Action::None)).collect();
    }
    let p = app.pause.as_ref().unwrap();
    let d = &p.draft;
    let (now, _) = fields_now(app);
    let changed = |id: &str| field(d, id) != now.get(id).cloned().unwrap_or_default();
    // A field: its label, its value (NONE where it is empty) and unit,
    // marked when it is not what the flight has.
    let fields = |list: &[(&str, &str, &str)]| {
        list.iter()
            .map(|(id, label, unit)| {
                // A date or a time being edited part by part, as it is.
                let value = match &p.edit {
                    Some((editing, text, _)) if editing == id => text.clone(),
                    _ => field(d, id),
                };
                let value = if value.is_empty() { "none".to_string() } else if *id == "aerosol" { value.replace('-', " ") } else { value };
                // The marine layer's top and depth, metres: 427 / 300 M.
                let (value, unit) = match value.split_once(',') {
                    Some((top, depth)) if *id == "marine" => (format!("{} / {}", top.trim(), depth.trim()), "M"),
                    _ => (value, *unit),
                };
                row(*label, Action::Field((*id).into())).with(value, unit).staged(changed(id))
            })
            .collect::<Vec<_>>()
    };
    let out = match p.screen {
        Screen::Root => {
            let staged = staged_screens(app, d).len();
            // On a desktop the groups are kept apart by an empty row;
            // with the touch controls the rows are spacing enough.
            let apart = !panel(app).touch;
            let gap = |rows: &mut Vec<Row>| if apart { rows.push(row("", Action::None)) };
            let mut rows = vec![row(if staged == 0 { "Resume".to_string() } else { "Apply changes and resume".to_string() }, Action::Resume)];
            if d.mode == Mode::Combat {
                rows.push(row("New round", Action::Restart(true)));
            }
            gap(&mut rows);
            // Each with what it holds, marked where it is staged.
            let screens = staged_screens(app, d);
            let marked = |s: Screen| screens.contains(&s);
            let (code, runway) = d.airport.as_ref().map_or((app.code.as_str(), app.runway.as_str()), |(c, _, r)| (c.as_str(), r.as_str()));
            let mass = d.base.description.loading.as_ref().map(|l| {
                let b = sim::loading::balance(l, d.base.description.datum, &loads(d));
                format!("{:.0} {}", b.mass / l.units.mass_kg, l.units.mass)
            });
            rows.push(row("Mode", Action::Mode).with(d.mode.name(), "").staged(marked(Screen::Root)));
            if d.mode == Mode::Combat {
                rows.push(row("Enemy fire", Action::EnemyFire).switch(app.start.settings.enemy_fire));
            }
            rows.extend([
                row("Aircraft", Action::Screen(Screen::Aircraft)).with(app.entries[d.entry].icao_type.clone(), "").staged(marked(Screen::Aircraft)),
                row("Airport", Action::Screen(Screen::Airport)).with(format!("{code} {runway}"), "").staged(marked(Screen::Airport)),
                row("Weather", Action::Screen(Screen::Weather))
                    .with(format!("{}° {}", field(d, "wind-from"), field(d, "wind-speed")), "KT")
                    .staged(marked(Screen::Weather)),
                row("Time", Action::Screen(Screen::Time)).with(format!("{}Z", field(d, "time")), "").staged(marked(Screen::Time)),
                row("Weight & balance", Action::Screen(Screen::Loading)).with(mass.unwrap_or_default(), "").staged(marked(Screen::Loading)),
            ]);
            gap(&mut rows);
            // Actions, not settings: each starts the flight again at once,
            // with what is staged, and resumes.
            // Air Combat's is under Resume.
            if d.mode == Mode::Free {
                rows.extend([row("Restart on runway", Action::Restart(false)), row("Restart on final", Action::Restart(true))]);
            }
            for (label, r) in crate::tutorial::rows(app) {
                rows.push(row(label, Action::Tutorial(r)));
            }
            let value = crate::lesson::running(app).map_or_else(|| format!("{}/{}", crate::lesson::done(app).len(), lessons::LESSONS.len()), |n| crate::lesson::name(n).to_string());
            rows.push(row("Fighter lessons", Action::Screen(Screen::Lessons)).with(value, ""));
            if crate::recorded::picks() {
                if crate::recorded::fetched() {
                    rows.push(row("Open ADS-B link", Action::RecordingLink));
                }
                rows.push(row("Open recorded flight", Action::Recording));
            }
            gap(&mut rows);
            rows.push(row("Controls", Action::Screen(Screen::Help)));
            rows.push(row("Sound", Action::Sound).switch(app.audio.on()));
            rows.push(row("Damage", Action::Damage).switch(app.start.settings.damage));
            // Only where it does something: where the page can go full
            // screen and is not yet (`fullscreen`); not natively, nor in
            // the Deck's kiosk, nor on an iPhone.
            if crate::fullscreen::available(&app.window) && !crate::fullscreen::active(&app.window) {
                rows.push(row("Full screen", Action::Fullscreen).switch(false));
            }
            // With the commit the build is of.
            rows.push(row("About", Action::Url(about())).with(platform::commit(), ""));
            rows.push(row("Credits", Action::Screen(Screen::Credits)));
            if staged > 0 {
                gap(&mut rows);
                rows.push(row("Discard changes", Action::Discard).with(staged.to_string(), ""));
            }
            if platform::can_exit(&app.window) {
                gap(&mut rows);
                rows.push(row("Exit", Action::Exit));
            }
            rows
        }
        Screen::Aircraft => app
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                // A row an aircraft: the one flying says so, the one
                // chosen is marked; its type and speeds are beside it
                // (`speeds`).
                let value = if i == app.entry {
                    "flying"
                } else if d.mode == Mode::Combat && !e.has_guns() {
                    "no guns"
                } else {
                    ""
                };
                row(e.name.clone(), Action::Aircraft(i)).with(value, "").staged(i == d.entry && i != app.entry)
            })
            // Under them, what the one chosen is armed with, where it has
            // a choice.
            .chain(armament(app, d).map(|a| {
                row("Armament", Action::Armament).with(a.name.clone(), "").staged(d.entry == app.entry && d.base.description.fitted != app.base.description.fitted)
            }))
            .collect(),
        Screen::Airport => {
            let (airport, chosen) = d
                .airport
                .as_ref()
                .map(|(_, a, r)| (a, r))
                .unwrap_or((&app.airport, &app.runway));
            // The code, with the name it finds.
            // No Find row: a code typed is looked up as it is done
            // (`Action::Done`), or once the index has come.
            let mut r = vec![row("Code", Action::Field("airport-code".into()))
                .with(field(d, "airport-code"), airport.name.clone())
                .staged(changed("airport-code") || d.airport.is_some())];
            // With how many there are, once the index has come.
            let near = p.nearby_airports.as_ref().map(|r| r.iter().filter(|r| matches!(r.action, Action::NearbyAirport(_))).count());
            r.push(row("Nearby", Action::Screen(Screen::NearbyAirports)).with(near.map_or(String::new(), |n| n.to_string()), ""));
            if !panel(app).touch {
                r.push(row("", Action::None));
            }
            // Each end with the head- and crosswind of the wind staged;
            // the end chosen marked.
            let wind = (field(d, "wind-from").parse::<f64>().unwrap_or(0.0), field(d, "wind-speed").parse::<f64>().unwrap_or(0.0));
            for runway in &airport.runways {
                for (i, end) in runway.ends.iter().enumerate() {
                    let other = &runway.ends[1 - i];
                    let heading = bearing((end.lat, end.lon), (other.lat, other.lon));
                    r.push(row(format!("Runway {}", end.id), Action::Runway(end.id.clone()))
                        .with(components(wind, heading), "KT")
                        .staged(&end.id == chosen));
                }
            }
            r
        }
        Screen::NearbyAirports => p.nearby_airports.clone().unwrap_or_else(|| {
            let status = if app.index_asked {
                "Wait for the airport list."
            } else {
                "The airport list is not available."
            };
            vec![row(status, Action::None)]
        }),
        Screen::Weather => {
            // In groups: the wind, the air, the sky, the preset; on a
            // desktop an empty row between them. The temperature's
            // difference from ISA is its unit.
            let w = weather(app, d);
            let isa = format!("°C ISA{:+.0}", w.temperature_offset);
            let apart = !panel(app).touch;
            let mut r: Vec<Row> = Vec::new();
            let mut group = |rows: Vec<Row>| {
                if apart && !r.is_empty() {
                    r.push(row("", Action::None));
                }
                r.extend(rows);
            };
            group(fields(&[("wind-from", "Wind from", "°T"), ("wind-speed", "Wind speed", "KT"), ("turbulence", "Turbulence", "")]));
            group(fields(&[("temperature", "Temperature", isa.as_str()), ("pressure", "Pressure", "HPA")]));
            let mut sky = fields(&[("visibility", "Visibility", "KM")]);
            sky.push(
                row("Haze", Action::Screen(Screen::Haze))
                    .with(field(d, "aerosol").replace('-', " "), "")
                    .staged(changed("aerosol") || changed("haze-height")),
            );
            sky.extend(fields(&[("clouds", "Clouds", ""), ("marine", "Marine layer", "")]));
            group(sky);
            // One picker: the preset the fields are, if any.
            group(vec![row("Preset", Action::Field(PRESET.into())).with(weather_preset(d).map_or("Custom", |p| p.name), "")]);
            r
        }
        Screen::Lessons => {
            let (done, runs) = (crate::lesson::done(app), crate::lesson::running(app));
            let value = |n: usize| if runs == Some(n) { "flying" } else if done.contains(&n) { "done" } else { "" };
            let list = (0..lessons::LESSONS.len()).map(|n| row(crate::lesson::name(n), Action::Lesson(n)).with(value(n), ""));
            list.chain(runs.map(|_| row("End lesson", Action::EndLesson))).collect()
        }
        Screen::Haze => {
            let w = weather(app, d);
            let mut r = fields(&[("aerosol", "Type", ""), ("haze-height", "Height", "M")]);
            r.push(row("Optical depth", Action::None).with(format!("{:.2}", sky::atmosphere::aerosol_optical_depth(&w)), ""));
            r
        }
        Screen::Time => {
            // The sun's height a unit of the time's row; each preset with
            // the time it gives today at the aircraft.
            let utc = time(d).unwrap_or(d.utc);
            let elevation = sky::day::sun_elevation(utc, app.flight.state.pos).to_degrees();
            let sun = format!("Z SUN {elevation:+.0}°");
            let mut r = fields(&[("date", "Date", ""), ("time", "Time", sun.as_str())]);
            for (name, label) in [("dawn", "Dawn"), ("noon", "Noon"), ("dusk", "Dusk"), ("night", "Night")] {
                let at = menus::preset(name, utc, app.flight.state.pos).map_or("none".to_string(), |t| format!("{}Z", menus::fields_for(t).1));
                r.push(row(label, Action::Preset(name)).with(at, ""));
            }
            r
        }
        Screen::Loading => {
            if let Some(l) = &d.base.description.loading {
                let mut r = l
                    .stations
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let id = format!("load-{i}");
                        let unit = s.unit.as_ref().map_or(l.units.mass.as_str(), |(name, _)| name.as_str());
                        // Its limit beside it, where it has one.
                        let per = s.unit.as_ref().map_or(l.units.mass_kg, |(_, per)| *per);
                        let unit = match s.max {
                            Some(m) => format!("/ {:.0} {unit}", m / per),
                            None => unit.to_string(),
                        };
                        // A station with a limit has a meter of how full it is.
                        let meter = s.max.and_then(|m| Some((field(d, &id).parse::<f64>().ok()? / (m / per)) as f32));
                        Row { meter, ..row(s.name.clone(), Action::Field(id.clone())).with(field(d, &id), unit).staged(d.entry == app.entry && changed(&id)) }
                    })
                    .collect::<Vec<_>>();
                let loads = loads(d);
                let b = sim::loading::balance(l, d.base.description.datum, &loads);
                if !panel(app).touch {
                    r.push(row("", Action::None));
                }
                r.push(row("Weight", Action::None).with(format!("{:.0}", b.mass / l.units.mass_kg), l.units.mass.clone()));
                r.push(row("CG", Action::None).with(format!("{:.1}", b.arm / l.units.arm_m), format!("{} AFT OF DATUM", l.units.arm)));
                // One verdict: a station or group over its limit, else
                // the first category the loading is within, else how far
                // it is outside the first (the handbook's order: normal
                // before utility).
                let why = |e: &sim::loading::Envelope| {
                    if b.mass > e.max_mass() {
                        format!("{:.0} {} too heavy", (b.mass - e.max_mass()) / l.units.mass_kg, l.units.mass)
                    } else {
                        let (forward, aft) = e.limits(b.mass);
                        let (off, side) = if b.arm < forward { (forward - b.arm, "forward") } else { (b.arm - aft, "aft") };
                        format!("CG {:.1} {} too far {side}", off / l.units.arm_m, l.units.arm)
                    }
                };
                let over = sim::loading::overloads(l, &loads);
                let within = l.envelopes.iter().find(|e| e.holds(&b));
                let (verdict, warn) = match (over.first(), within, l.envelopes.first()) {
                    (Some(name), ..) => (format!("too heavy: {name}"), true),
                    (None, Some(e), _) => (format!("within {}", e.name), false),
                    (None, None, Some(e)) => (why(e), true),
                    (None, None, None) => (String::new(), false),
                };
                if !verdict.is_empty() {
                    r.push(Row { warn, ..row("Limits", Action::None).with(verdict, "") });
                }
                r
            } else {
                vec![row(
                    "This aircraft has no loading data.",
                    Action::None,
                )]
            }
        }
        Screen::Help => {
            // The pad that flies, live, and its tuning; and the keys.
            vec![
                row("Gamepad", Action::Screen(Screen::Pad)).with(gamepad_name(app), ""),
                row("Keys", Action::Screen(Screen::Keys)),
            ]
        }
        // The pad that flies: the readout is beside the rows (`draw`).
        Screen::Pad => {
            let mut r: Vec<Row> = crate::tune::rows(app)
                .into_iter()
                .map(|(label, knob, value, unit, changed)| match knob {
                    // An axis turned round: a switch, as the menus draw one.
                    crate::tune::Knob::Invert(_) | crate::tune::Knob::Wheel => row(label, Action::Tune(knob)).switch(changed),
                    _ => row(label, Action::Tune(knob)).with(value, unit).staged(changed),
                })
                .collect();
            r.push(row("Set up gamepad", Action::Setup));
            if !app.setup_note.is_empty() {
                r.push(row(app.setup_note, Action::None));
            }
            r
        }
        // What each binding does, then its keys and, with a pad that
        // flies, its pad's.
        Screen::Keys => input::help(crate::air_combat::taught(app), crate::flying_pad(app).map(|pad| &pad.own), app.aircraft.helicopter.is_some())
            .into_iter()
            .map(|b| {
                let (what, rest) = b.split_last().expect("a binding does something");
                let mut cells = vec![cell(what.as_str()).flex()];
                cells.extend(rest.iter().map(|c| cell(c.as_str()).dim()));
                table_row(Action::None, cells)
            })
            .collect(),
        // A row a source, its licence beside it; each opens the source.
        // The crates, one row that opens their list.
        Screen::Credits => {
            let mut r = vec![table_row(Action::Screen(Screen::Source(None)), vec![cell(credits::FONT.0).flex(), cell(credits::FONT.2).dim()])];
            for (i, s) in app.credits.sources.iter().enumerate() {
                r.push(table_row(Action::Screen(Screen::Source(Some(i))), vec![cell(s.name.clone()).flex(), cell(s.licence_short.clone()).dim()]));
            }
            r.push(table_row(Action::Screen(Screen::Crates), vec![cell("Rust crates").flex(), cell(format!("{} ›", app.credits.crates.len())).dim()]));
            r
        }
        Screen::Source(which) => {
            let fact = |what: &str, text: &str, action: Action| table_row(action, vec![cell(what).dim(), cell(text).flex()]);
            match which.map(|i| app.credits.sources.get(i)) {
                None => vec![
                    fact("By", credits::FONT.1, Action::None),
                    fact("Licence", credits::FONT.2, Action::None),
                    fact("Source", credits::FONT.3, Action::Url(credits::FONT.3.into())),
                ],
                Some(None) => Vec::new(),
                Some(Some(s)) => {
                    let mut r = vec![fact("By", &s.provider, Action::None), fact("Licence", &s.licence, Action::None), fact("Used for", &s.used_for, Action::None)];
                    if let Some(changes) = &s.changes {
                        r.push(fact("Changes", changes, Action::None));
                    }
                    if let Some(credit) = &s.attribution {
                        r.push(fact("Credit", credit, s.attribution_url.clone().map_or(Action::None, Action::Url)));
                    }
                    r.push(fact("Source", &s.url, Action::Url(s.url.clone())));
                    if let Some(url) = &s.licence_url {
                        r.push(fact("Terms", url, Action::Url(url.clone())));
                    }
                    r
                }
            }
        }
        Screen::Crates => app
            .credits
            .crates
            .iter()
            .map(|c| table_row(Action::None, vec![cell(c.name.clone()).flex(), cell(c.version.clone()).dim(), cell(c.licence.clone()).dim()]))
            .collect(),
    };
    // No Back row: Esc, B, the touch controls' BACK and the crumb go
    // back.
    // (The edit grid returned above.)
    let width = line_chars(app, row_width(app, p));
    let most = row_lines(app);
    tables(out.into_iter().map(Row::said).collect(), width, most).into_iter().flat_map(|r| split(r, width, most)).collect()
}
fn loads(d: &Draft) -> sim::loading::Loads {
    let Some(l) = &d.base.description.loading else {
        return d.loads;
    };
    let fields = (0..l.stations.len())
        .map(|i| field(d, &format!("load-{i}")))
        .collect::<Vec<_>>();
    let parsed = menus::read_loads(l, &fields);
    std::array::from_fn(|i| {
        if i < fields.len() && d.shown.get(i) != Some(&fields[i]) {
            parsed[i]
        } else {
            d.loads[i]
        }
    })
}
fn time(d: &Draft) -> Option<f64> {
    let date = field(d, "date");
    let time = field(d, "time");
    if menus::fields_for(d.utc) == (date.clone(), time.clone()) {
        Some(d.utc)
    } else {
        menus::read_time(&date, &time)
    }
}
/// The weather the draft stages.
fn weather(app: &App, d: &Draft) -> sim::atmosphere::Weather {
    staged(app, d, app.flight.utc).weather()
}
fn activate(app: &mut App, action: Action) {
    if app.pause.as_ref().is_none_or(|p| p.busy) {
        return;
    }
    match action {
        Action::Screen(s) => {
            app.pause.as_mut().unwrap().note.clear();
            open(app, s)
        }
        Action::Setup => crate::set_up_pad(app),
        Action::Tune(knob) => crate::tune::choose(app, knob),
        Action::Url(url) => {
            if let Err(e) = platform::open_url(&app.window, &url) {
                app.pause.as_mut().unwrap().note = format!("The link did not open: {e:?}");
            }
        }
        Action::Exit => platform::exit(&app.window),
        Action::Sound => crate::toggle_sound(app),
        Action::Damage => crate::toggle_damage(app),
        Action::Fullscreen => crate::fullscreen::toggle(app),
        Action::Resume => resume(app),
        Action::Mode => turn_mode(app),
        Action::EnemyFire => {
            app.start.settings.enemy_fire ^= true;
            crate::remember(app, &[]);
        }
        Action::Armament => turn_armament(app, true),
        Action::Discard => {
            let d = draft(app);
            let p = app.pause.as_mut().unwrap();
            p.draft = d;
            p.note.clear();
        }
        // A picker steps on; a date or a time is edited part by part,
        // from its first; anything else is typed, on the grid from A.
        Action::Field(id) if picked(&id) => pick(app, &id, true),
        Action::Field(id) => {
            let p = app.pause.as_mut().unwrap();
            let start = if editors::parts(&id).is_empty() { 1 } else { 0 };
            p.edit = Some((id.clone(), field(&p.draft, &id), start));
        }
        Action::Done => {
            let p = app.pause.as_mut().unwrap();
            let mut airport = false;
            if let Some((id, mut text, _)) = p.edit.take() {
                airport = id == "airport-code";
                // Another language can write a decimal with a comma. The two
                // numbers of a marine layer have one between them.
                if lang::code().is_some() && id != "marine" {
                    text = text.replace(',', ".");
                }
                p.draft.fields.insert(id, text);
            }
            if airport {
                activate(app, Action::Lookup);
            }
        }
        Action::Char(c) => {
            if let Some((_, text, _)) = &mut app.pause.as_mut().unwrap().edit {
                text.push(c)
            }
        }
        Action::Erase => {
            if let Some((_, text, _)) = &mut app.pause.as_mut().unwrap().edit {
                text.pop();
            }
        }
        Action::Aircraft(entry) => {
            let p = app.pause.as_mut().unwrap();
            p.draft.aircraft_restart = true;
            if p.draft.entry == entry {
                publish(app);
                return;
            }
            p.busy = true;
            p.note = "Wait for the aircraft data.".into();
            let work = p.work.clone();
            let weak = app.this.clone();
            let path = app.entries[entry].flight.clone();
            let unindexed = app.index.is_none() && app.entries[entry].home.is_some();
            // The one flying keeps the armament it carries.
            let armament = if entry == app.entry { app.start.settings.armament.clone() } else { None };
            let mode = p.draft.mode;
            platform::spawn(async move {
                let result = assets::load_text(&path)
                    .await
                    .and_then(|s| sim::Aircraft::from_json(&s).and_then(|ac| crate::settings::Settings { armament, mode, ..Default::default() }.armed(&ac)).map_err(platform::error));
                let index = if unindexed { Some(assets::airports().await) } else { None };
                if let Some(shared) = weak.upgrade() {
                    let mut app = shared.borrow_mut();
                    let result = match index {
                        Some(Err(e)) => Err(e),
                        Some(Ok(index)) => {
                            app.index = Some(Rc::new(index));
                            result
                        }
                        None => result,
                    };
                    if let Some(p) = app.pause.as_mut().filter(|p| Rc::ptr_eq(&p.work, &work)) {
                        p.busy = false;
                        match result {
                            Ok(base) => {
                                p.draft.entry = entry;
                                p.draft.loads = base
                                    .description
                                    .loading
                                    .as_ref()
                                    .map_or([0.0; sim::loading::MAX_STATIONS], |l| {
                                        sim::loading::loads(&l.reference)
                                    });
                                p.draft.shown = load_fields(&base, None, &mut p.draft.fields);
                                p.draft.base = base;
                                p.note.clear();
                                stage_home(&mut app);
                            }
                            Err(e) => p.note = format!("{e:?}"),
                        }
                    }
                }
            });
        }
        Action::Lookup | Action::NearbyAirport(_) => {
            let wind = weather(app, &app.pause.as_ref().unwrap().draft).wind;
            let p = app.pause.as_mut().unwrap();
            if let Action::NearbyAirport(code) = &action {
                p.draft.fields.insert("airport-code".into(), code.clone());
            }
            let code = session::index::code(&field(&p.draft, "airport-code"));
            (p.draft.airport, p.draft.based) = (None, false);
            match (code, app.index.as_ref()) {
                (Some(code), Some(index)) => match index.airport(&code) {
                    Some(a) => {
                        let end = a
                            .into_wind(wind)
                            .map(|e| e.id.clone())
                            .unwrap_or_default();
                        p.note.clear();
                        p.draft.airport = Some((code, a, end));
                    }
                    None => p.note = "The simulator does not have this airport.".into(),
                },
                (None, _) => p.note = "Enter a code of four letters.".into(),
                _ if app.index_asked => p.note = "Wait for the airport list.".into(),
                _ => p.note = "The airport list is not available.".into(),
            }
            if matches!(action, Action::NearbyAirport(_)) {
                open(app, Screen::Airport);
                return;
            }
        }
        Action::Runway(end) => {
            let p = app.pause.as_mut().unwrap();
            p.draft.based = false;
            if let Some((_, _, chosen)) = &mut p.draft.airport {
                *chosen = end;
            } else {
                p.draft.airport = Some((app.code.clone(), app.airport.clone(), end));
            }
            p.note.clear();
        }
        Action::Preset(name) => {
            let p = app.pause.as_mut().unwrap();
            let utc = time(&p.draft).unwrap_or(p.draft.utc);
            if let Some(t) = menus::preset(name, utc, app.flight.state.pos) {
                p.draft.utc = t;
                let (d, t) = menus::fields_for(t);
                p.draft.fields.insert("date".into(), d);
                p.draft.fields.insert("time".into(), t);
            } else {
                p.note = format!("There is no {name} on this day.");
            }
        }
        Action::Recording => crate::recorded::pick(app),
        Action::RecordingLink => crate::recorded::paste(app),
        Action::Tutorial(r) => {
            crate::tutorial::activate(app, r);
            close(app);
            return;
        }
        Action::Lesson(n) => {
            app.pause.as_mut().unwrap().draft.lesson = Some(n);
            fly(app, Mode::Combat);
            return resume(app);
        }
        Action::EndLesson => {
            fly(app, Mode::Free);
            return resume(app);
        }
        Action::Restart(air) => {
            // At once: with what else is staged, and the flight resumes.
            let p = app.pause.as_mut().unwrap();
            p.draft.restart = true;
            p.draft.fields.insert("start-air".into(), air.to_string());
            return resume(app);
        }
        Action::None => {}
    }
    app.rested = None;
    publish(app);
}
/// The session's settings as the draft changes them: each field that
/// reads as a value sets it (clamped as the address's is), one that
/// does not leaves it as it was; `utc` is the time resumed at.
fn staged(app: &App, d: &Draft, utc: f64) -> crate::settings::Settings {
    use crate::settings as s;
    let mut out = app.start.settings.clone();
    out.mode = d.mode;
    if let Some(n) = d.lesson {
        out.lesson = Some(lessons::LESSONS[n].id.into());
    }
    let number = |key: &str| field(d, key).trim().parse::<f64>().ok().filter(|v| v.is_finite());
    let changed = d.entry != app.entry;
    if changed || d.aircraft_restart {
        out.aircraft = Some(app.entries[d.entry].id.clone());
    }
    if let Some((code, _, end)) = d.airport.as_ref().filter(|_| !d.based) {
        out.airport = Some(code.clone());
        out.runway = Some(end.clone());
    }
    if utc != app.flight.utc {
        let day = (utc / sky::time::DAY).floor();
        out.date = Some(sky::time::civil_from_days(day as i64));
        out.time = Some(utc - day * sky::time::DAY);
    }
    out.wind = (number("wind-from").unwrap_or(out.wind.0), number("wind-speed").map_or(out.wind.1, |v| v.max(0.0)));
    out.temperature = number("temperature").map_or(out.temperature, |v| v.clamp(s::TEMPERATURE.0, s::TEMPERATURE.1));
    out.pressure = number("pressure").map_or(out.pressure, |v| v.clamp(s::PRESSURE.0, s::PRESSURE.1));
    out.visibility = number("visibility").map_or(out.visibility, |v| v.clamp(s::MIN_VISIBILITY, s::MAX_VISIBILITY));
    out.haze_height = number("haze-height").map_or(out.haze_height, |v| v.clamp(s::MIN_HAZE_HEIGHT, s::MAX_HAZE_HEIGHT));
    out.aerosol = sim::atmosphere::AerosolKind::from_id(field(d, "aerosol").trim()).unwrap_or(out.aerosol);
    // Left as filled, the groups as the settings have them: a top the
    // field shows in hundreds of feet would round a kind's own depth.
    if field(d, "clouds") != d.clouds {
        out.clouds = s::clouds(&field(d, "clouds")).unwrap_or(out.clouds);
    }
    out.marine = match field(d, "marine").trim() {
        "" | "none" => None,
        text => s::marine(text).or(out.marine),
    };
    out.turbulence = sim::atmosphere::Turbulence::from_id(&field(d, "turbulence")).unwrap_or(out.turbulence);
    if changed {
        out.load = None;
    }
    // The usual one is no setting.
    let usual = out.usual(&d.base.description.armaments);
    out.armament = d.base.description.fitted.filter(|&i| Some(i) != usual).map(|i| d.base.description.armaments[i].id.clone());
    if let Some(l) = &d.base.description.loading {
        let texts: Vec<String> = (0..l.stations.len()).map(|i| field(d, &format!("load-{i}"))).collect();
        if texts != d.shown {
            let values: Vec<f64> = texts
                .iter()
                .map(|t| t.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0))
                .collect();
            let printed: Vec<String> = values.iter().map(f64::to_string).collect();
            out.load = (printed != reference(l)).then_some(values);
        }
    }
    out
}
/// Says a few words under the menu.
#[cfg(target_arch = "wasm32")]
pub(crate) fn note(app: &mut App, words: String) {
    if let Some(p) = &mut app.pause {
        p.note = words;
    }
    publish(app);
}

/// The fighter lessons, one of them in focus.
pub(crate) fn open_lessons(app: &mut App, lesson: usize) {
    open(app, Screen::Lessons);
    if let Some(p) = &mut app.pause {
        set_focus(p, lesson);
    }
    app.rested = None;
    publish(app);
}

/// Air Combat asked for in an aircraft without guns: the screen where
/// another is chosen, and why.
pub(crate) fn unarmed(app: &mut App) {
    open(app, Screen::Aircraft);
    if let Some(p) = &mut app.pause {
        p.draft.mode = Mode::Combat;
        p.note = "Select an aircraft with guns.".into();
        // The first that has them in focus.
        if let Some(i) = app.entries.iter().position(|e| e.has_guns()) {
            set_focus(p, i);
        }
    }
    app.rested = None;
    publish(app);
}

/// The armament the aircraft chosen carries, of more than one.
fn armament<'a>(app: &'a App, d: &Draft) -> Option<&'a assets::Choice> {
    let all = &app.entries[d.entry].armaments;
    all.get(d.base.description.fitted?).filter(|_| all.len() > 1)
}

/// The armament's row: the next of the aircraft's, or the one before.
fn turn_armament(app: &mut App, up: bool) {
    let d = &mut app.pause.as_mut().unwrap().draft;
    let count = d.base.description.armaments.len();
    if let Some(i) = d.base.description.fitted {
        // In Air Combat those without guns are passed over.
        let fits = |i: &usize| d.mode != Mode::Combat || d.base.description.armaments[*i].guns.is_some();
        let next = (1..=count).map(|n| (i + if up { n } else { count - n }) % count).find(fits);
        d.base = d.base.armed(next.or(Some(i)));
    }
}

/// Stages the airport of the aircraft staged, unless the player has chosen
/// an airport or a runway.
fn stage_home(app: &mut App) {
    let wind = weather(app, &app.pause.as_ref().unwrap().draft).wind;
    let p = app.pause.as_mut().unwrap();
    let (s, d) = (&app.start.settings, &mut p.draft);
    let typed = field(d, "airport-code") != app.code;
    if s.airport.is_some() || s.runway.is_some() || !d.based && (d.airport.is_some() || typed) {
        return;
    }
    let home = match app.entries[d.entry].home.as_deref() {
        None => Some((crate::start::HOME.to_string(), app.home.clone(), crate::start::RUNWAY.to_string())),
        Some(code) => app.index.as_ref().and_then(|index| index.airport(code)).and_then(|a| {
            let end = a.into_wind(wind)?.id.clone();
            Some((code.to_string(), a, end))
        }),
    };
    d.airport = home.filter(|(code, ..)| *code != app.code);
    d.based = d.airport.is_some();
    d.fields.insert("airport-code".into(), d.airport.as_ref().map_or(&app.code, |(code, ..)| code).clone());
}

/// The mode's row: the other mode.
fn turn_mode(app: &mut App) {
    let p = app.pause.as_mut().unwrap();
    let at = Mode::ALL.iter().position(|&m| m == p.draft.mode).unwrap_or(0);
    let next = Mode::ALL[(at + 1) % Mode::ALL.len()];
    p.draft.lesson = None;
    p.note.clear();
    let armed = app.entries[p.draft.entry].has_guns();
    fly(app, next);
    if next == Mode::Combat && !armed {
        unarmed(app);
    }
}

/// Stages a mode. An aircraft whose usual armament has no guns takes them up
/// for Air Combat, and lays them down after it.
fn fly(app: &mut App, mode: Mode) {
    let p = app.pause.as_mut().unwrap();
    // New round comes or goes above the row in use, which stays in use.
    if let Some(at) = p.focus.get_mut(&Screen::Root).filter(|at| **at > 0 && p.draft.mode != mode) {
        *at = if mode == Mode::Combat { *at + 1 } else { *at - 1 };
    }
    p.draft.mode = mode;
    let all = &p.draft.base.description.armaments;
    if all.first().is_some_and(|a| a.guns.is_none()) {
        let settings = crate::settings::Settings { mode: p.draft.mode, ..Default::default() };
        p.draft.base = p.draft.base.armed(settings.usual(all));
    }
}

fn resume(app: &mut App) {
    let Some(p) = &mut app.pause else { return };
    if p.busy {
        return;
    }
    if p.draft.mode == Mode::Combat && !app.entries[p.draft.entry].has_guns() {
        return unarmed(app);
    }
    p.busy = true;
    p.note = "Wait until the simulator applies the changes.".into();
    let d = p.draft.clone();
    let work = p.work.clone();
    let weak = app.this.clone();
    let changed = d.entry != app.entry;
    let paths = (
        app.entries[d.entry].flight.clone(),
        app.entries[d.entry].model.clone(),
    );
    let terrain = app.terrain.clone();
    let original_code = app.code.clone();
    platform::spawn(async move {
        let prepared: Result<_, platform::Error> = async {
            let expected = d
                .airport
                .as_ref()
                .map_or(original_code.as_str(), |(code, _, _)| code.as_str());
            if session::index::code(&field(&d, "airport-code")).as_deref() != Some(expected) {
                return Err(platform::error("Select an airport."));
            }
            let replacement = if changed {
                let (text, model) = futures_util::future::try_join(
                    assets::load_text(&paths.0),
                    // Decoded on another thread, where there is one: it
                    // takes the time of several frames.
                    assets::load_decoded(&paths.1, |file| model::load(&file)),
                )
                .await?;
                Some((text, model))
            } else {
                None
            };
            if let Some([lat, lon]) = d.there {
                crate::tiles::load_at(&terrain, lat, lon).await?;
            }
            if let Some((_, a, end)) = &d.airport {
                let site = a
                    .takeoff(end)
                    .ok_or_else(|| platform::error("This airport does not have this runway."))?;
                let start = site.start();
                crate::tiles::load_at(&terrain, start.lat.to_degrees(), start.lon.to_degrees())
                    .await?;
            }
            Ok(replacement)
        }
        .await;
        let Some(shared) = weak.upgrade() else { return };
        let app = &mut *shared.borrow_mut();
        if !app.pause.as_ref().is_some_and(|p| Rc::ptr_eq(&p.work, &work)) {
            return;
        }
        let result = (|| -> Result<(), platform::Error> {
            let replacement = prepared?;
            let utc = time(&d).ok_or_else(|| platform::error("Enter a correct date and time in UTC."))?;
            // A time set is set to the second, as the address says it.
            let utc = if utc != app.flight.utc { utc.round() } else { utc };
            let before = app.start.settings.clone();
            let settings = staged(app, &d, utc);
            let loads = settings.loads(d.base.description.loading.as_ref()).map_err(platform::error)?;
            // In a tutorial the weather is its own unless set here, and
            // another aircraft, airport or mode ends it.
            let leaves = app.tutorial.is_some() && (changed || d.airport.is_some() || settings.mode != before.mode);
            // A lesson chosen begins, and the one that runs starts again in
            // what is new; another mode ends it.
            let ends = settings.lesson.is_some() && settings.mode != Mode::Combat;
            let w = if leaves || ends || settings.weather() != before.weather() { settings.weather() } else { app.flight.weather };
            let armed = d.base.description.fitted != app.base.description.fitted;
            if let Some((text, model)) = replacement {
                let base = d.base.clone();
                let model = crate::breaking::breakable(model, &base);
                app.renderer.set_model(&model).map_err(platform::error)?;
                app.audio.set_aircraft(&base, &text);
                app.visual = Visual::new(model, &base);
                app.aircraft = base;
                app.entry = d.entry;
            }
            app.start.settings = settings;
            // An aircraft's own airport is for its next start on a runway,
            // if this flight starts at a place.
            let stays = d.based && app.start.place.is_some() && !leaves && !d.restart;
            // Another place, time, aircraft or mode ends a recorded flight.
            let recorded = if changed || d.there.is_some() || (d.airport.is_some() && !stays) || d.restart || utc != app.flight.utc || app.start.settings.mode != before.mode { crate::recorded::leave(app) } else { &[] };
            if leaves {
                crate::tutorial::leave(app, d.airport.is_some());
            }
            app.base = d.base.clone();
            if changed || armed || reloaded(&d) || app.start.settings.load != before.load {
                let used = app.flight.state.used;
                crate::set_loads(app, loads);
                if !changed && !reloaded(&d) {
                    app.flight.state.used = used;
                }
            }
            // Air Combat chosen begins a round; left, the flight goes on, with
            // the lights that a round puts out.
            let round = crate::air_combat::plays(app);
            if !round && app.combat.take().is_some() {
                app.flight.lights = session::flight::Switches::default();
            }
            if ends {
                crate::lesson::leave(app);
            }
            let reposition = (round && app.combat.is_none()) || d.airport.is_some() || changed || d.restart || d.aircraft_restart || d.there.is_some() || d.lesson.is_some();
            if let Some((code, airport, end)) = d.airport.clone() {
                app.site = airport.takeoff(&end).unwrap();
                app.code = code;
                app.airport = airport;
                app.runway = end;
                if !stays {
                    app.start.place = None;
                    app.start.agl = 0.0;
                    app.start.heading = None;
                }
            }
            // A flight that stands still has no seconds for the air to change over.
            app.flight = if app.still { crate::flight::Flight { weather: w, utc, ..app.flight } } else { session::flight::in_weather(&app.flight, w, utc) };
            app.flight.paused = false;
            if reposition {
                // One that has not arrived yet goes on from where it was.
                if let (Some(_), Some(crate::Placing::There { before, .. })) = (d.there, app.placing) {
                    app.flight = session::flight::in_weather(&before, w, utc);
                    app.flight.paused = false;
                }
                let placing = if round {
                    crate::Placing::Round
                } else if let Some([lat, lon]) = d.there {
                    // What an aircraft has used and lost is not another's.
                    if changed {
                        let state = sim::State { used: Default::default(), damage: Default::default(), ..app.flight.state };
                        app.flight = crate::flight::Flight { state, controls: Default::default(), autopilot: Default::default(), autothrottle: Default::default(), ..app.flight };
                    }
                    crate::Placing::There { lat, lon, before: app.flight }
                } else if (stays || d.airport.is_none()) && d.aircraft_restart && !d.restart {
                    crate::Placing::Start
                } else if field(&d, "start-air") == "true" {
                    crate::Placing::Runway(session::flight::Runway::Final)
                } else {
                    crate::Placing::Runway(session::flight::Runway::LinedUp)
                };
                crate::lesson::starting(app);
                crate::place_for_now(app, placing);
            }
            app.renderer
                .set_atmosphere(&crate::render_atmosphere(&app.atmosphere, &app.flight.weather));
            app.renderer
                .set_stars(&crate::render_stars(&app.stars, app.flight.utc));
            // The address says the session (`settings`); a new airport's
            // start is its runway's, not the place the address had.
            let dropped: &[&str] = if (d.airport.is_some() && !stays) || leaves { &crate::tutorial::PLACE } else { &[] };
            crate::remember(app, &[dropped, recorded].concat());
            app.flight.reset_menu_input();
            app.pause = None;
            app.setup_note = "";
            app.keys.clear();
            platform::set_body(&app.window, "data-menu", None);
            crate::repicture(app);
            publish(app);
            crate::resume::save(app);
            Ok(())
        })();
        if let Err(e) = result {
            if let Some(p) = &mut app.pause {
                p.busy = false;
                p.draft.there = None;
                p.note = format!("The flight did not resume: {e:?}");
            }
        }
    });
}

/// Where the player has the map: the place in its middle, degrees, and its
/// width, nautical miles.
pub(crate) fn roamed(app: &App) -> (Option<[f64; 2]>, f64) {
    app.pause.as_ref().map_or((None, crate::map::WIDTH_NM), |p| (p.roam.at, p.roam.width_nm))
}

/// The place that is marked on the map, degrees.
pub(crate) fn marked(app: &App) -> Option<[f64; 2]> {
    app.pause.as_ref().and_then(|p| p.roam.marker)
}

/// Whether the menu would resume into a round of Air Combat.
pub(crate) fn stages_combat(app: &App) -> bool {
    app.pause.as_ref().is_some_and(|p| p.draft.mode == Mode::Combat)
}

/// Resumes with the flight taken where the map says, and with what else is
/// staged: into the air there, or to the start of a runway as the Airport
/// screen starts one.
pub(crate) fn fly_to(app: &mut App, to: crate::roam::To) {
    let airport = match &to {
        crate::roam::To::Air(_) => None,
        crate::roam::To::Runway(code, _) => app.index.as_ref().and_then(|index| index.airport(code)),
    };
    let d = &mut app.pause.as_mut().unwrap().draft;
    d.there = None;
    match (to, airport) {
        (crate::roam::To::Air(place), _) => d.there = Some(place),
        (crate::roam::To::Runway(code, end), Some(airport)) => {
            d.fields.insert("airport-code".into(), code.clone());
            d.fields.insert("start-air".into(), "false".into());
            (d.airport, d.based, d.restart) = (Some((code, airport, end)), false, true);
        }
        _ => return,
    }
    resume(app);
    // Refused at once: the next resume goes nowhere.
    if let Some(p) = app.pause.as_mut().filter(|p| !p.busy) {
        p.draft.there = None;
    }
}

/// The menu closed, nothing staged applied, and the flight resumed: as
/// a tutorial row does.
fn close(app: &mut App) {
    app.flight.reset_menu_input();
    app.flight.paused = false;
    app.pause = None;
    app.setup_note = "";
    app.keys.clear();
    platform::set_body(&app.window, "data-menu", None);
    crate::repicture(app);
    publish(app);
}

/// The row focused: a key of the grid while typing; else the screen's
/// row (a date's or time's part edited is the edit's own).
fn focus(p: &State) -> usize {
    match &p.edit {
        Some((_, _, i)) if typing(p) => *i,
        _ => *p.focus.get(&p.screen).unwrap_or(&0),
    }
}
fn set_focus(p: &mut State, i: usize) {
    let typing = typing(p);
    match &mut p.edit {
        Some((_, _, focus)) if typing => *focus = i,
        _ => {
            p.focus.insert(p.screen, i);
        }
    }
}
/// Up or down to the next row that does something; on a screen of
/// rows that only say something (the keys, the crates), to the next
/// row, so that the list can be read through: there is no Back row to
/// scroll to.
fn move_focus(app: &mut App, delta: isize) {
    let options = rows(app);
    let p = app.pause.as_mut().unwrap();
    let read = options.iter().all(|r| matches!(r.action, Action::None));
    let stop = |r: &Row| if read { !r.text().is_empty() } else { !matches!(r.action, Action::None) };
    for step in 1..=options.len() {
        let i = (focus(p) as isize + step as isize * delta).rem_euclid(options.len() as isize) as usize;
        if stop(&options[i]) {
            set_focus(p, i);
            break;
        }
    }
}
/// A step on the key grid (the field's row, first, is not a key), or,
/// editing a date or a time, to the part before or after, or the part
/// stepped up or down.
fn edit_move(app: &mut App, delta: isize, vertical: bool) {
    let p = app.pause.as_mut().unwrap();
    if typing(p) {
        let i = focus(p);
        let next = if i == 0 { 1 } else { editors::grid_move(i - 1, delta, vertical) + 1 };
        set_focus(p, next);
    } else if let Some((id, text, part)) = &mut p.edit {
        let n = editors::parts(id).len();
        if vertical {
            // Up is more.
            if let Some(next) = editors::step_part(id, text, *part, delta < 0) {
                *text = next;
            }
        } else {
            *part = (*part as isize + delta).clamp(0, n as isize - 1) as usize;
        }
    }
}
pub(crate) fn key(app: &mut App, code: &str, key: &str, repeat: bool) -> bool {
    if app.pause.is_some() && app.setup.is_some() {
        crate::during_setup(app, code);
        return true;
    }
    if app.pause.is_none() {
        if !repeat && crate::tutorial::key(app, code) {
            return true;
        }
        if code == "Escape" {
            open(app, Screen::Root);
            return true;
        }
        return false;
    }
    if app.pause.as_ref().unwrap().busy {
        if code == "Escape" {
            back(app);
        }
        return true;
    }
    if app.pause.as_ref().unwrap().edit.is_some() {
        match code {
            "Escape" => {
                app.pause.as_mut().unwrap().edit = None;
            }
            "Enter" | "NumpadEnter" => activate(app, Action::Done),
            "Backspace" => activate(app, Action::Erase),
            "ArrowDown" => edit_move(app, 1, true),
            "ArrowUp" => edit_move(app, -1, true),
            "ArrowLeft" => edit_move(app, -1, false),
            "ArrowRight" => edit_move(app, 1, false),
            _ if key.chars().count() == 1 => {
                activate(app, Action::Char(key.chars().next().unwrap()));
            }
            _ => {}
        }
    } else if !crate::roam::key(app, code) {
        match code {
            "Escape" => {
                if !repeat {
                    back(app)
                }
            }
            "KeyP" => {
                if !repeat {
                    resume(app)
                }
            }
            "ArrowDown" | "Tab" => move_focus(app, 1),
            "ArrowUp" => move_focus(app, -1),
            "ArrowLeft" => adjust(app, -1.0),
            "ArrowRight" => adjust(app, 1.0),
            "Enter" | "NumpadEnter" | "Space" => {
                if !repeat {
                    let r = rows(app);
                    let i = focus(app.pause.as_ref().unwrap()).min(r.len() - 1);
                    activate(app, r[i].action.clone());
                }
            }
            _ => {}
        }
    }
    app.rested = None;
    publish(app);
    true
}
/// Whether a field is one of a list, which a press steps through.
fn picked(id: &str) -> bool {
    matches!(id, "aerosol" | "turbulence" | PRESET)
}
/// A picker's field stepped one way or the other: the haze's type, or
/// the weather's preset, which stages every field it sets.
fn pick(app: &mut App, id: &str, up: bool) {
    let p = app.pause.as_mut().unwrap();
    let turn = |i: Option<usize>, n: usize| match (i, up) {
        (Some(i), true) => (i + 1) % n,
        (Some(i), false) => (i + n - 1) % n,
        (None, true) => 0,
        (None, false) => n - 1,
    };
    if id == PRESET {
        let at = weather_preset(&p.draft).and_then(|w| WEATHER_PRESETS.iter().position(|x| std::ptr::eq(x, w)));
        let preset = &WEATHER_PRESETS[turn(at, WEATHER_PRESETS.len())];
        for &(key, value) in preset.fields {
            p.draft.fields.insert(key.into(), value.into());
        }
    } else {
        let all: Vec<&str> = match id {
            "turbulence" => sim::atmosphere::Turbulence::ALL.map(|t| t.id()).into(),
            _ => sim::atmosphere::AerosolKind::ALL.map(|k| k.id()).into(),
        };
        let at = all.iter().position(|&k| k == field(&p.draft, id));
        p.draft.fields.insert(id.into(), all[turn(at, all.len())].into());
    }
}
/// Left or right on a row: a picker picks, a number steps as its field
/// does (`editors::step`), a loading station by 10 lb, 5 kg or one of
/// its own unit, a date by a day and a time by an hour.
fn adjust(app: &mut App, delta: f64) {
    let r = rows(app);
    let up = delta > 0.0;
    let i = focus(app.pause.as_ref().unwrap()).min(r.len() - 1);
    if let Action::Tune(knob) = r[i].action {
        return crate::tune::step(app, knob, up);
    }
    if let Action::Mode = r[i].action {
        return turn_mode(app);
    }
    if let Action::Armament = r[i].action {
        return turn_armament(app, up);
    }
    if let Action::Tutorial(crate::tutorial::Row::Step) = r[i].action {
        return crate::tutorial::step_by(app, up);
    }
    let Action::Field(id) = &r[i].action else {
        return;
    };
    if picked(id) {
        return pick(app, id, up);
    }
    let p = app.pause.as_mut().unwrap();
    let text = field(&p.draft, id);
    let next = if let Some(part) = editors::parts(id).len().checked_sub(1) {
        // The day, or the hour.
        let part = if id == "time" { 0 } else { part };
        editors::step_part(id, &text, part, up)
    } else if let (Ok(value), Some(station)) = (text.parse::<f64>(), id.strip_prefix("load-").and_then(|i| i.parse::<usize>().ok())) {
        p.draft.base.description.loading.as_ref().and_then(|l| l.stations.get(station).map(|s| (l, s))).map(|(l, s)| {
            let per = s.unit.as_ref().map_or(l.units.mass_kg, |(_, per)| *per);
            let by = match s.unit {
                Some(_) => 1.0,
                None if l.units.mass.eq_ignore_ascii_case("lb") => 10.0,
                None => 5.0,
            };
            stepped(&text, editors::step_load(value, by, s.max.map(|m| m / per), up))
        })
    } else if let Ok(value) = text.parse::<f64>() {
        editors::step(id, value, up).map(|v| stepped(&text, v))
    } else {
        None
    };
    if let Some(next) = next {
        p.draft.fields.insert(id.clone(), next);
    }
}
/// A value stepped by left or right, written with as many decimals as
/// it was: 5.0 stepped is 6.0, not 6.
fn stepped(was: &str, value: f64) -> String {
    let decimals = was.split_once('.').map_or(0, |(_, d)| d.len());
    format!("{value:.decimals$}")
}

/// Whether the Gamepad screen is open: the touch controls stay flying
/// there, so that the stick can be tried (`touch::mode_of`).
pub(crate) fn tries_controls(app: &App) -> bool {
    app.pause.as_ref().is_some_and(|p| p.screen == Screen::Pad)
}

/// Menus consume only rising edges; a button held while opening cannot
/// activate the first item, and every pad still advances its tracked snapshot.
pub(crate) fn pads(app: &mut App) -> bool {
    if app.pause.is_some() && app.setup.is_some() {
        return true;
    }
    let active = app.pause.is_some();
    let mut edges = Vec::new();
    if let Some(pad) = &app.pads.pad {
        let before = app.pads.before.as_ref();
        for button in [Function::Pause, Function::Back, Function::Select, Function::Up, Function::Down, Function::Left, Function::Right] {
            if input::gamepad::menu_held(pad, button) && !before.is_some_and(|p| input::gamepad::menu_held(p, button))
            {
                edges.push(button);
            }
        }
    }
    // RESET ALL acts only held: A, or Enter, kept down on its row.
    if active {
        let r = rows(app);
        let p = app.pause.as_ref().unwrap();
        let on_reset = p.screen == Screen::Pad && matches!(r.get(focus(p)).map(|r| &r.action), Some(Action::Tune(crate::tune::Knob::ResetAll)));
        let held = (on_reset
            && (app.pads.pad.as_ref().is_some_and(|pad| input::gamepad::held(pad, Function::Select))
                || app.keys.contains("Enter")
                || app.keys.contains("NumpadEnter")))
            // A finger, wherever the focus is.
            || p.press.filter(|press| !press.dragged).and_then(|press| row_at(app, press.at)).is_some_and(|i| matches!(r[i].action, Action::Tune(crate::tune::Knob::ResetAll)));
        crate::tune::hold(app, held);
    }
    let edges = if active { crate::roam::pads(app, edges) } else { edges };
    if app.pause.as_ref().is_some_and(|p| p.busy) {
        publish(app);
        return true;
    }
    for button in edges {
        if button == Function::Pause {
            if active {
                resume(app)
            } else {
                open(app, Screen::Root)
            };
            break;
        }
        if !active {
            continue;
        }
        if button == Function::Back {
            back(app);
            break;
        }
        if button == Function::Select && app.pause.as_ref().unwrap().edit.is_some() && !typing(app.pause.as_ref().unwrap()) {
            activate(app, Action::Done);
        } else if button == Function::Select {
            let r = rows(app);
            let i = focus(app.pause.as_ref().unwrap()).min(r.len() - 1);
            activate(app, r[i].action.clone());
        } else if app.pause.as_ref().unwrap().edit.is_some() {
            edit_move(
                app,
                if matches!(button, Function::Up | Function::Left) { -1 } else { 1 },
                matches!(button, Function::Up | Function::Down),
            );
        } else {
            match button {
                Function::Up => move_focus(app, -1),
                Function::Down => move_focus(app, 1),
                Function::Left => adjust(app, -1.0),
                Function::Right => adjust(app, 1.0),
                _ => {}
            }
        }
    }
    publish(app);
    active || app.pause.is_some()
}
/// Where a long list's count goes with the touch controls, renderer
/// pixels: at the right of the title's line if it fits beside the title,
/// else of the line above it, else at the right of the foot, the note
/// then wrapped short of it: they ran into each other.
fn touch_count(app: &App, pn: &Panel, p: &State, count: &str, ts: f32) -> (f32, f32) {
    let s = pn.s;
    let font = render::ui::Font::DepartureMono;
    let right = pn.left + pn.width - pn.margin;
    let x = right - font.width(count, ts);
    let left = pn.left + pn.margin;
    let title = lang::say(&heading(app, p.screen)).into_owned();
    if left + font.width_said(&title, ts) + 12.0 * s <= x {
        (x, pn.y + 30.0 * s)
    } else if left + font.width_said(&lang::say(&format!("PAUSED   {}", crumb(app, p.screen))), ts) + 12.0 * s <= x {
        (x, pn.y + 14.0 * s)
    } else {
        // At the foot; the note keeps clear of it.
        (x, pn.bottom - 26.0 * s)
    }
}

/// Where a menu is drawn, renderer pixels: the whole picture, or, with
/// the touch controls shown, the column between them
/// (`touch::panel`), at a size read on a phone.
struct Panel {
    /// The scale of everything in it.
    s: f32,
    left: f32,
    width: f32,
    /// From the panel's edges to its rows.
    margin: f32,
    /// Where the rows begin, and how much below them is kept for the
    /// note and the lines under it.
    top: f32,
    reserve: f32,
    touch: bool,
    /// The panel's own top and bottom: the picture's, or with the touch
    /// controls in portrait, the band above them.
    y: f32,
    bottom: f32,
    /// Renderer pixels a CSS pixel.
    k: f32,
    portrait: bool,
    /// The font's pixel, renderer pixels: the unit of the narrow panel.
    u: f32,
    /// The PAUSED bar's height across the top (none with the touch
    /// controls, whose column has the crumb's line instead).
    bar: f32,
    /// The title's line.
    title_y: f32,
}
fn panel(app: &App) -> Panel {
    let (w, h) = app.renderer.size();
    let (w, h) = (w as f32, h as f32);
    let s = (h / 800.0).clamp(0.65, 1.5);
    match crate::touch::panel(app) {
        Some((r, css, portrait)) => {
            let k = w / css as f32;
            // A short panel, as an iPhone's in Safari in landscape, a
            // little smaller, for more rows.
            let s = s.max(((r.height() / 300.0) as f32).clamp(0.9, 1.15) * k);
            let y = r.top as f32 * k;
            // No wider than 480 CSS pixels, in the middle of the column:
            // the rows of a wide column (a tablet's 926) stretched apart.
            let (column, width) = (r.width() as f32 * k, (r.width() as f32).min(480.0) * k);
            let mut left = r.left as f32 * k + (column - width) / 2.0;
            let u = text_size(app) / 8.0;
            // Paused in landscape with room for the map right of the
            // panel (`map_place`): the panel and the map as one group in
            // the middle of the screen, the map up to four by three.
            if app.pause.is_some() && !portrait {
                let height = (r.bottom as f32 * k - 34.0 * s) - (y + 62.0 * s - 9.0 * s);
                let map = (height * 4.0 / 3.0).min(w - 32.0 * u - width - 24.0 * u);
                if map >= 200.0 * u && height >= 160.0 * u {
                    left = left.min(((w - width - 24.0 * u - map) / 2.0).max(r.left as f32 * k));
                }
            }
            Panel { s, left, width, margin: 6.0 * k, top: y + 62.0 * s, reserve: 34.0 * s, touch: true, y, bottom: r.bottom as f32 * k, k, portrait, u, bar: 0.0, title_y: y + 30.0 * s }
        }
        None => {
            // A narrow panel at the left, 440 font pixels wide, under a
            // 32 high bar; rows 32 high (36 s), the panel ending after its
            // last row; the legends' 48 at the foot.
            let u = text_size(app) / 8.0;
            let s = u * 32.0 / 36.0;
            let bar = 32.0 * u;
            let left = (64.0 * u).min(w * 0.06);
            let width = (440.0 * u).min(w - 2.0 * left);
            let y = bar + (40.0 * u).min(h * 0.08);
            let title_y = y + 20.0 * u;
            let rows = title_y + 8.0 * u + 20.0 * u;
            Panel { s, left, width, margin: 0.0, top: rows + 9.0 * s, reserve: 48.0 * u + 24.0 * u + 16.0 * u + 24.0 * u, touch: false, y, bottom: h, k: 1.0, portrait: false, u, bar, title_y }
        }
    }
}
fn geometry(app: &App) -> (f32, f32, f32, usize, usize) {
    let p = panel(app);
    let scale = p.s;
    let top = p.top;
    let height = 36.0 * scale;
    let mut capacity = ((p.bottom - top - p.reserve) / height).max(1.0) as usize;
    let r = rows(app);
    let f = focus(app.pause.as_ref().unwrap()).min(r.len() - 1);
    if typing(app.pause.as_ref().unwrap()) {
        capacity = r.len();
    }
    // Upright, the Gamepad screen's rows take half the column, its
    // readout the rest (`readout_place`).
    if app.pause.as_ref().unwrap().screen == Screen::Pad && p.touch && p.portrait {
        capacity = (capacity / 2).max(3);
    }
    // Where a drag has scrolled the rows, from there; else the focus
    // the last row shown once it is past the first screenful.
    let p = app.pause.as_ref().unwrap();
    let start = match p.top.get(&p.screen) {
        Some(&t) if !typing(p) => {
            let t = t.min(r.len().saturating_sub(capacity));
            if f < t {
                f
            } else if f >= t + capacity {
                f + 1 - capacity
            } else {
                t
            }
        }
        _ => f.saturating_sub(capacity - 1),
    };
    (scale, top, height, capacity, start)
}

/// A finger down on the menu, CSS-free: renderer pixels.
#[derive(Clone, Copy)]
pub(crate) struct Press {
    id: i32,
    at: (f32, f32),
    /// The first row shown as it went down.
    top: usize,
    dragged: bool,
}

/// A finger down on the menu (the touch controls'): nothing yet; a tap
/// where it lifts, or a drag. Whether the menu took it.
pub(crate) fn touch_down(app: &mut App, id: i32, x: f32, y: f32) -> bool {
    if app.pause.is_none() {
        return false;
    }
    if crate::roam::down(app, id, x, y) {
        return true;
    }
    let (_, _, _, _, start) = geometry(app);
    app.pause.as_mut().unwrap().press = Some(Press { id, at: (x, y), top: start, dragged: false });
    true
}

/// The finger moved: past a third of a row up or down, it drags the rows
/// with it, and the focus stays on a row shown.
pub(crate) fn touch_move(app: &mut App, id: i32, x: f32, y: f32) -> bool {
    if crate::roam::moved(app, id, x, y) {
        return true;
    }
    let Some(press) = app.pause.as_ref().and_then(|p| p.press).filter(|p| p.id == id) else {
        return false;
    };
    let (_, _, height, capacity, _) = geometry(app);
    let dy = y - press.at.1;
    if !press.dragged && dy.abs() < height / 3.0 {
        return true;
    }
    let n = rows(app).len();
    let top = (press.top as f32 - dy / height).round().clamp(0.0, n.saturating_sub(capacity) as f32) as usize;
    let p = app.pause.as_mut().unwrap();
    p.press = Some(Press { dragged: true, ..press });
    if !typing(p) {
        p.top.insert(p.screen, top);
        let f = focus(p).clamp(top, (top + capacity).min(n).saturating_sub(1));
        set_focus(p, f);
    }
    publish(app);
    true
}

/// The finger lifted: a tap where it went down, if it did not drag.
pub(crate) fn touch_up(app: &mut App, id: i32) -> bool {
    if crate::roam::up(app, id) {
        return true;
    }
    let Some(press) = app.pause.as_ref().and_then(|p| p.press).filter(|p| p.id == id) else {
        return false;
    };
    app.pause.as_mut().unwrap().press = None;
    if !press.dragged {
        pointer(app, press.at.0, press.at.1);
    }
    true
}

/// Whether a row's value steps by left and right (`adjust`): a picker,
/// a date or a time, a number, a setting of the controls, the
/// tutorial's step. With the touch controls its ends are its ◄ and ►.
fn steps(p: &State, row: &Row) -> bool {
    match &row.action {
        Action::Tune(_) | Action::Tutorial(crate::tutorial::Row::Step) => true,
        Action::Field(id) => picked(id) || !editors::parts(id).is_empty() || field(&p.draft, id).parse::<f64>().is_ok(),
        _ => false,
    }
}

/// How far a row's text keeps from its ends for its ◄ and ►, renderer
/// pixels: two characters on a row that steps with the touch controls
/// shown, else none.
fn ends(app: &App, p: &State, row: &Row) -> f32 {
    if panel(app).touch && !typing(p) && steps(p, row) {
        2.0 * 7.0 * text_size(app) / 8.0
    } else {
        0.0
    }
}
fn row_bounds(app: &App, i: usize, start: usize, top: f32, height: f32) -> (f32, f32, f32) {
    let p = panel(app);
    let (left, width) = (p.left + p.margin, p.width - 2.0 * p.margin);
    // Typing: the field's row, and under it the grid's keys, each as
    // many columns wide as it takes.
    if typing(app.pause.as_ref().unwrap()) && i > 0 {
        let cell = width / editors::COLUMNS as f32;
        let (_, col, row, span) = editors::grid()[(i - 1).min(editors::grid().len() - 1)];
        (left + col as f32 * cell, top + (1 + row) as f32 * height, span as f32 * cell)
    } else {
        (left, top + (i - start) as f32 * height, width)
    }
}
/// The row of the open menu that does something at a place, renderer
/// pixels.
fn row_at(app: &App, (x, y): (f32, f32)) -> Option<usize> {
    let p = app.pause.as_ref()?;
    let (scale, top, height, capacity, start) = geometry(app);
    rows(app).iter().enumerate().skip(start).take(capacity).find_map(|(i, row)| {
        let (left, at, width) = row_bounds(app, i, start, top, height);
        let width = if typing(p) { width } else { row_width(app, p) };
        let inside = x >= left && x < left + width && y >= at - 9.0 * scale && y < at + height - 9.0 * scale;
        (inside && !matches!(row.action, Action::None)).then_some(i)
    })
}

/// Whether a finger at a place is the menu's though the touch controls
/// can be tried beside it: on a row.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn takes_finger(app: &App, at: (f32, f32)) -> bool {
    tries_controls(app) && row_at(app, at).is_some()
}

pub(crate) fn pointer(app: &mut App, x: f32, y: f32) -> bool {
    if app.pause.is_none() {
        if x < 210.0 && y < 55.0 {
            open(app, Screen::Root);
            return true;
        }
        return false;
    }
    // A tap anywhere ends a date's or a time's part by part edit, as
    // done; the tap then does what it does.
    if app.pause.as_ref().is_some_and(|p| p.edit.is_some() && !typing(p)) {
        activate(app, Action::Done);
    }
    if crate::roam::down(app, crate::roam::MOUSE, x, y) {
        return true;
    }
    let (scale, top, height, _, start) = geometry(app);
    let pn = panel(app);
    if if pn.touch { y < 55.0 * scale } else { y < pn.bar } {
        back(app);
        return true;
    }
    if app.pause.as_ref().unwrap().busy {
        return true;
    }
    let r = rows(app);
    if let Some(i) = row_at(app, (x, y)) {
        let row = &r[i];
        let (left, _, width) = row_bounds(app, i, start, top, height);
        let width = if typing(app.pause.as_ref().unwrap()) { width } else { row_width(app, app.pause.as_ref().unwrap()) };
        set_focus(app.pause.as_mut().unwrap(), i);
        // A row that steps: its left quarter is its ◄, its right
        // quarter its ►, with the touch controls.
        let stepping = ends(app, app.pause.as_ref().unwrap(), row) > 0.0;
        if stepping && x < left + width / 4.0 {
            adjust(app, -1.0);
        } else if stepping && x >= left + 3.0 * width / 4.0 {
            adjust(app, 1.0);
        } else {
            activate(app, row.action.clone());
        }
    }
    app.rested = None;
    publish(app);
    true
}
/// The aircraft a screen of aircraft is on: the focused row's, or the
/// one chosen.
fn focused_aircraft(p: &State, r: &[Row], f: usize) -> usize {
    if let Some(Action::Aircraft(i)) = r.get(f).map(|r| &r.action) { *i } else { p.draft.entry }
}
/// The speeds that choose an aircraft, as its handbook or type
/// certificate gives them (its airframe file's [speeds]): rotation, best
/// climb, cruise (with its altitude) and its limit, each by its symbol
/// or its kind. The approach speed and the limit's Mach number are the
/// handbook's, not needed to choose.
fn speeds(e: &assets::Entry) -> Vec<(String, String)> {
    e.speeds
        .iter()
        .filter(|speed| speed.kind != "approach")
        .map(|speed| {
            let range = if speed.low == speed.high { format!("{:.0}", speed.high) } else { format!("{:.0}-{:.0}", speed.low, speed.high) };
            let mach = "";
            let altitude = speed.altitude_ft.map_or(String::new(), |ft| format!(" {ft:.0} FT"));
            let label = speed.symbol.clone().unwrap_or_else(|| speed.kind.replace('_', " "));
            (label, format!("{range} {}{mach}{altitude}", speed.unit))
        })
        .collect()
}
/// Readouts laid out `width` wide: each label at the left, dim, and its
/// value at the right; the value on a line of its own under the label
/// where both do not fit, wrapped where it is longer than the line. The
/// first, with no value, is the panel's title. What to draw (offsets,
/// text, colour) and the height it takes.
fn side_rows(rows: &[(String, String)], width: f32, ts: f32, u: f32) -> (Vec<(f32, f32, String, [f32; 4])>, f32) {
    let advance = 7.0 * ts / 8.0;
    let chars = ((width / advance).floor() as usize).max(1);
    let pitch = ts + 12.0 * u;
    let mut out = Vec::new();
    let mut y = 0.0;
    for (i, (label, value)) in rows.iter().enumerate() {
        let (label, value) = (lang::say(label).into_owned(), &lang::say(value));
        let title = i == 0 && value.is_empty();
        let long = drawn_len(&label);
        out.push((0.0, y, label, if title { INK } else { DIM }));
        if value.is_empty() {
            y += pitch;
            continue;
        }
        if long + 2 + drawn_len(value) > chars {
            y += pitch - 6.0 * u;
        }
        for line in lines(value, chars) {
            out.push((width - drawn_len(line) as f32 * advance, y, line.to_string(), INK));
            y += pitch - 6.0 * u;
        }
        y += 6.0 * u;
    }
    (out, y)
}
/// The airport's runways, north up, as the surveyed ends lie: each end
/// from the others in the local north and east of their middle (exact:
/// the ends' WGS 84 positions, differenced in ECEF and turned into the
/// local frame there); the end chosen amber, a bar across its threshold;
/// the wind an arrow from where it blows from.
fn runway_diagram(frame: &mut Frame, airport: &session::airport::Airport, chosen: &str, (from, speed): (f64, f64), ts: f32, u: f32, rect: [f32; 4]) {
    use sim::geodesy;
    let ends: Vec<&session::airport::End> = airport.runways.iter().flat_map(|r| r.ends.iter()).collect();
    if ends.is_empty() {
        return;
    }
    let lat = ends.iter().map(|e| e.lat).sum::<f64>() / ends.len() as f64;
    let lon = ends.iter().map(|e| e.lon).sum::<f64>() / ends.len() as f64;
    let ecef = |lat: f64, lon: f64| geodesy::to_ecef(geodesy::Geodetic::from_degrees(lat, lon, 0.0));
    let origin = ecef(lat, lon);
    let to_local = geodesy::ned_frame(lat.to_radians(), lon.to_radians()).inverse();
    // North and east, metres.
    let ne = |e: &session::airport::End| {
        let v = to_local * (ecef(e.lat, e.lon) - origin);
        (v.x, v.y)
    };
    let reach = ends.iter().map(|e| { let (n, e) = ne(e); n.hypot(e) }).fold(1.0, f64::max);
    let [left, top, width, height] = rect;
    let (cx, cy) = (left + width / 2.0, top + height / 2.0);
    // The runways in the middle half, the end labels and the wind round.
    let scale = (0.32 * width.min(height)) as f64 / reach;
    let at = |(n, e): (f64, f64)| [cx + (e * scale) as f32, cy - (n * scale) as f32];
    frame.text(left + 24.0 * u, top + 24.0 * u, ts, "N ↑", DIM);
    for runway in &airport.runways {
        let (a, b) = (at(ne(&runway.ends[0])), at(ne(&runway.ends[1])));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy).max(1.0);
        let (ux, uy) = (dx / length, dy / length);
        let half = ((runway.width * scale) as f32 / 2.0).max(3.0 * u);
        let side = |p: [f32; 2], k: f32| [p[0] - uy * half * k, p[1] + ux * half * k];
        let corners = [side(a, 1.0), side(b, 1.0), side(b, -1.0), side(a, -1.0)];
        frame.polygon(&corners, [0.227, 0.275, 0.329, 1.0]);
        for i in 0..4 {
            frame.line(corners[i], corners[(i + 1) % 4], u, DIM);
        }
        for (end, p, out) in [(&runway.ends[0], a, -1.0), (&runway.ends[1], b, 1.0)] {
            let mine = end.id == chosen;
            if mine {
                frame.line(side(p, 1.8), side(p, -1.8), 3.0 * u, GOLD);
            }
            let font = render::ui::Font::DepartureMono;
            let label = [p[0] + ux * out * 18.0 * u, p[1] + uy * out * 18.0 * u];
            frame.text(label[0] - font.width(&end.id, ts) / 2.0, label[1] - ts / 2.0, ts, &end.id, if mine { GOLD } else { INK });
        }
    }
    if speed > 0.0 {
        // From where it blows, toward the middle.
        let (sin, cos) = (from.to_radians() as f32).sin_cos();
        let r = 0.46 * width.min(height);
        let tail = [cx + sin * r, cy - cos * r];
        let head = [cx + sin * r * 0.62, cy - cos * r * 0.62];
        frame.line(tail, head, 2.0 * u, DIM);
        let (bx, by) = (sin * 10.0 * u, -cos * 10.0 * u);
        let (px, py) = (-by * 0.5, bx * 0.5);
        frame.polygon(&[[head[0] - bx * 0.2, head[1] - by * 0.2], [head[0] + bx + px, head[1] + by + py], [head[0] + bx - px, head[1] + by - py]], DIM);
    }
}
/// The centre of gravity's envelope: each category's outline, filled
/// faintly, its initial at its top right; the axes with their ends'
/// arms and masses; the loading's point, amber outside every category.
fn chart(frame: &mut Frame, d: &Draft, ts: f32, u: f32, rect: [f32; 4]) {
    let Some(l) = &d.base.description.loading else {
        return;
    };
    if l.envelopes.is_empty() {
        return;
    }
    let b = sim::loading::balance(l, d.base.description.datum, &loads(d));
    // Each category's outline, [mass, arm] corners: forward edge up,
    // aft edge down, closed along the lightest mass.
    let outlines: Vec<Vec<[f64; 2]>> = l
        .envelopes
        .iter()
        .map(|e| {
            let low = e.forward[0][0].min(e.aft[0][0]);
            let mut o: Vec<[f64; 2]> = vec![[low, e.forward[0][1]]];
            o.extend(e.forward.iter().copied());
            o.extend(e.aft.iter().rev().copied());
            o.push([low, e.aft[0][1]]);
            o.dedup();
            o
        })
        .collect();
    let corners = outlines.iter().flatten();
    let (mut mass0, mut mass1, mut arm0, mut arm1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for p in corners {
        mass0 = mass0.min(p[0]);
        mass1 = mass1.max(p[0]);
        arm0 = arm0.min(p[1]);
        arm1 = arm1.max(p[1]);
    }
    // The axes' ends are the envelopes'; the point may lie beyond them.
    let (axis_mass, axis_arm) = ((mass0, mass1), (arm0, arm1));
    mass0 = mass0.min(b.mass);
    mass1 = mass1.max(b.mass);
    arm0 = arm0.min(b.arm);
    arm1 = arm1.max(b.arm);
    let (dm, da) = ((mass1 - mass0).max(1.0) * 0.06, (arm1 - arm0).max(0.01) * 0.06);
    let (mass0, mass1, arm0, arm1) = (mass0 - dm, mass1 + dm, arm0 - da, arm1 + da);
    let [left, top, width, height] = rect;
    let point = |mass: f64, arm: f64| {
        [left + ((arm - arm0) / (arm1 - arm0)) as f32 * width, top + height - ((mass - mass0) / (mass1 - mass0)) as f32 * height]
    };
    let font = render::ui::Font::DepartureMono;
    // The axes, and their ends' values.
    frame.line([left, top], [left, top + height], u, DIM);
    frame.line([left, top + height], [left + width, top + height], u, DIM);
    for (arm, unit) in [(axis_arm.0, ""), (axis_arm.1, l.units.arm.as_str())] {
        let text = format!("{:.0} {unit}", arm / l.units.arm_m).trim().to_string();
        let x = point(mass0, arm)[0];
        frame.line([x, top + height], [x, top + height + 4.0 * u], u, DIM);
        frame.text(x - font.width(&text, ts) / 2.0, top + height + 10.0 * u, ts, &text, DIM);
    }
    for mass in [axis_mass.0, axis_mass.1] {
        let text = format!("{:.0}", mass / l.units.mass_kg);
        let y = point(mass, arm0)[1];
        frame.line([left - 4.0 * u, y], [left, y], u, DIM);
        frame.text(left - 8.0 * u - font.width(&text, ts), y - ts / 2.0, ts, &text, DIM);
    }
    frame.text(left - 8.0 * u - font.width(&l.units.mass, ts), top - ts - 8.0 * u, ts, &l.units.mass, DIM);
    // Each category, the first the most limiting drawn last, on top.
    for (i, (e, o)) in l.envelopes.iter().zip(&outlines).enumerate().rev() {
        let corners: Vec<[f32; 2]> = o.iter().map(|p| point(p[0], p[1])).collect();
        frame.polygon(&corners, [DIM[0], DIM[1], DIM[2], if i == 0 { 0.10 } else { 0.18 }]);
        let edge = if i == 0 { DIM } else { INK };
        for k in 0..corners.len() {
            frame.line(corners[k], corners[(k + 1) % corners.len()], u, edge);
        }
        // Its initial inside its top right corner.
        let top_aft = o.iter().copied().fold([f64::MIN, f64::MIN], |a, p| if p[0] > a[0] || (p[0] == a[0] && p[1] > a[1]) { p } else { a });
        let at = point(top_aft[0], top_aft[1]);
        let name: String = e.name.chars().take(1).collect();
        frame.text(at[0] - font.width(&name, ts) - 6.0 * u, at[1] + 6.0 * u, ts, &name, edge);
    }
    let within = l.envelopes.iter().any(|e| e.holds(&b));
    let at = point(b.mass, b.arm);
    frame.rect(at[0] - 4.0 * u, at[1] - 4.0 * u, 8.0 * u, 8.0 * u, if within { INK } else { GOLD });
}
/// The one text size of the menus, the labels and the instruments'
/// captions, renderer pixels of cap height: Departure Mono at its own
/// grid, 11 px with an 8 px cap, one font pixel a CSS pixel, rounded to
/// whole device pixels (two on a phone or a retina screen, one on the
/// Deck). Not scaled by the window: the same everywhere. The
/// instruments' readouts are twice it.
pub(crate) fn text_size(app: &App) -> f32 {
    let k = match crate::touch::panel(app) {
        Some((_, css, _)) if css > 0.0 => app.renderer.size().0 as f64 / css,
        _ => platform::pixel_ratio(&app.window),
    };
    8.0 * k.round().max(1.0) as f32
}

/// Whether the weight-and-balance chart, or the aircraft's picture, is
/// drawn beside the rows.
fn beside(app: &App, p: &State) -> (bool, bool) {
    let pn = panel(app);
    let w = app.renderer.size().0 as f32;
    (p.screen == Screen::Loading && !typing(p) && w > 700.0 && !pn.touch,
     p.screen == Screen::Aircraft && !typing(p))
}

/// Where the map is drawn, renderer pixels as [left, top, width,
/// height]: right of the menu's panel, on a screen with nothing else
/// there, where it has room; None where it has not, as on an upright
/// phone.
pub(crate) fn map_place(app: &App, p: &State) -> Option<[f32; 4]> {
    if typing(p) || matches!(p.screen, Screen::Airport | Screen::Pad) {
        return None;
    }
    let (chart, preview) = beside(app, p);
    if chart || preview {
        return None;
    }
    let pn = panel(app);
    let (w, h) = (app.renderer.size().0 as f32, app.renderer.size().1 as f32);
    let u = pn.u;
    if pn.touch {
        // In landscape only: right of the column where the screen has
        // room, square to four by three; else in the column beside the rows.
        if pn.portrait {
            return None;
        }
        let x = pn.left + pn.width + 24.0 * u;
        let (top, bottom) = (pn.top - 9.0 * pn.s, pn.bottom - 34.0 * pn.s);
        // As wide as the room, from three by four to four by three.
        let width = (w - 16.0 * u - x).min((bottom - top) * 4.0 / 3.0);
        let height = (bottom - top).min(width * 4.0 / 3.0);
        if width >= 200.0 * u && height >= 160.0 * u {
            return Some([x, top, width, height]);
        }
        let x = pn.left + pn.width * 0.56;
        let y = pn.top - 9.0 * pn.s;
        let (width, height) = (pn.left + pn.width - pn.margin - x, pn.bottom - 34.0 * pn.s - y);
        return (width >= 120.0 * u && height >= 120.0 * u).then_some([x, y, width, height]);
    }
    let x = pn.left + pn.width + 48.0 * u;
    let width = (w - x - pn.left).min(720.0 * u);
    // Down to the keycaps' line at the foot.
    let bottom = h - 28.0 * u - text_size(app) - 16.0 * u;
    let height = bottom - pn.y;
    (width >= 160.0 * u && height >= 160.0 * u).then_some([x, pn.y, width, height])
}

/// How wide a row is drawn, renderer pixels: the panel's, or half of it
/// beside a chart or a picture.
fn row_width(app: &App, p: &State) -> f32 {
    let pn = panel(app);
    let (chart, preview) = beside(app, p);
    // The Gamepad screen's readout beside the rows, a column held in
    // landscape (`readout_place`).
    let readout = p.screen == Screen::Pad && pn.touch && !pn.portrait;
    // A map in the column narrows the rows; one right of it does not.
    let map = pn.touch && map_place(app, p).is_some_and(|m| m[0] < pn.left + pn.width);
    if (chart || preview || readout || map) && pn.touch { pn.width * 0.52 } else { pn.width - 2.0 * pn.margin }
}

/// A row's label as drawn: from `x`, its first line's top at `y`, in
/// lines `pitch` apart, of letters `size` high.
struct RowText {
    x: f32,
    y: f32,
    size: f32,
    pitch: f32,
    lines: Vec<String>,
    /// The line the value is drawn on, at the row's right: the label's
    /// first, or under the label where both do not fit on one line.
    value_line: usize,
    /// A table's row: each cell's lines, where each starts, and whether
    /// it is dim. `lines` then has them all, a cell after another.
    cells: Vec<(Vec<f32>, Vec<String>, bool)>,
}

/// The most lines a row holds: as many of the one text size, a line
/// and a half apart, as its height has room for with a font pixel to
/// spare at each edge; two at least (a label and its value under it),
/// three at most. Two on a desktop, three with the touch controls: a
/// constant three overprinted the next row on a desktop.
fn row_lines(app: &App) -> usize {
    let pn = panel(app);
    let size = text_size(app);
    let room = 36.0 * pn.s - 2.0 * pn.s - 2.0 * pn.u;
    (((room - size) / (1.5 * size)).floor().max(0.0) as usize + 1).clamp(2, 3)
}

/// A row's label laid out in the row: on one line if it fits, and else
/// wrapped onto as many as it needs, up to `row_lines`, inside the
/// row's margins, never cut off: on a phone held upright a binding's
/// row ("R F   R1 L1 (tap/hold; …)   throttle up, down") is longer than
/// the screen is wide. A key of the edit grid is its one character.
fn row_text(app: &App, p: &State, row: &Row, left: f32, row_top: f32, cell_width: f32) -> RowText {
    let label = row.label.as_str();
    // The value on the label's line where both fit; where not (a phone
    // held upright), on a line of its own under the label.
    let inline = drawn_len(label) + value_chars(row) <= line_chars(app, cell_width);
    let s = panel(app).s;
    let size = text_size(app);
    let row_height = 36.0 * s - 2.0 * s;
    let x = left + 16.0 * s;
    let advance = 7.0 * size / 8.0;
    let mut label = label.to_string();
    if p.screen == Screen::Root && p.edit.is_none() {
        label.make_ascii_uppercase();
    }
    // A key of the grid: its label in its middle.
    if typing(p) && matches!(row.action, Action::Char(_) | Action::Erase | Action::Done) {
        let x = left + (cell_width - drawn_len(&label) as f32 * advance) / 2.0;
        return RowText { x, y: row_top + (row_height - size) * 0.5, size, pitch: 1.5 * size, lines: vec![label], value_line: 0, cells: Vec::new() };
    }
    let lines = wrap(&label, line_chars(app, cell_width), if inline || row.value.is_empty() { row_lines(app) } else { row_lines(app) - 1 });
    let value_line = if inline || row.value.is_empty() { 0 } else { lines.len() };
    let pitch = 1.5 * size;
    if !row.cells.is_empty() {
        let cells: Vec<(Vec<f32>, Vec<String>, bool)> = row
            .cells
            .iter()
            .map(|c| {
                let xs = c.lines.iter().map(|l| x + (c.at + if c.right { c.width.saturating_sub(drawn_len(l)) } else { 0 }) as f32 * advance).collect();
                (xs, c.lines.clone(), c.dim)
            })
            .collect();
        let tall = row.cells.iter().map(|c| c.lines.len()).max().unwrap_or(1).max(1);
        let block = size + (tall - 1) as f32 * pitch;
        let lines = row.cells.iter().flat_map(|c| c.lines.clone()).collect();
        return RowText { x, y: row_top + (row_height - block) * 0.5, size, pitch, lines, value_line: 0, cells };
    }
    let block = size + (lines.len().max(value_line + 1) - 1) as f32 * pitch;
    RowText { x, y: row_top + (row_height - block) * 0.5, size, pitch, lines, value_line, cells: Vec::new() }
}

/// How many characters a line of a row `cell_width` wide holds, with a
/// margin on the right as on the left.
fn line_chars(app: &App, cell_width: f32) -> usize {
    let s = panel(app).s;
    ((cell_width - 32.0 * s) / (7.0 * text_size(app) / 8.0)).floor().max(1.0) as usize
}

/// Characters as the menu's font draws them: upper case, which can be
/// more than one.
fn drawn_len(text: &str) -> usize {
    text.chars().flat_map(char::to_uppercase).count()
}

/// `text` in lines of at most `width` characters as drawn, slices of
/// it: broken at a column's gap (three spaces) where one comes late
/// enough in the line, else at the last space, else within a word (an
/// address).
fn lines(text: &str, width: usize) -> Vec<&str> {
    let mut lines = Vec::new();
    // Leading spaces are kept: they indent a row (an empty column).
    let mut rest = text.trim_end();
    while drawn_len(rest) > width {
        // Byte offsets of the breaks within the first `width` characters.
        let fits: Vec<(usize, char)> = rest.char_indices().take_while(|(i, _)| drawn_len(&rest[..*i]) <= width).collect();
        let at = |i: usize| rest[i..].starts_with("   ");
        let gap = fits.iter().rev().find(|(i, c)| *c == ' ' && at(*i) && drawn_len(rest[..*i].trim_start()) * 2 >= width).map(|(i, _)| *i);
        let space = fits.iter().rev().find(|(i, c)| *c == ' ' && !rest[..*i].trim().is_empty()).map(|(i, _)| *i);
        let end = gap.or(space).unwrap_or_else(|| rest.char_indices().nth(width).map_or(rest.len(), |(i, _)| i));
        lines.push(rest[..end].trim_end());
        rest = rest[end..].trim_start();
    }
    lines.push(rest);
    lines
}

/// `text` in at most `most` lines (`lines`), what is beyond the last
/// ending it in "…": never, for a row `rows` has split (`split`).
fn wrap(text: &str, width: usize, most: usize) -> Vec<String> {
    let all = lines(text, width);
    if all.len() <= most {
        return all.into_iter().map(str::to_string).collect();
    }
    let rest = &text[offset(text, all[most - 1])..];
    let cut: String = rest.chars().take(width.saturating_sub(1)).collect();
    all[..most - 1].iter().map(|l| l.to_string()).chain([format!("{}…", cut.trim_end())]).collect()
}

/// Where `part`, a slice of `text`, starts in it.
fn offset(text: &str, part: &str) -> usize {
    part.as_ptr() as usize - text.as_ptr() as usize
}

/// The characters a row's value and unit take at its right, with the
/// gap before them; none for a row without one.
fn value_chars(row: &Row) -> usize {
    if row.switch.is_some() {
        // The gap, the switch's two sides and their padding.
        3 + (render::ui::switch_width(8.0) / 7.0).ceil() as usize
    } else if row.value.is_empty() {
        0
    } else {
        3 + drawn_len(&row.value) + if row.unit.is_empty() { 0 } else { 1 + drawn_len(&row.unit) }
    }
}

/// The bearing from one place to another, degrees true, on the sphere:
/// a runway's, from its end to the other, a kilometre or two away.
fn bearing(from: (f64, f64), to: (f64, f64)) -> f64 {
    let (la1, lo1, la2, lo2) = (from.0.to_radians(), from.1.to_radians(), to.0.to_radians(), to.1.to_radians());
    let y = (lo2 - lo1).sin() * la2.cos();
    let x = la1.cos() * la2.sin() - la1.sin() * la2.cos() * (lo2 - lo1).cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// A wind (from, true, and its speed) along and across a runway that
/// points `heading`: HEAD 9 · CROSS 7 L, knots.
fn components((from, speed): (f64, f64), heading: f64) -> String {
    let off = (from - heading).to_radians();
    let (along, across) = (speed * off.cos(), speed * off.sin());
    let along = if along >= 0.0 { format!("HEAD {:.0}", along) } else { format!("TAIL {:.0}", -along) };
    let side = if across.round() == 0.0 { String::new() } else if across > 0.0 { " R".into() } else { " L".into() };
    format!("{along} · CROSS {:.0}{side}", across.abs())
}

/// A row too long for its lines (`row_lines`, `most`) at the menu's width, as
/// rows of as many lines each, which do what it does: a credit's long
/// citation on a phone.
fn split(row: Row, width: usize, lines_most: usize) -> Vec<Row> {
    // A table's rows are laid out, and split, by `tables`.
    if !row.cells.is_empty() {
        return vec![row];
    }
    let all = lines(&row.label, width);
    // A value takes a line of its own under a label too long for both.
    let most = if row.value.is_empty() || drawn_len(&row.label) + value_chars(&row) <= width { lines_most } else { lines_most - 1 };
    if all.len() <= most {
        return vec![row];
    }
    // The value, on the first of them.
    all.chunks(most)
        .enumerate()
        .map(|(i, chunk)| {
            let (start, last) = (offset(&row.label, chunk[0]), chunk[chunk.len() - 1]);
            let end = offset(&row.label, last) + last.len();
            let (value, unit) = if i == 0 { (row.value.clone(), row.unit.clone()) } else { Default::default() };
            Row { label: row.label[start..end].to_string(), action: row.action.clone(), value, unit, staged: row.staged, warn: row.warn, switch: row.switch, meter: row.meter, cells: Vec::new() }
        })
        .collect()
}

/// The characters between a table's columns.
const COLUMN_GAP: usize = 2;

/// A screen's table laid out `width` characters wide: each column as
/// wide as its longest cell, the flexible one (`Cell::flex`) taking what
/// the others leave; where they do not all fit, the flexible one keeps
/// two fifths, or what it needs if less, and the others share the rest
/// as they need it. Each cell's text is wrapped to its column (`lines`),
/// whole, never cut: a row of more than `most` lines becomes rows
/// of as many, which do what it does. The other rows pass as they are.
fn tables(rows: Vec<Row>, width: usize, most: usize) -> Vec<Row> {
    let table: Vec<&Row> = rows.iter().filter(|r| !r.cells.is_empty()).collect();
    let Some(first) = table.first() else {
        return rows;
    };
    let n = first.cells.len();
    let longest: Vec<usize> = (0..n).map(|j| table.iter().filter_map(|r| r.cells.get(j)).map(|c| drawn_len(&c.text)).max().unwrap_or(0)).collect();
    let flex = first.cells.iter().position(|c| c.flex).unwrap_or(n - 1);
    let room = width.saturating_sub(COLUMN_GAP * (n - 1)).max(n);
    let others: usize = (0..n).filter(|&j| j != flex).map(|j| longest[j]).sum();
    let mut widths = longest.clone();
    let kept = longest[flex].min(room * 2 / 5).max(1);
    if others + kept <= room {
        widths[flex] = room - others;
    } else {
        let rest = room - kept;
        for j in (0..n).filter(|&j| j != flex) {
            widths[j] = (longest[j] * rest / others.max(1)).max(1);
        }
        widths[flex] = room - (0..n).filter(|&j| j != flex).map(|j| widths[j]).sum::<usize>().min(room - 1);
    }
    let at: Vec<usize> = widths.iter().scan(0, |x, w| {
        let here = *x;
        *x += w + COLUMN_GAP;
        Some(here)
    }).collect();
    let mut out = Vec::with_capacity(rows.len());
    for mut r in rows {
        if r.cells.is_empty() {
            out.push(r);
            continue;
        }
        for (j, c) in r.cells.iter_mut().enumerate() {
            c.at = at.get(j).copied().unwrap_or(0);
            c.width = widths.get(j).copied().unwrap_or(1);
            c.lines = if c.text.is_empty() { Vec::new() } else { lines(&c.text, c.width).into_iter().map(str::to_string).collect() };
        }
        let tall = r.cells.iter().map(|c| c.lines.len()).max().unwrap_or(0);
        if tall <= most {
            out.push(r);
            continue;
        }
        for k in (0..tall).step_by(most) {
            let mut part = r.clone();
            for c in &mut part.cells {
                c.lines = c.lines.iter().skip(k).take(most).cloned().collect();
                c.text = c.lines.join(" ");
            }
            // The first keeps the row's name; the rest are its lines.
            out.push(if k == 0 { Row { label: r.label.clone(), ..part } } else { part.labelled() });
        }
    }
    out
}

/// The words before the rows' values, as they are drawn: the mode a row
/// offers after what the device calls A.
fn action_notes(app: &App, rows: &[session::actions::Row]) -> Vec<String> {
    let key = match &app.pads.pad {
        _ if app.flight.actions.tapped => "›".to_string(),
        Some(pad) => format!("{}:", on_stick(&pad.own, "A")),
        None => "↵:".to_string(),
    };
    rows.iter().map(|r| if r.offers { format!("{key} {}", r.note) } else { r.note.to_string() }).collect()
}

fn action_rows<'a>(rows: &'a [session::actions::Row], notes: &'a [String]) -> Vec<render::ui::ActionRow<'a>> {
    rows.iter().zip(notes).map(|(r, note)| render::ui::ActionRow { label: r.label, value: &r.value, note, dim: r.dim, group: r.group }).collect()
}

/// A key on the Aircraft Actions list while it is open: the arrows choose
/// and change, Enter is A, and Backspace goes back. Whether it was one.
pub(crate) fn actions_key(app: &mut App, code: &str, repeat: bool) -> bool {
    if !app.flight.actions.open || app.pause.is_some() {
        return false;
    }
    let (ac, flight) = (&app.aircraft, &mut app.flight);
    let row = session::actions::selected(ac, flight);
    match code {
        "ArrowUp" => session::actions::navigate(ac, flight, -1),
        "ArrowDown" => session::actions::navigate(ac, flight, 1),
        "ArrowLeft" => session::actions::change(ac, flight, row, -1),
        "ArrowRight" => session::actions::change(ac, flight, row, 1),
        "Enter" | "NumpadEnter" => if !repeat { session::actions::change(ac, flight, row, 0) },
        "Backspace" => if !repeat { session::actions::back(flight) },
        _ => return false,
    }
    true
}

/// How far down the picture a warning is, below the panels.
pub(crate) fn warning_top(app: &App, frame: &Frame) -> f32 {
    (frame.size.1 as f32 * 0.18).max(crate::tutorial::below(app, frame)).max(crate::lesson::below(app, frame))
}

/// The Aircraft Actions list over the flight, while it is open.
pub(crate) fn draw_actions(app: &App, frame: &mut Frame) {
    if !app.flight.actions.open || app.pause.is_some() {
        return;
    }
    let rows = session::actions::rows(&app.aircraft, &app.flight);
    let notes = action_notes(app, &rows);
    let labels = action_rows(&rows, &notes);
    let selected = session::actions::index(&app.aircraft, &app.flight);
    let aircraft = &app.entries[app.entry].icao_type;
    let crumbs = if app.flight.actions.panel { format!("{aircraft} / AUTOPILOT") } else { aircraft.clone() };
    match actions_place(app, render::ui::actions_lines(&labels)) {
        Some((x, y, width, scale)) => frame.actions_at(&labels, selected, &crumbs, x, y, width, scale, app.flight.actions.tapped),
        None => frame.actions(&labels, selected, &crumbs),
    }
}

/// A tap at (`x`, `y`), renderer pixels, on the Aircraft Actions list
/// while it is tapped (`session::actions::State::tapped`): the row it is
/// on worked, by its ◄, its middle or its ►, or by its switch's ON or OFF
/// (`render::ui::actions_hit`).
/// Whether it was on a row.
pub(crate) fn actions_tap(app: &mut App, x: f32, y: f32) -> bool {
    if !app.flight.actions.open || !app.flight.actions.tapped || app.pause.is_some() {
        return false;
    }
    let rows = session::actions::rows(&app.aircraft, &app.flight);
    let notes = action_notes(app, &rows);
    let labels = action_rows(&rows, &notes);
    let Some(place) = actions_place(app, render::ui::actions_lines(&labels)) else {
        return false;
    };
    let Some((row, way)) = render::ui::actions_hit(&labels, place, text_size(app), (x, y)) else {
        return false;
    };
    session::actions::tap(&app.aircraft, &mut app.flight, row, way);
    true
}

/// Where the Aircraft Actions list goes with the touch controls shown,
/// renderer pixels (left, top, width, scale): in the column between them,
/// as tall as the screen allows. None: where it always is. `lines`: its
/// height in rows (`render::ui::actions_lines`).
fn actions_place(app: &App, lines: f32) -> Option<(f32, f32, f32, f32)> {
    let pn = panel(app);
    if !pn.touch {
        return None;
    }
    let y = pn.y + pn.margin;
    let scale = pn.s.min((pn.bottom - y - pn.margin) / (lines * 30.0));
    Some((pn.left, y, pn.width, scale))
}

/// The instruments' overlay, switched in one place: where it goes with
/// the touch controls shown, and how large its readouts are, everywhere.
/// The aileron and rudder trims are not in it (they are in Aircraft
/// Actions, where they are set); the pitch trim is.
///
/// Where it goes follows where the picture matters least to the pilot
/// view by view, and never moves within a
/// view: from the cockpit, nowhere, the panel's own gauges being there;
/// from the chase camera, at the foot, over the near ground under the
/// aircraft and at most its tail on a short phone, clear of the runway
/// ahead and the horizon; from the ground observer, at the foot, over
/// the observer's foreground, the aircraft held near the middle. On a
/// desktop and the Deck the same foot, below the aircraft. Pictures of
/// each view on approach and in cruise: `//app:touch_pictures_test`,
/// its `views_*` cases.
struct Overlay {
    /// With the touch controls, at the foot of the column between the
    /// stick and the right side, so that the top of the picture is clear;
    /// else at its top.
    touch_at_bottom: bool,
    /// The readouts at about one and a half times the one text size,
    /// on whole device pixels; else twice it.
    reduced: bool,
}
const OVERLAY: Overlay = Overlay { touch_at_bottom: true, reduced: true };

/// The instruments' readouts, renderer pixels of cap height. Reduced, a
/// font pixel is one and a half device pixels a CSS pixel, rounded
/// down, and never under two device pixels: 1.33 times the one text size
/// on a phone at three device pixels a CSS pixel, 1.5 on a retina screen
/// at two, and twice it at one (a desktop, the Deck), where once would be
/// an 8 px cap, too small to read at arm's length.
fn readout_size(app: &App) -> f32 {
    let k = (text_size(app) / 8.0).round().max(1.0);
    let pixel = if OVERLAY.reduced { (1.5 * k).floor().max(2.0) } else { 2.0 * k };
    8.0 * pixel
}

/// The instruments' strip as it is drawn. Renderer pixels: the backing
/// (left, top, width, height), each readout's middle, top and width, and
/// the sizes of value and label.
struct Strip {
    backing: [f32; 4],
    cells: Vec<(f32, f32, f32)>,
    value: f32,
    label: f32,
}

/// The strip with the touch controls shown: in rows within the column
/// between them, at sizes read on a phone, above the notice at the foot.
fn touch_strip(app: &App, n: usize) -> Strip {
    let pn = panel(app);
    let k = pn.k;
    // Shorter on a short screen: an iPhone in Safari in landscape.
    let short = (pn.bottom - pn.y) / k < 320.0;
    // The readouts at `readout_size`, their labels at the one text size.
    let ts = text_size(app);
    let (value, label) = (readout_size(app), ts);
    let room = pn.width - 2.0 * pn.margin;
    // As few rows as fit, as even as they can be: a cell holds five
    // characters of a readout (+0.0%) or the longest label shown, the
    // font 7/8 of its cap wide.
    let longest = shown(app).iter().map(|(_, l)| drawn_len(&lang::say(l))).max().unwrap_or(6) as f32;
    let fits = (5.0 * value).max(longest * label) * 7.0 / 8.0 + 8.0 * k;
    let most = ((room / fits).floor() as usize).clamp(1, n.max(1));
    let rows = n.div_ceil(most);
    let per_row = n.div_ceil(rows.max(1)).max(1);
    let cell = (room / per_row as f32).min(fits * 1.25);
    let row_height = value + label + if short { 6.0 } else { 9.0 } * k;
    let height = rows as f32 * row_height + 6.0 * k;
    let width = cell * per_row as f32 + 12.0 * k;
    let left = pn.left + (pn.width - width) / 2.0;
    // At the foot of the column, above the notice's line, so that the
    // top of the picture is clear (`OVERLAY`); else at its top.
    let top = if OVERLAY.touch_at_bottom { pn.bottom - 12.0 * k - 6.0 * k - height } else { pn.y + 6.0 * k };
    let cells = (0..n)
        .map(|i| {
            let (row, column) = (i / per_row, i % per_row);
            let in_row = (n - row * per_row).min(per_row);
            let x = left + 6.0 * k + (column as f32 + 0.5 + (per_row - in_row) as f32 / 2.0) * cell;
            (x, top + 6.0 * k + row as f32 * row_height, cell)
        })
        .collect();
    Strip { backing: [left, top, width, height], cells, value, label }
}

/// The strip without the touch controls, along the foot of the window: each
/// readout as wide as its longest value, in as many rows as they need.
fn desk_strip(app: &App) -> Strip {
    let (w, h) = (app.renderer.size().0 as f32, app.renderer.size().1 as f32);
    let s = (h / 800.0).clamp(0.65, 1.5);
    let (value, label) = (readout_size(app), text_size(app));
    let needs: Vec<f32> = shown(app)
        .iter()
        .map(|(id, name)| {
            let longest = match *id {
                "rpm" if app.hud.text(id).contains('/') => 7,
                "vs" | "gear" | "trim" => 6,
                "alt" => 5,
                "g" | "rpm" => 4,
                _ => 3,
            };
            (longest as f32 * value).max(drawn_len(&lang::say(name)) as f32 * label) * 7.0 / 8.0 + 0.5 * value
        })
        .collect();
    let room = w - 40.0;
    let wide = |cells: &[f32]| cells.iter().sum::<f32>();
    let per_row = (1..=needs.len()).map(|rows| needs.len().div_ceil(rows)).find(|&n| needs.chunks(n).all(|c| wide(c) <= room)).unwrap_or(1);
    // As far apart as in a wide window, where there is room.
    let cells: Vec<f32> = needs.iter().map(|n| n.max(74.0 * s)).collect();
    let cells = if cells.chunks(per_row).all(|c| wide(c) <= room) { cells } else { needs };
    let rows = cells.chunks(per_row);
    let (count, pitch) = (rows.len(), 56.0 * s);
    let width = rows.clone().map(wide).fold(0.0, f32::max);
    let top = |row: usize| h - 73.0 * s - (count - 1 - row) as f32 * pitch;
    let places = rows.enumerate().flat_map(|(row, cells)| {
        let left = (w - wide(cells)) / 2.0;
        (0..cells.len()).map(move |i| (left + wide(&cells[..i]) + cells[i] / 2.0, top(row), cells[i]))
    });
    let height = 62.0 * s + count.saturating_sub(1) as f32 * pitch;
    Strip { cells: places.collect(), backing: [(w - width) / 2.0 - 12.0 * s, h - 24.0 * s - height, width + 24.0 * s, height], value, label }
}

/// The line above the instruments, of the brakes and the autopilot.
fn above_strip(app: &App) -> f32 {
    let pn = panel(app);
    if !pn.touch {
        return desk_strip(app).backing[1] - 31.0 * (app.renderer.size().1 as f32 / 800.0).clamp(0.65, 1.5);
    }
    let b = touch_strip(app, shown(app).len()).backing;
    if OVERLAY.touch_at_bottom { b[1] - text_size(app) - 8.0 * pn.k } else { b[1] + b[3] + 22.0 * pn.k }
}

/// With the touch controls, the line of the frame rate: upright under
/// the instruments, in landscape at the column's foot.
fn rate_y(app: &App, pn: &Panel) -> Option<f32> {
    pn.touch.then(|| {
        if pn.portrait && app.pause.is_none() && !OVERLAY.touch_at_bottom {
            let n = shown(app).len();
            let b = touch_strip(app, n).backing;
            b[1] + b[3] + 8.0 * pn.k
        } else {
            pn.bottom - 12.0 * pn.k
        }
    })
}

/// The instruments the strip shows, in its order, with their labels.
const STRIP: [(&str, &str); 13] = [
    ("ias", "IAS KT"),
    ("alt", "ALT FT"),
    ("hdg", "HDG"),
    ("vs", "VS FPM"),
    ("g", "G"),
    ("thr", "THR %"),
    ("collective", "COLLECTIVE %"),
    ("rotor", "ROTOR %"),
    ("rpm", "RPM"),
    ("trim", "TRIM"),
    ("flaps", "FLAPS"),
    ("gear", "GEAR"),
    ("airbrake", "AIRBRAKE"),
];

/// With the touch controls, the strip shows only these: fewer is better
/// on a phone, and a tablet keeps the same so that one strip is learnt.
/// The throttle or the collective is on the slider; RPM on the cockpit's tachometer;
/// the gear and the airbrake in Aircraft Actions (MORE); G only on a
/// desktop's strip.
const TOUCH_READOUTS: [&str; 7] = ["ias", "alt", "hdg", "vs", "rotor", "trim", "flaps"];

/// With the touch controls on a phone held upright, the strip shows
/// only these four, which fit one row of the narrow band above the
/// controls. A tablet upright keeps `TOUCH_READOUTS`.
const UPRIGHT_READOUTS: [&str; 4] = ["ias", "alt", "hdg", "vs"];

/// The instruments the strip shows now: those the aircraft has, and with
/// the touch controls only `TOUCH_READOUTS`, upright `UPRIGHT_READOUTS`.
fn shown(app: &App) -> Vec<&'static (&'static str, &'static str)> {
    let touch = crate::touch::layout(app).map(|l| l.portrait && !l.tablet);
    let wanted = |id: &str| match touch {
        None => true,
        Some(true) => UPRIGHT_READOUTS.contains(&id),
        Some(false) => TOUCH_READOUTS.contains(&id),
    };
    STRIP.iter().filter(|(id, _)| !app.hud.text(id).is_empty() && wanted(id)).collect()
}

/// Where the menu's rows (from the `first` shown), the instruments'
/// strip, the Aircraft Actions list and its rows are drawn with the
/// touch controls shown, CSS pixels as [left, top, right, bottom], for
/// the tests that hold them clear of the controls and tap them.
pub(crate) fn drawn(app: &App, css: f64) -> serde_json::Value {
    let w = app.renderer.size().0 as f32;
    if css <= 0.0 || w <= 0.0 {
        return serde_json::Value::Null;
    }
    let k = w / css as f32;
    let css_rect = |l: f32, t: f32, width: f32, height: f32| [l / k, t / k, (l + width) / k, (t + height) / k];
    let first = app.pause.as_ref().map(|_| geometry(app).4);
    let rows: Vec<[f32; 4]> = match &app.pause {
        Some(p) => {
            let r = rows(app);
            let (s, top, height, capacity, start) = geometry(app);
            let row_width = row_width(app, p);
            (start..r.len().min(start + capacity))
                .map(|j| {
                    let (left, y, cell) = row_bounds(app, j, start, top, height);
                    let width = if typing(p) { cell } else { row_width };
                    css_rect(left, y - 9.0 * s, width, height - 2.0 * s)
                })
                .collect()
        }
        None => Vec::new(),
    };
    let strip = (app.pause.is_none() && !app.flight.actions.open && app.flight.camera != crate::flight::Camera::Cockpit && panel(app).touch).then(|| {
        let n = shown(app).len();
        let b = touch_strip(app, n).backing;
        css_rect(b[0], b[1], b[2], b[3])
    });
    let list_rows = session::actions::rows(&app.aircraft, &app.flight);
    let notes = action_notes(app, &list_rows);
    let labels = action_rows(&list_rows, &notes);
    let lines = render::ui::actions_lines(&labels);
    let place = (app.pause.is_none() && app.flight.actions.open).then(|| actions_place(app, lines)).flatten();
    let list = place.map(|(x, y, width, scale)| css_rect(x, y, width, lines * 30.0 * scale));
    // Each of the list's rows, as tall as its highlight.
    let list_rows: Vec<[f32; 4]> = place
        .map(|(x, y, width, scale)| render::ui::actions_tops(&labels, y, scale).into_iter().map(|at| css_rect(x, at - 7.0 * scale, width, 28.0 * scale)).collect())
        .unwrap_or_default();
    // What the strip shows, and its readouts' and labels' cap heights.
    let shows: Vec<&str> = shown(app).iter().map(|(_, label)| *label).collect();
    let sizes = [readout_size(app) / k, text_size(app) / k];
    serde_json::json!({"rows": rows, "first": first, "strip": strip, "list": list, "list_rows": list_rows, "shows": shows, "sizes": sizes})
}

/// Where the Paused screen draws the row whose label starts with
/// `label`, renderer pixels as [left, top, width, height], if it is in
/// view; and where the menu's panel is, as [left, top, width, bottom]
/// with whether the touch controls are shown.
pub(crate) fn row_place(app: &App, label: &str) -> Option<[f32; 4]> {
    let p = app.pause.as_ref()?;
    if p.screen != Screen::Root || typing(p) {
        return None;
    }
    let r = rows(app);
    let (s, top, height, capacity, start) = geometry(app);
    let label = lang::say(label);
    let j = r.iter().position(|row| row.label.starts_with(&*label))?;
    if j < start || j >= start + capacity {
        return None;
    }
    let (left, y, width) = row_bounds(app, j, start, top, height);
    Some([left, y - 9.0 * s, width, height - 2.0 * s])
}

pub(crate) fn menu_place(app: &App) -> ([f32; 4], bool) {
    let pn = panel(app);
    ([pn.left, pn.y, pn.width, pn.bottom], pn.touch)
}

/// Where the strip draws a readout, by its id, renderer pixels as
/// [left, top, width, height]: its value and label. `brake` is the
/// BRAKES word above the strip. None where it is not drawn: paused, in
/// the cockpit, behind the Actions list with the touch controls, or an
/// instrument the strip does not show now.
pub(crate) fn readout(app: &App, id: &str) -> Option<[f32; 4]> {
    if app.pause.is_some() || app.flight.camera == crate::flight::Camera::Cockpit {
        return None;
    }
    let h = app.renderer.size().1 as f32;
    let s = (h / 800.0).clamp(0.65, 1.5);
    let pn = panel(app);
    let ts = text_size(app);
    let visible = shown(app);
    // The brakes' line, and the autopilot's AP on it after BRAKES.
    if id == "brake" || id == "ap" {
        let text = if id == "ap" { "AP" } else { app.hud.text("brake") };
        if text.is_empty() {
            return None;
        }
        let y = above_strip(app);
        let font = render::ui::Font::DepartureMono;
        let x = if pn.touch { pn.left + pn.margin } else { 24.0 * s } + if id == "ap" { font.width("BRAKES", ts) + font.width("  ", ts) } else { 0.0 };
        return Some([x, y, font.width(text, ts), ts]);
    }
    let i = visible.iter().position(|(v, _)| *v == id)?;
    if pn.touch {
        if app.flight.actions.open {
            return None;
        }
        let t = touch_strip(app, visible.len());
        let (x, y, _) = t.cells[i];
        let width = 5.0 * t.value * 7.0 / 8.0 + 4.0 * pn.k;
        Some([x - width / 2.0, y, width, t.value + t.label + 4.0 * pn.k])
    } else {
        let (x, y, width) = desk_strip(app).cells[i];
        Some([x - width / 2.0, y - 9.0 * s, width, 54.0 * s])
    }
}

/// Each readout of the strip without the touch controls, for the tests:
/// its place as `readout` gives it, and how wide its value and its label
/// are drawn.
pub(crate) fn readouts(app: &App) -> Vec<(&'static str, [f32; 4], f32)> {
    let wide = |text: &str, size: f32| render::ui::Font::DepartureMono.width(text, size);
    shown(app)
        .iter()
        .filter_map(|(id, label)| Some((*id, readout(app, id)?, wide(app.hud.text(id), readout_size(app)).max(wide(label, text_size(app))))))
        .collect()
}

pub(crate) fn draw(app: &App, frame: &mut Frame) {
    let size = app.renderer.size();
    let (w, h) = (size.0 as f32, size.1 as f32);
    let s = (h / 800.0).clamp(0.65, 1.5);
    let pn = panel(app);
    // With the touch controls, text starts at the column's edge.
    let lx = |desktop: f32| if pn.touch { pn.left + pn.margin } else { desktop };
    let ts = text_size(app);
    if let Some(p) = &app.pause {
        let s = pn.s;
        let u = pn.u;
        let font = render::ui::Font::DepartureMono;
        // A light scrim over the frozen scene, which stays in view: the
        // text is on panels, not on it.
        frame.rect(0.0, 0.0, w, h, SCRIM);
        let r = rows(app);
        let f = focus(p).min(r.len() - 1);
        let (_, top, height, capacity, start) = geometry(app);
        let shown = r.len().saturating_sub(start).min(capacity) as f32;
        // Typing, the field's name after the screen's.
        let crumb = if typing(p) { format!("{} / {}", crumb(app, p.screen), r[0].label) } else { crumb(app, p.screen) };
        // The chip that says the flight is held, and where the menu is.
        let chip = |frame: &mut Frame, x: f32, y: f32| -> f32 {
            let width = font.width("PAUSED", ts) + 8.0 * u;
            frame.rect(x, y - 3.0 * u, width, ts + 6.0 * u, GOLD);
            frame.text(x + 4.0 * u, y, ts, "PAUSED", INK_ON_GOLD);
            x + width + 12.0 * u
        };
        if pn.touch {
            frame.rect(pn.left, pn.y, pn.width, pn.bottom - pn.y, PANEL);
            let x = chip(frame, lx(0.0), pn.y + 14.0 * s);
            frame.said(x, pn.y + 14.0 * s, ts, &crumb, DIM);
        } else {
            frame.rect(0.0, 0.0, w, pn.bar, PANEL);
            let y = (pn.bar - ts) / 2.0;
            let x = chip(frame, pn.left, y);
            frame.said(x, y, ts, &crumb, DIM);
            let (date, time) = menus::fields_for(app.flight.utc);
            let clock = format!("{date} {time}Z");
            let clock_x = w - pn.left - font.width(&clock, ts);
            frame.text(clock_x, y, ts, &clock, DIM);
            // How many screens' changes Resume will apply.
            let staged = staged_screens(app, &p.draft).len();
            if staged > 0 {
                let said = format!("{staged} CHANGED");
                frame.text(clock_x - 24.0 * u - font.width(&said, ts), y, ts, &said, GOLD);
            }
            // The panel ends after its last row, and the note under it.
            let said = noted(app, p);
            let note = if said.is_empty() { 0.0 } else { ts + 16.0 * u };
            // Typing, the rows are the field's and the grid's (`row_bounds`).
            let grid_rows = editors::grid().iter().map(|k| k.2).max().unwrap_or(0) + 1;
            let lines = if typing(p) { 1.0 + grid_rows as f32 } else { shown };
            let end = (top - 9.0 * s + lines * height + 16.0 * u + note).min(h - 56.0 * u);
            frame.rect(pn.left, pn.y, pn.width, end - pn.y, PANEL);
            if !said.is_empty() {
                let chars = ((pn.width - 32.0 * s) / (7.0 * ts / 8.0)).floor().max(1.0) as usize;
                let line = wrap(&lang::say(said), chars, 1).remove(0);
                frame.said(pn.left + 16.0 * s, end - 16.0 * u - ts, ts, &line, GOLD);
            }
        }
        frame.text(
            if pn.touch { lx(0.0) } else { pn.left + 16.0 * s },
            pn.title_y,
            ts,
            &heading(app, p.screen),
            INK,
        );
        let (chart_shown, preview_shown) = beside(app, p);
        let row_width = row_width(app, p);
        for (j, row) in r.iter().enumerate().skip(start).take(capacity) {
            let (left, y, cell_width) = row_bounds(app, j, start, top, height);
            let cell_width = if typing(p) {
                cell_width
            } else {
                row_width
            };
            let row_top = y - 9.0 * s;
            let row_height = height - 2.0 * s;
            // The grid's keys, faintly, each a cap of its own.
            let key = typing(p) && j > 0;
            if key && j != f {
                frame.rect(left + u, row_top + u, cell_width - 2.0 * u, row_height - 2.0 * u, [1.0, 1.0, 1.0, 0.05]);
            }
            if j == f {
                frame.rect(left, row_top, cell_width, row_height, FOCUS);
                frame.rect(left, row_top, 3.0 * u, row_height, GOLD);
            }
            let inset = ends(app, p, row);
            let t = row_text(app, p, row, left + inset, row_top, cell_width - 2.0 * inset);
            if inset > 0.0 {
                frame.text(left + 16.0 * s, t.y, ts, "◄", DIM);
                frame.text(left + cell_width - 16.0 * s - 7.0 * ts / 8.0, t.y, ts, "►", DIM);
            }
            // Resume, the row most chosen, in amber.
            let ink = if matches!(row.action, Action::Resume) { GOLD } else { INK };
            if t.cells.is_empty() {
                for (i, line) in t.lines.iter().enumerate() {
                    frame.said(t.x, t.y + i as f32 * t.pitch, t.size, line, ink);
                }
            }
            for (xs, lines, dim) in &t.cells {
                for (i, (x, line)) in xs.iter().zip(lines).enumerate() {
                    frame.said(*x, t.y + i as f32 * t.pitch, t.size, line, if *dim { DIM } else { ink });
                }
            }
            // The value at the right, the unit after it dim; amber, and a
            // mark in the margin, where it is staged. What a screen holds
            // is dim on the row that opens it.
            // The value being typed, amber, the caret after it; a date's
            // or a time's, amber, the part being stepped on amber.
            let typed = typing(p) && j == 0;
            let parted = match (&p.edit, &row.action) {
                (Some((id, _, part)), Action::Field(f)) if !typing(p) && id == f => editors::parts(id).get(*part).copied(),
                _ => None,
            };
            if !row.value.is_empty() || typed {
                let right = left + cell_width - inset - 16.0 * s;
                let unit = if row.unit.is_empty() { 0.0 } else { font.width_said(&row.unit, ts) + 7.0 * ts / 8.0 };
                let x = right - unit - font.width_said(&row.value, ts);
                let color = if typed || parted.is_some() || row.staged || row.warn {
                    GOLD
                } else if matches!(row.action, Action::Screen(_) | Action::Url(_) | Action::None) {
                    DIM
                } else {
                    INK
                };
                let y = t.y + t.value_line as f32 * t.pitch;
                if let Some(on) = row.switch {
                    frame.switch(right, y, ts, on);
                } else {
                    frame.said(x, y, ts, &row.value, color);
                }
                if let Some((a, b)) = parted.filter(|&(_, b)| b <= row.value.len()) {
                    let hx = x + font.width_said(&row.value[..a], ts);
                    frame.rect(hx - u, y - 2.0 * u, font.width_said(&row.value[a..b], ts) + 2.0 * u, ts + 4.0 * u, GOLD);
                    frame.said(hx, y, ts, &row.value[a..b], INK_ON_GOLD);
                }
                if typed {
                    frame.rect(right - unit + u, y - 2.0 * u, 2.0 * u, ts + 4.0 * u, GOLD);
                }
                if !row.unit.is_empty() {
                    frame.said(right - font.width_said(&row.unit, ts), y, ts, &row.unit, DIM);
                }
            }
            if row.staged {
                frame.rect(left + 6.0 * u, row_top + (row_height - 4.0 * u) / 2.0, 4.0 * u, 4.0 * u, GOLD);
            }
            // How full a station is: a line along the row's foot, amber
            // past its limit.
            if let Some(full) = row.meter {
                let (x0, x1) = (left + 16.0 * s, left + cell_width - 16.0 * s);
                let y = row_top + row_height - 5.0 * u;
                frame.rect(x0, y, x1 - x0, 2.0 * u, [0.141, 0.188, 0.235, 1.0]);
                frame.rect(x0, y, (x1 - x0) * full.clamp(0.0, 1.0), 2.0 * u, if full > 1.0 { GOLD } else { [0.42, 0.49, 0.56, 1.0] });
            }
        }
        // Beside the panel on a desktop, one panel of its own: the
        // aircraft's picture and speeds, the runway with the wind, the
        // centre of gravity's envelope. With the touch controls, the
        // aircraft's in the column beside its rows.
        let side_x = pn.left + pn.width + 48.0 * u;
        let side_w = (400.0 * u).min(w - side_x - pn.left);
        let room = !pn.touch && side_w > 160.0 * u;
        if preview_shown && (pn.touch || room) {
            let selected = focused_aircraft(p, &r, f);
            let (x, y, width) = if pn.touch {
                (pn.left + pn.width * 0.59, top - 9.0 * s, (pn.width * 0.36).min(400.0 * s))
            } else {
                (side_x + 24.0 * u, pn.y + 24.0 * u, side_w - 48.0 * u)
            };
            let height = match p.previews.get(&selected) {
                Some(Some((iw, ih))) => width * (*ih as f32) / (*iw as f32),
                _ => 0.0,
            };
            let mut lines = vec![(app.entries[selected].icao_type.clone(), String::new())];
            lines.extend(speeds(&app.entries[selected]));
            let below = side_rows(&lines, width, ts, u).1;
            if room {
                frame.rect(side_x, pn.y, side_w, height + below + 64.0 * u, PANEL);
            }
            if height > 0.0 {
                frame.image(selected as u64, [x, y, width, height]);
            }
            let (drawn, _) = side_rows(&lines, width, ts, u);
            for (dx, dy, text, color) in drawn {
                frame.said(x + dx, y + height + 24.0 * u + dy, ts, &text, color);
            }
        }
        if p.screen == Screen::Pad && !typing(p) {
            let mut shown = crate::readout::shown(app);
            use crate::tune::Knob;
            shown.graph = matches!(r.get(f).map(|r| &r.action), Some(Action::Tune(Knob::Deadzone | Knob::Curve | Knob::Snap)));
            if room {
                // The panel first, as tall as the readout: measured by
                // drawing it once where it is not shown.
                let rect = [side_x, pn.y, side_w, h - pn.y];
                let height = crate::readout::draw(&mut Frame::new(app.renderer.size(), true), &shown, ts, u, rect);
                frame.rect(side_x, pn.y, side_w, height, PANEL);
                crate::readout::draw(frame, &shown, ts, u, rect);
            } else {
                // With the touch controls: beside the rows in landscape,
                // under them upright.
                let rect = if pn.portrait {
                    let y = top - 9.0 * s + r.len().min(capacity) as f32 * height + 8.0 * u;
                    [pn.left, y, pn.width, pn.bottom - y]
                } else {
                    let x = pn.left + pn.width * 0.54;
                    [x, top - 9.0 * s, pn.left + pn.width - x, pn.bottom - top]
                };
                crate::readout::draw(frame, &shown, ts, u, rect);
            }
        }
        if chart_shown && room {
            frame.rect(side_x, pn.y, side_w, 320.0 * u, PANEL);
            chart(frame, &p.draft, ts, u, [side_x + 64.0 * u, pn.y + 24.0 * u, side_w - 88.0 * u, 248.0 * u]);
        }
        if let Some(rect) = map_place(app, p) {
            let [x, y, w, h] = rect;
            frame.rect(x - 2.0 * u, y - 2.0 * u, w + 4.0 * u, h + 4.0 * u, PANEL);
            crate::map::draw(app, frame, rect, ts);
            crate::roam::draw(app, frame);
        }
        if p.screen == Screen::Airport && !typing(p) && room {
            let (airport, chosen) = p.draft.airport.as_ref().map_or((&app.airport, &app.runway), |(_, a, r)| (a, r));
            // The wind staged, as the runways' rows take it.
            let number = |k: &str| field(&p.draft, k).parse::<f64>().unwrap_or(0.0);
            let wind = (number("wind-from"), number("wind-speed"));
            frame.rect(side_x, pn.y, side_w, side_w, PANEL);
            runway_diagram(frame, airport, chosen, wind, ts, u, [side_x, pn.y, side_w, side_w]);
        }
        // The width the count takes from the note's line, if it is there.
        let mut beside_note = 0.0;
        if r.len() > capacity && !typing(p) {
            // The scroll track at the panel's right, in the rows' margin,
            // its thumb where the rows shown are in the list.
            let (track_y, track_h) = (top - 9.0 * s, capacity as f32 * height - 2.0 * s);
            let x = pn.left + pn.width - 7.0 * u;
            let thumb_h = (track_h * capacity as f32 / r.len() as f32).max(8.0 * u);
            let thumb_y = track_y + (track_h - thumb_h) * start as f32 / (r.len() - capacity) as f32;
            frame.rect(x, track_y, 2.0 * u, track_h, [DIM[0], DIM[1], DIM[2], 0.25]);
            frame.rect(x, thumb_y, 2.0 * u, thumb_h, DIM);
        }
        if r.len() > capacity {
            let count = format!("{} / {}", f + 1, r.len());
            let (x, y) = if pn.touch { touch_count(app, &pn, p, &count, ts) } else { (pn.left + pn.width - 16.0 * s - font.width(&count, ts), pn.title_y) };
            if pn.touch && y >= pn.bottom - 26.0 * s {
                beside_note = pn.left + pn.width - x + 12.0 * s;
            }
            frame.text(x, y, ts, &count, DIM);
        }
        if pn.touch {
            // The keys and buttons are not what a thumb works it by.
            // Wrapped to the column, two lines at most, clear of the
            // count: a long note ran on under the right side's controls.
            let size = ts;
            let chars = ((pn.width - pn.margin - beside_note) / (7.0 * size / 8.0)).floor().max(1.0) as usize;
            let note = wrap(&lang::say(noted(app, p)), chars, 2);
            for (i, line) in note.iter().enumerate() {
                frame.said(lx(0.0), pn.bottom - 26.0 * s - (note.len() - 1 - i) as f32 * 13.0 * s, size, line, GOLD);
            }
        } else {
            // What the keys or the pad last used do, as keycaps: no
            // sentences.
            let legend = legend(app, p);
            // Above the attribution, which keeps the foot.
            let y = h - 28.0 * u - ts;
            let mut x = pn.left;
            let own = app.pads.pad.as_ref().map(|pad| &pad.own).filter(|own| own.is_stick());
            for (key, does) in legend {
                let key = own.map_or(*key, |own| on_stick(own, key));
                let kw = font.width(key, ts) + 8.0 * u;
                let lw = font.width(does, ts) + 8.0 * u;
                frame.rect(x, y - 4.0 * u, kw + lw, ts + 8.0 * u, PANEL);
                for [a, b] in [[[x, y - 4.0 * u], [x + kw, y - 4.0 * u]], [[x, y + ts + 4.0 * u], [x + kw, y + ts + 4.0 * u]]] {
                    frame.line(a, b, u, DIM);
                }
                frame.line([x + u / 2.0, y - 4.0 * u], [x + u / 2.0, y + ts + 4.0 * u], u, DIM);
                frame.line([x + kw - u / 2.0, y - 4.0 * u], [x + kw - u / 2.0, y + ts + 4.0 * u], u, DIM);
                frame.text(x + 4.0 * u, y, ts, key, INK);
                frame.text(x + kw + 4.0 * u, y, ts, does, DIM);
                x += kw + lw + 16.0 * u;
            }
        }
    } else {
        // In the cockpit the panel has what the strip has. A crash has the
        // picture to itself (`ending`).
        let ends = crate::ending::shown(app).is_some();
        if app.flight.camera != crate::flight::Camera::Cockpit && !ends {
            let font = render::ui::Font::DepartureMono;
            // Keep the established strip order, labels, units and optional entries.
            let visible = shown(app);
            // With the touch controls the Aircraft Actions list has the
            // column, the strip's place too, while it is open: it shows the
            // trims and flaps it sets.
            if pn.touch {
                if !app.flight.actions.open {
                    let t = touch_strip(app, visible.len());
                    let [left, top, width, height] = t.backing;
                    // Over the picture: faint at the top, over the sky; at the
                    // foot, over the aircraft and the ground, dark enough that a
                    // white wing behind it does not take its labels.
                    let alpha = if OVERLAY.touch_at_bottom { 0.55 } else { 0.3 };
                    frame.rect(left, top, width, height, [0.02, 0.04, 0.07, alpha]);
                    for ((id, label), (x, y, _)) in visible.iter().zip(&t.cells) {
                        let text = app.hud.text(id);
                        frame.text(x - font.width(text, t.value) / 2.0, *y, t.value, text, INK);
                        frame.text(x - font.width(label, t.label) / 2.0, y + t.value + 3.0 * t.label / 7.5, t.label, label, DIM);
                    }
                }
            } else {
                let t = desk_strip(app);
                let [left, top, width, height] = t.backing;
                frame.rect(left, top, width, height, [0.02, 0.04, 0.07, 0.62]);
                for ((id, label), (x, y, _)) in visible.iter().zip(&t.cells) {
                    let text = app.hud.text(id);
                    frame.text(x - font.width(text, t.value) / 2.0, *y, t.value, text, INK);
                    frame.text(x - font.width(label, t.label) / 2.0, y + 29.0 * s, t.label, label, DIM);
                }
            }
            frame.text(
                lx(24.0 * s),
                above_strip(app),
                ts,
                app.hud.text("brake"),
                GOLD,
            );
        }
        let warning = app.hud.text("warning");
        if !warning.is_empty() && !ends {
            for (line, x, y) in crate::air_combat::warning(app, frame, warning, 2.0 * ts, warning_top(app, frame)) {
                frame.said(x, y, 2.0 * ts, &line, GOLD);
            }
        }
        // Build-supplied mandatory attribution remains visible on both platforms.
        for (i, id) in ["status", "setup", "pad-raw"].iter().enumerate() {
            for (j, line) in app.hud.text(id).lines().take(8).enumerate() {
                frame.text(
                    lx(24.0 * s),
                    55.0 * s + (i * 8 + j) as f32 * 1.5 * ts,
                    ts,
                    line,
                    DIM,
                );
            }
        }
    }
    // The autopilot's annunciation, on the brakes' line after BRAKES, in
    // every view: AP and the modes that fly green, those armed white, and
    // what is only selected dim; AP amber for a moment when it disconnects or cannot engage (`session::autopilot`), and dim
    // where the tutorial's autopilot step points to it. The autothrottle's
    // after it, the same way.
    let autopilot = &app.flight.autopilot;
    let amber = autopilot.amber(app.flight.state.time);
    let pointed = crate::tutorial::points_to_autopilot(app);
    let autothrottle = &app.flight.autothrottle;
    let throttle_amber = autothrottle.amber(app.flight.state.time);
    if app.pause.is_none() && crate::ending::shown(app).is_none() {
        let font = render::ui::Font::DepartureMono;
        let y = above_strip(app);
        let mut x = lx(24.0 * s) + font.width("BRAKES", ts) + font.width("  ", ts);
        if autopilot.engaged || amber || pointed {
            use session::autopilot::Stands;
            for (i, (text, stands)) in session::autopilot::annunciation(autopilot).iter().enumerate() {
                let color = match stands {
                    _ if amber && i == 0 => GOLD,
                    Stands::Short => GOLD,
                    Stands::Active if autopilot.engaged => GREEN,
                    Stands::Armed => INK,
                    _ => DIM,
                };
                frame.text(x, y, ts, text, color);
                x += font.width(text, ts) + font.width("  ", ts);
            }
        }
        if autothrottle.engaged() || throttle_amber {
            let text = match (autothrottle.speed, session::autopilot::thrust(autopilot)) {
                (None, _) => "AT".to_string(),
                (_, Some(session::autothrottle::Stop::Most)) => "AT CLIMB".to_string(),
                (_, Some(session::autothrottle::Stop::Idle)) => "AT IDLE".to_string(),
                (Some(speed), None) => format!("AT {}", speed.shown()),
            };
            frame.text(x, y, ts, &text, if throttle_amber { GOLD } else { GREEN });
        }
        if app.audio.refused() {
            let text = "CLICK FOR SOUND";
            let (left, wide) = (w - 24.0 * s - font.width(text, ts), font.width(text, ts));
            frame.rect(left - ts, y - ts / 2.0, wide + 2.0 * ts, 2.0 * ts, [0.02, 0.04, 0.07, 0.62]);
            frame.text(left, y, ts, text, GOLD);
        }
    }
    // The frame rate only with `?telemetry`, for whoever measures: it
    // is not the pilot's.
    if app.pause.is_none() && app.telemetry.is_some() {
        // With the touch controls, in the panel, clear of them.
        frame.text(
            if pn.touch { pn.left + pn.width - pn.margin - 60.0 * pn.k } else { w - 90.0 * s },
            rate_y(app, &pn).unwrap_or(22.0 * s),
            ts,
            &format!("{} FPS", app.hud.text("fps")),
            INK,
        );
    }
    let notice = app
        .credits
        .sources
        .iter()
        .filter_map(|c| c.attribution.as_deref())
        .collect::<Vec<_>>()
        .join(" / ");
    // On a small panel of its own, so that it reads over any picture.
    // At the foot of the screen, also with the touch controls.
    let (x, y) = (lx(20.0 * s), if pn.touch { h - 12.0 * pn.k } else { h - 14.0 * s });
    if !notice.is_empty() {
        let u = ts / 8.0;
        let width = render::ui::Font::DepartureMono.width(&notice, ts);
        frame.rect(x - 4.0 * u, y - 3.0 * u, width + 8.0 * u, ts + 6.0 * u, PANEL);
    }
    frame.text(x, y, ts, &notice, DIM);
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn watch_pointer(shared: &crate::Shared) {
    use wasm_bindgen::JsValue;
    let window = shared.borrow().window.clone();
    crate::listen(&window, "pointerdown", {
        let shared = shared.clone();
        move |event: web_sys::Event| {
            let get = |key: &str| crate::touch::number(event.as_ref(), key);
            let (x, y) = (get("clientX") as f32, get("clientY") as f32);
            let app = &mut *shared.borrow_mut();
            // While the mouse flies its buttons are its own (`mouse`).
            if app.mouse.state.captured {
                return;
            }
            let cw = app
                .window
                .inner_width()
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0) as f32;
            let ch = app
                .window
                .inner_height()
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0) as f32;
            let (w, h) = app.renderer.size();
            if crate::tutorial::point(app, x * w as f32 / cw, y * h as f32 / ch) || crate::air_combat::point(app, x * w as f32 / cw, y * h as f32 / ch) {
                event.prevent_default();
                return;
            }
            // A finger on the menu: a tap where it lifts, or a drag.
            let touch = js_sys::Reflect::get(event.as_ref(), &JsValue::from_str("pointerType")).ok().and_then(|t| t.as_string()).as_deref() == Some("touch");
            if touch && touch_down(app, get("pointerId") as i32, x * w as f32 / cw, y * h as f32 / ch) {
                event.prevent_default();
                return;
            }
            if pointer(app, x * w as f32 / cw, y * h as f32 / ch) {
                event.prevent_default();
            } else if js_sys::Reflect::get(event.as_ref(), &JsValue::from_str("pointerType")).ok().and_then(|t| t.as_string()).as_deref() == Some("mouse")
                && get("button") == 0.0
                && event.target().is_some_and(|t| JsValue::from(t) == JsValue::from(app.canvas.clone()))
            {
                // A click on the picture: the mouse flies.
                crate::mouse::request(app);
            }
        }
    });
    // A finger on the menu moving, and lifting; the mouse on its map.
    for name in ["pointermove", "pointerup", "pointercancel"] {
        let shared = shared.clone();
        crate::listen(&window, name, move |event: web_sys::Event| {
            let get = |key: &str| crate::touch::number(event.as_ref(), key);
            let touch = js_sys::Reflect::get(event.as_ref(), &JsValue::from_str("pointerType")).ok().and_then(|t| t.as_string()).as_deref() == Some("touch");
            let Ok(mut app) = shared.try_borrow_mut() else { return };
            let app = &mut *app;
            if app.pause.is_none() {
                return;
            }
            let id = if touch { get("pointerId") as i32 } else { crate::roam::MOUSE };
            let css = app.window.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1.0);
            let k = app.renderer.size().0 as f64 / css;
            let (x, y) = ((get("clientX") * k) as f32, (get("clientY") * k) as f32);
            let taken = match name {
                "pointermove" if touch => touch_move(app, id, x, y),
                // Let go of where the page did not see it.
                "pointermove" if get("buttons") == 0.0 && crate::roam::lost(app, id) => true,
                "pointermove" => crate::roam::moved(app, id, x, y),
                "pointerup" if touch => touch_up(app, id),
                "pointerup" => crate::roam::up(app, id),
                _ => crate::roam::lost(app, id) || app.pause.as_mut().is_some_and(|p| p.press.take().is_some()),
            };
            if taken {
                event.prevent_default();
            }
        });
    }
    let _ = window;
}

/// A platform-neutral inspection surface for end-to-end tests and hosts.
/// The screen's rows as they are drawn, for the tests: each one's
/// lines, the right end of its longest, and the characters the font
/// lacks of any row; renderer pixels, with the picture's width and the
/// panel's left and right. Every row, scrolled into view or not, as it
/// is drawn when it is: a long list is checked whole at once.
fn drawn_rows(app: &App, p: &State) -> serde_json::Value {
    let r = rows(app);
    let (s, top, height, _, start) = geometry(app);
    let width = row_width(app, p);
    let text = (0..r.len()).map(|j| {
        let (left, y, cell) = row_bounds(app, j, if typing(p) { start } else { j }, top, height);
        let cell = if typing(p) { cell } else { width };
        let inset = ends(app, p, &r[j]);
        let t = row_text(app, p, &r[j], left + inset, y - 9.0 * s, cell - 2.0 * inset);
        let longest = t.lines.iter().map(|l| drawn_len(l)).max().unwrap_or(0);
        let advance = 7.0 * t.size / 8.0;
        // A value ends at the row's right margin; a table's row where
        // its furthest line does.
        let right = if !t.cells.is_empty() {
            t.cells.iter().flat_map(|(xs, lines, _)| xs.iter().zip(lines).map(|(x, l)| x + drawn_len(l) as f32 * advance)).fold(t.x, f32::max)
        } else if r[j].value.is_empty() {
            t.x + longest as f32 * advance
        } else {
            left + cell - inset - 16.0 * s
        };
        serde_json::json!({"row": j, "lines": t.lines, "value": r[j].value, "unit": r[j].unit, "right": right, "ends": inset > 0.0})
    }).collect::<Vec<_>>();
    let missing = r.iter().filter_map(|row| {
        let m = render::ui::missing_glyphs(&row.text());
        (!m.is_empty()).then(|| serde_json::json!({"label": row.text(), "missing": m.iter().collect::<String>()}))
    }).collect::<Vec<_>>();
    let pn = panel(app);
    serde_json::json!({"text": text, "missing": missing, "width": app.renderer.size().0, "panel": [pn.left, pn.left + pn.width]})
}
/// What the panel beside the rows says, for the tests: on Aircraft the
/// focused aircraft's type and speeds, each its label and value three
/// spaces apart.
fn side(app: &App, p: &State) -> serde_json::Value {
    if p.screen != Screen::Aircraft || typing(p) {
        return serde_json::Value::Null;
    }
    let r = rows(app);
    let e = &app.entries[focused_aircraft(p, &r, focus(p).min(r.len() - 1))];
    serde_json::json!({"title": e.icao_type, "speeds": speeds(e).iter().map(|(l, v)| format!("{l}   {v}")).collect::<Vec<_>>()})
}
pub(crate) fn publish(app: &App) {
    let state=app.pause.as_ref().map(|p| {
        let actions=rows(app).iter().map(|r| {
            let (kind,value)=match &r.action {
                Action::Field(id)=>("field",id.clone()),Action::Aircraft(i)=>("aircraft",app.entries[*i].id.clone()),Action::Runway(id)=>("runway",id.clone()),
                Action::Preset(name)=>("preset",(*name).into()),Action::Resume=>("resume",String::new()),Action::Discard=>("discard",String::new()),Action::Mode=>("mode",p.draft.mode.id().into()),Action::EnemyFire=>("enemy-fire",String::new()),
                Action::Armament=>("armament",armament(app,&p.draft).map_or(String::new(),|a|a.id.clone())),
                Action::Lookup=>("lookup",String::new()),
                Action::NearbyAirport(code) => ("nearby-airport", code.clone()),
                _ => ("row", r.label.clone()),
            };
            // A row that opens a screen says which, by its title: tests
            // find it by that, not by its words.
            let screen = if let Action::Screen(s) = &r.action { Some(s.title()) } else { None };
            serde_json::json!({"kind":kind,"value":value,"label":r.text(),"staged":r.staged,"screen":screen})
        }).collect::<Vec<_>>();
        let loading=p.draft.base.description.loading.as_ref().map(|l| {
            let b=sim::loading::balance(l,p.draft.base.description.datum,&loads(&p.draft));
            serde_json::json!({"stations":l.stations.iter().map(|s|s.name.clone()).collect::<Vec<_>>(),"mass":b.mass,"arm":b.arm,"within":l.envelopes.iter().map(|e|e.holds(&b)).collect::<Vec<_>>()})
        });
        let airport=p.draft.airport.as_ref().map(|(code,a,r)|serde_json::json!({"code":code,"name":a.name,"runway":r,"ends":a.runways.iter().flat_map(|r|r.ends.iter().map(|e|e.id.clone())).collect::<Vec<_>>()}));
        serde_json::json!({"screen":p.screen.title(),"airports_ready":app.index.is_some(),"focus":focus(p),"busy":p.busy,"note":noted(app,p),"fields":p.draft.fields,"entry":p.draft.entry,"previews":p.previews,"entries":app.entries,"credits":app.credits,"loading":loading,"airport":airport,"sun_elevation":time(&p.draft).map(|t|sky::day::sun_elevation(t,app.flight.state.pos).to_degrees()),"editing":p.edit.as_ref().map(|(id,value,part)|serde_json::json!({"id":id,"value":value,"part":(!typing(p)).then_some(*part)})),"actions":actions,"rows":rows(app).iter().map(Row::text).collect::<Vec<_>>(),"drawn":drawn_rows(app,p),"side":side(app,p)})
    });
    platform::set_body(
        &app.window,
        "data-pause",
        state.as_ref().map(|s| s.to_string()).as_deref(),
    );
    // The Gamepad screen's live readout, for the page's tests.
    let readout = app.pause.as_ref().filter(|p| p.screen == Screen::Pad).map(|_| crate::readout::published(&crate::readout::shown(app)).to_string());
    platform::set_body(&app.window, "data-readout", readout.as_deref());
    platform::set_body(
        &app.window,
        "data-weather",
        serde_json::to_string(&app.flight.weather).ok().as_deref(),
    );
}
