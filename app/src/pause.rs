//! Shared pause transaction, navigation and GPU layout for browser and native.
//! Screen navigation never mutates the flight. Resume prepares every asset
//! before committing the draft; failures leave the draft available to correct.
use crate::{App, Command, Visual, assets, menus, platform};
use render::ui::Frame;
use std::collections::HashMap;

const INK: [f32; 4] = [0.91, 0.94, 0.97, 1.0];
const DIM: [f32; 4] = [0.58, 0.67, 0.75, 1.0];
const GOLD: [f32; 4] = [1.0, 0.73, 0.34, 1.0];
const NEARBY_AIRPORT_RADIUS_NM: f64 = 25.0;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Screen {
    Root,
    Aircraft,
    Airport,
    NearbyAirports,
    Weather,
    Time,
    Loading,
    Help,
    Credits,
    Restart,
}
impl Screen {
    fn title(self) -> &'static str {
        match self {
            Self::Root => "Paused",
            Self::Aircraft => "Aircraft",
            Self::Airport => "Airport / runway",
            Self::NearbyAirports => "Nearby Airports",
            Self::Weather => "Weather",
            Self::Time => "Time of day",
            Self::Loading => "Weight & balance",
            Self::Help => "Controls / help",
            Self::Credits => "Credits",
            Self::Restart => "Restart flight",
        }
    }
}
#[derive(Clone)]
struct Draft {
    entry: usize,
    base: sim::Aircraft,
    fields: HashMap<String, String>,
    loads: sim::loading::Loads,
    airport: Option<(String, session::airport::Airport, String)>,
    restart: bool,
    aircraft_restart: bool,
    utc: f64,
}
pub(crate) struct State {
    screen: Screen,
    focus: HashMap<Screen, usize>,
    draft: Draft,
    edit: Option<(String, String, usize)>,
    pub(crate) busy: bool,
    note: String,
    help_page: usize,
    previews: HashMap<usize, Option<(u32, u32)>>,
    nearby_airports: Option<Vec<Row>>,
}
struct WeatherPreset {
    name: &'static str,
    fields: &'static [(&'static str, &'static str)],
}

const WEATHER_PRESETS: &[WeatherPreset] = &[
    WeatherPreset {
        name: "Clear and calm",
        fields: &[
            ("wind-from", "0"), ("wind-speed", "0"), ("temperature", "18"),
            ("pressure", "1013"), ("visibility", "80"), ("aerosol", "continental-clean"),
            ("haze-height", "1200"), ("clouds", ""), ("marine", "none"),
        ],
    },
    WeatherPreset {
        name: "Coastal marine layer",
        fields: &[
            ("wind-from", "280"), ("wind-speed", "12"), ("temperature", "14"),
            ("pressure", "1016"), ("visibility", "12"), ("aerosol", "maritime-clean"),
            ("haze-height", "600"), ("clouds", ""), ("marine", "427,300"),
        ],
    },
    WeatherPreset {
        name: "Scattered cumulus",
        fields: &[
            ("wind-from", "280"), ("wind-speed", "8"), ("temperature", "20"),
            ("pressure", "1015"), ("visibility", "60"), ("aerosol", "continental-average"),
            ("haze-height", "1200"), ("clouds", "SCT035CU/065"), ("marine", "none"),
        ],
    },
    WeatherPreset {
        name: "High scattered cirrus",
        fields: &[
            ("wind-from", "270"), ("wind-speed", "5"), ("temperature", "18"),
            ("pressure", "1016"), ("visibility", "80"), ("aerosol", "continental-clean"),
            ("haze-height", "1200"), ("clouds", "SCT250CI/300"), ("marine", "none"),
        ],
    },
];

#[derive(Clone)]
enum Action {
    Screen(Screen),
    Resume,
    Setup,
    HelpPage(usize),
    Url(String),
    Sound,
    Fullscreen,
    Discard,
    Aircraft(usize),
    Field(String),
    Runway(String),
    Lookup,
    NearbyAirport(String),
    Preset(&'static str),
    WeatherPreset(&'static WeatherPreset),
    Restart(bool),
    Back,
    Char(char),
    Erase,
    Done,
    None,
}
#[derive(Clone)]
struct Row {
    label: String,
    action: Action,
}
fn row(label: impl Into<String>, action: Action) -> Row {
    Row {
        label: label.into(),
        action,
    }
}
fn draft(app: &App) -> Draft {
    let w = app.flight.weather;
    let speed = w.wind.truncate().length();
    let from = if speed > 1e-9 {
        (-w.wind.y).atan2(-w.wind.x).to_degrees().rem_euclid(360.0)
    } else {
        0.0
    };
    let (date, time) = menus::fields_for(app.flight.utc);
    let mut fields: HashMap<String, String> = [
        ("date", date),
        ("time", time),
        ("airport-code", app.code.clone()),
        ("wind-from", format!("{from:.0}")),
        ("wind-speed", format!("{:.1}", speed / menus::KNOT)),
        (
            "temperature",
            format!(
                "{:.1}",
                sim::atmosphere::SEA_LEVEL_TEMPERATURE + w.temperature_offset - 273.15
            ),
        ),
        ("pressure", format!("{:.0}", w.sea_level_pressure / 100.0)),
        (
            "visibility",
            format!("{:.1}", w.aerosol.visibility / 1000.0),
        ),
        ("aerosol", w.aerosol.kind.id().into()),
        ("haze-height", format!("{:.0}", w.aerosol.scale_height)),
        ("clouds", w.clouds.layers_text()),
        (
            "marine",
            w.clouds.marine.map_or("none".into(), |m| {
                format!("{},{}", m.inversion, m.thickness)
            }),
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v))
    .collect();
    let loads = crate::current_loads(app);
    load_fields(&app.base, &loads, &mut fields);
    Draft {
        entry: app.entry,
        base: app.base.clone(),
        fields,
        loads,
        airport: None,
        restart: false,
        aircraft_restart: false,
        utc: app.flight.utc,
    }
}
fn load_fields(
    base: &sim::Aircraft,
    loads: &sim::loading::Loads,
    fields: &mut HashMap<String, String>,
) {
    if let Some(l) = &base.description.loading {
        for (i, s) in l.stations.iter().enumerate() {
            fields.insert(
                format!("load-{i}"),
                format!(
                    "{:.1}",
                    loads[i] / s.unit.as_ref().map_or(l.units.mass_kg, |(_, per)| *per)
                ),
            );
        }
    }
}
pub(crate) fn open(app: &mut App, screen: Screen) {
    if app.pause.is_none() {
        app.flight.reset_menu_input();
        app.renderer.reset_ui_capture();
        app.pause = Some(State {
            screen,
            focus: HashMap::new(),
            draft: draft(app),
            edit: None,
            busy: false,
            note: String::new(),
            help_page: 0,
            previews: HashMap::new(),
            nearby_airports: None,
        });
    } else if let Some(p) = &mut app.pause {
        if !p.busy {
            p.screen = screen;
            p.edit = None;
        }
    }
    if screen == Screen::NearbyAirports {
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
    if matches!(screen, Screen::Airport | Screen::NearbyAirports)
        && app.index.is_none()
        && !app.index_asked
    {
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
                    }
                    Err(e) => {
                        if let Some(p) = &mut app.pause {
                            p.note = format!("Airport index: {e:?}");
                        }
                    }
                }
                app.rested = None;
                publish(&app);
            }
        });
    }
    if screen == Screen::Aircraft {
        thumbnails(app);
    }
    publish(app);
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
                row(
                    format!("{}  {nm:.1} NM  {}", airport.icao, airport.name),
                    Action::NearbyAirport(airport.icao.clone()),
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
                .ok_or_else(|| platform::error("Thumbnail too large"))?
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
            .ok_or_else(|| platform::error("Thumbnail too large"))?
    ];
    let info = reader.next_frame(&mut buffer).map_err(platform::error)?;
    let mut rgba = Vec::with_capacity(info.width as usize * info.height as usize * 4);
    for p in buffer[..info.buffer_size()].chunks_exact(info.color_type.samples()) {
        match info.color_type {
            png::ColorType::Rgb => rgba.extend([p[0], p[1], p[2], 255]),
            png::ColorType::Rgba => rgba.extend(p),
            png::ColorType::Grayscale => rgba.extend([p[0], p[0], p[0], 255]),
            png::ColorType::GrayscaleAlpha => rgba.extend([p[0], p[0], p[0], p[1]]),
            _ => return Err(platform::error("Unsupported thumbnail format")),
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
                    Err(e) => app.pause.as_mut().unwrap().note = format!("Preview: {e:?}"),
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
pub(crate) fn back(app: &mut App) {
    if let Some(p) = &mut app.pause {
        if p.busy {
            return;
        }
        if p.edit.take().is_some() {
            return;
        }
        match p.screen {
            Screen::Root => resume(app),
            Screen::NearbyAirports => open(app, Screen::Airport),
            _ => open(app, Screen::Root),
        }
    } else {
        open(app, Screen::Root)
    }
}
fn field(d: &Draft, key: &str) -> String {
    d.fields.get(key).cloned().unwrap_or_default()
}
fn rows(app: &App) -> Vec<Row> {
    let p = app.pause.as_ref().unwrap();
    if let Some((_, text, _)) = &p.edit {
        let mut rows = vec![
            row(format!("Value: {text}"), Action::None),
            row("Done", Action::Done),
            row("Delete last character", Action::Erase),
        ];
        rows.extend(
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 .,:/-+"
                .chars()
                .map(|c| {
                    row(
                        if c == ' ' {
                            "Space".into()
                        } else {
                            c.to_string()
                        },
                        Action::Char(c),
                    )
                }),
        );
        return rows;
    }
    let d = &p.draft;
    let fields = |list: &[(&str, &str)]| {
        list.iter()
            .map(|(id, label)| {
                row(
                    format!("{label}   {}", field(d, id)),
                    Action::Field((*id).into()),
                )
            })
            .collect::<Vec<_>>()
    };
    let mut out = match p.screen {
        Screen::Root => {
            let mut rows = vec![
                row("Resume / apply staged changes", Action::Resume),
                row("Aircraft", Action::Screen(Screen::Aircraft)),
                row("Airport / runway", Action::Screen(Screen::Airport)),
                row("Weather", Action::Screen(Screen::Weather)),
                row("Time of day", Action::Screen(Screen::Time)),
                row("Weight & balance", Action::Screen(Screen::Loading)),
                row("Controls / help", Action::Screen(Screen::Help)),
                row("Credits", Action::Screen(Screen::Credits)),
                row("Discard staged changes", Action::Discard),
                row("Restart flight", Action::Screen(Screen::Restart)),
            ];
            // Only where the page can go full screen and out again
            // (`fullscreen`): not natively, nor in the Deck's kiosk.
            if crate::fullscreen::available(&app.window) {
                let label = if crate::fullscreen::active(&app.window) { "Full screen: on" } else { "Full screen: off" };
                rows.insert(7, row(label, Action::Fullscreen));
            }
            rows
        }
        Screen::Aircraft => app
            .entries
            .iter()
            .enumerate()
            .flat_map(|(i, e)| {
                let mut r = vec![row(
                    format!(
                        "{}{}  {}",
                        if i == d.entry { "> " } else { "" },
                        e.name,
                        e.icao_type
                    ),
                    Action::Aircraft(i),
                )];
                r.extend(e.speeds.iter().map(|speed| {
                    let range = if speed.low == speed.high {
                        format!("{:.0}", speed.high)
                    } else {
                        format!("{:.0}-{:.0}", speed.low, speed.high)
                    };
                    let mach = speed.mach.map_or(String::new(), |m| format!(" / M {m:.2}"));
                    let altitude = speed
                        .altitude_ft
                        .map_or(String::new(), |ft| format!(" at {ft:.0} ft"));
                    row(
                        format!(
                            "  {} {}: {range} {}{mach}{altitude}",
                            speed.symbol.as_deref().unwrap_or(""),
                            speed.kind.replace('_', " "),
                            speed.unit
                        ),
                        Action::None,
                    )
                }));
                r
            })
            .collect(),
        Screen::Airport => {
            let mut r = fields(&[("airport-code", "Airport code")]);
            r.push(row("Find airport", Action::Lookup));
            r.push(row("Nearby Airports", Action::Screen(Screen::NearbyAirports)));
            let (airport, chosen) = d
                .airport
                .as_ref()
                .map(|(_, a, r)| (a, r))
                .unwrap_or((&app.airport, &app.runway));
            r.push(row(airport.name.clone(), Action::None));
            for runway in &airport.runways {
                for end in &runway.ends {
                    r.push(row(
                        format!(
                            "{}Runway {}",
                            if &end.id == chosen { "> " } else { "" },
                            end.id
                        ),
                        Action::Runway(end.id.clone()),
                    ));
                }
            }
            r
        }
        Screen::NearbyAirports => p.nearby_airports.clone().unwrap_or_else(|| {
            let status = if app.index_asked {
                "Loading airports..."
            } else {
                "Airport list unavailable"
            };
            vec![row(status, Action::None)]
        }),
        Screen::Weather => {
            let mut r = fields(&[
                ("wind-from", "Wind from / deg true"),
                ("wind-speed", "Wind speed / kt"),
                ("temperature", "Sea level temperature / C"),
                ("pressure", "Sea level pressure / hPa"),
                ("visibility", "Visibility / km"),
                ("aerosol", "Haze type"),
                ("haze-height", "Haze scale height / m"),
                ("clouds", "Cloud groups / hundreds ft MSL"),
                ("marine", "Marine inversion,thickness / m"),
            ]);
            for preset in WEATHER_PRESETS {
                r.push(row(format!("Preset / {}", preset.name), Action::WeatherPreset(preset)));
            }
            let w = weather(d, &app.flight.weather);
            r.push(row(
                format!(
                    "ISA {:+.0} C / QNH {:.0} hPa / haze optical depth {:.2} at 550 nm",
                    w.temperature_offset,
                    w.sea_level_pressure / 100.0,
                    sky::atmosphere::aerosol_optical_depth(&w)
                ),
                Action::None,
            ));
            r.push(row(
                "Clouds: SCT035CU BKN080SC/095; marine: none or 427,300",
                Action::None,
            ));
            r
        }
        Screen::Time => {
            let mut r = fields(&[("date", "Date / UTC"), ("time", "Time / UTC")]);
            let elevation = sky::day::sun_elevation(time(d).unwrap_or(d.utc), app.flight.state.pos)
                .to_degrees();
            r.push(row(
                format!("Sun {elevation:+.0} deg above horizon at aircraft"),
                Action::None,
            ));
            for name in ["dawn", "noon", "dusk", "night"] {
                r.push(row(name, Action::Preset(name)));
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
                        row(
                            format!(
                                "{}   {} {}{}",
                                s.name,
                                field(d, &format!("load-{i}")),
                                s.unit
                                    .as_ref()
                                    .map_or(l.units.mass.as_str(), |(name, _)| name.as_str()),
                                s.max.map_or(String::new(), |m| format!(
                                    " (max {:.0})",
                                    m / s.unit.as_ref().map_or(l.units.mass_kg, |(_, per)| *per)
                                ))
                            ),
                            Action::Field(format!("load-{i}")),
                        )
                    })
                    .collect::<Vec<_>>();
                let loads = loads(d);
                let b = sim::loading::balance(l, d.base.description.datum, &loads);
                r.push(row(
                    format!(
                        "Total {:.0} {} / CG {:.1} {} aft of datum",
                        b.mass / l.units.mass_kg,
                        l.units.mass,
                        b.arm / l.units.arm_m,
                        l.units.arm
                    ),
                    Action::None,
                ));
                for e in &l.envelopes {
                    let why = if e.holds(&b) {
                        "within limits".to_string()
                    } else if b.mass > e.max_mass() {
                        format!(
                            "{:.0} {} over its maximum weight",
                            (b.mass - e.max_mass()) / l.units.mass_kg,
                            l.units.mass
                        )
                    } else {
                        let (forward, aft) = e.limits(b.mass);
                        let (off, side) = if b.arm < forward {
                            (forward - b.arm, "forward of")
                        } else {
                            (b.arm - aft, "aft of")
                        };
                        format!(
                            "{:.1} {} {side} its limit",
                            off / l.units.arm_m,
                            l.units.arm
                        )
                    };
                    r.push(row(format!("{} category: {why}", e.name), Action::None));
                }
                for name in sim::loading::overloads(l, &loads) {
                    r.push(row(format!("{name}: over its limit"), Action::None));
                }
                r
            } else {
                vec![row(
                    "This aircraft has no published loading data",
                    Action::None,
                )]
            }
        }
        Screen::Help => {
            if let Some(setup) = &app.setup {
                input::setup::panel(setup, app.saved.contains_key(&setup.id))
                    .lines()
                    .map(|s| row(s, Action::None))
                    .collect()
            } else {
                let mut r = vec![
                    row("Set up gamepad", Action::Setup),
                    row("Toggle sound", Action::Sound),
                ];
                let bindings = input::help(app.pads.pad.is_some());
                let pages = bindings.chunks(5).collect::<Vec<_>>();
                let page = p.help_page % pages.len();
                r.push(row(format!("Bindings {}/{}  /  Next page", page + 1, pages.len()),
                           Action::HelpPage((page + 1) % pages.len())));
                r.extend(pages[page].iter().map(|r| row(r.join("   "), Action::None)));
                r.push(row("Previous bindings page", Action::HelpPage((page + pages.len() - 1) % pages.len())));
                if !app.setup_note.is_empty() {
                    r.push(row(app.setup_note, Action::None));
                }
                r
            }
        }
        Screen::Credits => {
            let mut r = vec![row("Departure Mono / Helena Zhang / SIL OFL 1.1",
                                 Action::Url("https://departuremono.com/".into()))];
            for s in &app.credits.sources {
                r.push(row(
                    format!("{} / {} / {}", s.name, s.provider, s.licence),
                    Action::None,
                ));
                for line in [
                    Some(s.used_for.as_str()),
                    s.changes.as_deref(),
                    s.attribution.as_deref(),
                    s.attribution_url.as_deref(),
                    Some(s.url.as_str()),
                    s.licence_url.as_deref(),
                ] {
                    if let Some(line) = line {
                        r.push(row(
                            line,
                            if line.starts_with("https://") || line.starts_with("http://") {
                                Action::Url(line.into())
                            } else {
                                Action::None
                            },
                        ));
                    }
                }
            }
            for c in &app.credits.crates {
                r.push(row(
                    format!("{} {} / {}", c.name, c.version, c.licence),
                    Action::None,
                ));
            }
            r
        }
        Screen::Restart => vec![
            row("Restart is staged and takes effect on Resume", Action::None),
            row("Start on runway", Action::Restart(false)),
            row("Start in air / final", Action::Restart(true)),
        ],
    };
    if p.screen != Screen::Root {
        out.push(row("Back", Action::Back));
    }
    // (The edit grid returned above.)
    let width = line_chars(app, row_width(app, p));
    out.into_iter().flat_map(|r| split(r, width)).collect()
}
fn loads(d: &Draft) -> sim::loading::Loads {
    let Some(l) = &d.base.description.loading else {
        return d.loads;
    };
    let mut shown = HashMap::new();
    load_fields(&d.base, &d.loads, &mut shown);
    let fields = (0..l.stations.len())
        .map(|i| field(d, &format!("load-{i}")))
        .collect::<Vec<_>>();
    let parsed = menus::read_loads(l, &fields);
    std::array::from_fn(|i| {
        if i < fields.len() && shown.get(&format!("load-{i}")) != Some(&fields[i]) {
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
fn weather(d: &Draft, before: &sim::atmosphere::Weather) -> sim::atmosphere::Weather {
    menus::read_weather(
        before,
        &menus::WeatherFields {
            wind_from: field(d, "wind-from"),
            wind_speed: field(d, "wind-speed"),
            temperature: field(d, "temperature"),
            pressure: field(d, "pressure"),
            visibility: field(d, "visibility"),
            aerosol: field(d, "aerosol"),
            haze_height: field(d, "haze-height"),
            clouds: field(d, "clouds"),
            marine: field(d, "marine"),
        },
    )
}
fn activate(app: &mut App, action: Action) {
    if app.pause.as_ref().is_none_or(|p| p.busy) {
        return;
    }
    match action {
        Action::Screen(s) => open(app, s),
        Action::Setup => crate::set_up_pad(app),
        Action::HelpPage(n) => app.pause.as_mut().unwrap().help_page = n,
        Action::Url(url) => {
            if let Err(e) = platform::open_url(&app.window, &url) {
                app.pause.as_mut().unwrap().note = format!("Could not open link: {e:?}");
            }
        }
        Action::Sound => app.audio.toggle_mute(),
        Action::Fullscreen => crate::fullscreen::toggle(app),
        Action::Resume => resume(app),
        Action::Back => back(app),
        Action::Discard => {
            let d = draft(app);
            let p = app.pause.as_mut().unwrap();
            p.draft = d;
            p.note = "Staged changes discarded".into();
        }
        Action::Field(id) => {
            let p = app.pause.as_mut().unwrap();
            if id == "aerosol" {
                let all = sim::atmosphere::AerosolKind::ALL;
                let i = all
                    .iter()
                    .position(|k| k.id() == field(&p.draft, &id))
                    .unwrap_or(0);
                p.draft
                    .fields
                    .insert(id, all[(i + 1) % all.len()].id().into());
            } else {
                p.edit = Some((id.clone(), field(&p.draft, &id), 0));
            }
        }
        Action::Done => {
            let p = app.pause.as_mut().unwrap();
            let mut airport = false;
            if let Some((id, text, _)) = p.edit.take() {
                airport = id == "airport-code";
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
            p.note = "Loading aircraft details...".into();
            let weak = app.this.clone();
            let path = app.entries[entry].flight.clone();
            platform::spawn(async move {
                let result = assets::load_text(&path)
                    .await
                    .and_then(|s| sim::Aircraft::from_json(&s).map_err(platform::error));
                if let Some(shared) = weak.upgrade() {
                    let mut app = shared.borrow_mut();
                    if let Some(p) = &mut app.pause {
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
                                load_fields(&base, &p.draft.loads, &mut p.draft.fields);
                                p.draft.base = base;
                                p.note = "Aircraft staged".into();
                            }
                            Err(e) => p.note = format!("{e:?}"),
                        }
                    }
                }
            });
        }
        Action::Lookup | Action::NearbyAirport(_) => {
            let p = app.pause.as_mut().unwrap();
            if let Action::NearbyAirport(code) = &action {
                p.draft.fields.insert("airport-code".into(), code.clone());
            }
            let code = session::index::code(&field(&p.draft, "airport-code"));
            p.draft.airport = None;
            match (code, app.index.as_ref()) {
                (Some(code), Some(index)) => match index.airport(&code) {
                    Some(a) => {
                        let end = a
                            .into_wind(weather(&p.draft, &app.flight.weather).wind)
                            .map(|e| e.id.clone())
                            .unwrap_or_default();
                        p.note = format!("{} staged", a.name);
                        p.draft.airport = Some((code, a, end));
                    }
                    None => p.note = "Unknown airport code".into(),
                },
                (None, _) => p.note = "Airport code must contain four letters".into(),
                _ => p.note = "Airport index is still loading; try Find again".into(),
            }
            if matches!(action, Action::NearbyAirport(_)) {
                open(app, Screen::Airport);
                return;
            }
        }
        Action::Runway(end) => {
            let p = app.pause.as_mut().unwrap();
            if let Some((_, _, chosen)) = &mut p.draft.airport {
                *chosen = end;
            } else {
                p.draft.airport = Some((app.code.clone(), app.airport.clone(), end));
            }
            p.note = "Runway staged".into();
        }
        Action::WeatherPreset(preset) => {
            let p = app.pause.as_mut().unwrap();
            for &(key, value) in preset.fields {
                p.draft.fields.insert(key.into(), value.into());
            }
            p.note = format!("{} staged; Resume to apply", preset.name);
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
                p.note = "This solar event does not occur on this day".into();
            }
        }
        Action::Restart(air) => {
            let p = app.pause.as_mut().unwrap();
            p.draft.restart = true;
            p.draft.fields.insert("start-air".into(), air.to_string());
            p.note = "Restart staged; Resume to apply".into();
        }
        Action::None => {}
    }
    app.rested = None;
    publish(app);
}
fn resume(app: &mut App) {
    let Some(p) = &mut app.pause else { return };
    if p.busy {
        return;
    }
    p.busy = true;
    p.note = "Preparing staged changes...".into();
    let d = p.draft.clone();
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
                return Err(platform::error("Find a valid airport before resuming"));
            }
            let replacement = if changed {
                let (text, model) = futures_util::future::try_join(
                    assets::load_text(&paths.0),
                    crate::load_model(&paths.1),
                )
                .await?;
                let ac = sim::Aircraft::from_json(&text).map_err(platform::error)?;
                Some((text, model, ac))
            } else {
                None
            };
            if let Some((_, a, end)) = &d.airport {
                let site = a
                    .takeoff(end)
                    .ok_or_else(|| platform::error("Runway is unavailable"))?;
                let start = site.start();
                crate::tiles::load_at(&terrain, start.lat.to_degrees(), start.lon.to_degrees())
                    .await?;
            }
            Ok(replacement)
        }
        .await;
        let Some(shared) = weak.upgrade() else { return };
        let app = &mut *shared.borrow_mut();
        let result = (|| -> Result<(), platform::Error> {
            let replacement = prepared?;
            let w = weather(&d, &app.flight.weather);
            let utc = time(&d).ok_or_else(|| platform::error("Enter a valid UTC date and time"))?;
            if let Some((text, model, base)) = replacement {
                app.renderer.set_model(&model).map_err(platform::error)?;
                app.audio.set_aircraft(&base, &text);
                app.visual = Visual::new(model, &base);
                app.base = base.clone();
                app.aircraft = base;
                app.entry = d.entry;
            }
            let reposition = d.airport.is_some() || changed || d.restart || d.aircraft_restart;
            if let Some((code, airport, end)) = d.airport.clone() {
                app.site = airport.takeoff(&end).unwrap();
                app.code = code;
                app.airport = airport;
                app.runway = end;
                app.start.place = None;
                app.start.agl = 0.0;
                app.start.heading = None;
                app.start.airport = Some(app.code.clone());
                app.start.runway = Some(app.runway.clone());
            }
            let staged_loads = loads(&d);
            if changed {
                app.flight.loads = None;
            }
            if staged_loads != d.loads {
                crate::set_loads(app, Some(staged_loads));
            }
            app.flight.weather = w;
            app.flight.utc = utc;
            app.flight.paused = false;
            if reposition {
                let placing = if d.airport.is_none() && d.aircraft_restart && !d.restart {
                    crate::Placing::Start
                } else if field(&d, "start-air") == "true" {
                    crate::Placing::Command(Command::StartInAir)
                } else {
                    crate::Placing::Command(Command::StartOnRunway)
                };
                let before = app.flight;
                let cache = app.terrain.borrow();
                let flight = crate::with_earth(&app.geoid, &cache.tiles, w, |earth| crate::placed(app, earth, &before, placing));
                drop(cache);
                app.flight = flight;
                app.placing = Some(placing);
            }
            app.renderer
                .set_atmosphere(&crate::render_atmosphere(&app.atmosphere, &w));
            app.renderer
                .set_stars(&crate::render_stars(&app.stars, utc));
            #[cfg(target_arch = "wasm32")]
            {
                if d.airport.is_some() {
                    crate::remember(
                        &app.window,
                        &[
                            "aircraft", "airport", "runway", "lat", "lon", "agl", "heading",
                            "pitch",
                        ],
                        &[
                            ("aircraft", &app.entries[app.entry].id),
                            ("airport", &app.code),
                            ("runway", &app.runway),
                        ],
                    );
                } else if changed || d.aircraft_restart {
                    crate::remember(
                        &app.window,
                        &["aircraft"],
                        &[("aircraft", &app.entries[app.entry].id)],
                    );
                }
            }
            app.flight.reset_menu_input();
            app.pause = None;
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
                p.note = format!("Could not resume: {e:?}");
            }
        }
    });
}

fn focus(p: &State) -> usize {
    if let Some((_, _, i)) = &p.edit {
        *i
    } else {
        *p.focus.get(&p.screen).unwrap_or(&0)
    }
}
fn set_focus(p: &mut State, i: usize) {
    if let Some((_, _, focus)) = &mut p.edit {
        *focus = i;
    } else {
        p.focus.insert(p.screen, i);
    }
}
fn move_focus(app: &mut App, delta: isize) {
    let options = rows(app);
    let p = app.pause.as_mut().unwrap();
    for step in 1..=options.len() {
        let i = (focus(p) as isize + step as isize * delta).rem_euclid(options.len() as isize) as usize;
        if !matches!(options[i].action, Action::None) {
            set_focus(p, i);
            break;
        }
    }
}
fn edit_move(app: &mut App, delta: isize, vertical: bool) {
    let n = rows(app).len();
    let p = app.pause.as_mut().unwrap();
    let i = focus(p);
    let next = if !vertical {
        if i < 3 {
            if i == 1 { 2 } else { 1 }
        } else {
            3 + (i as isize - 3 + delta).rem_euclid((n - 3) as isize) as usize
        }
    } else if i < 3 {
        if delta > 0 {
            if i == 2 { 8 } else { 3 }
        } else {
            1
        }
    } else if delta < 0 {
        if i >= 13 {
            i - 10
        } else {
            if (i - 3) % 10 < 5 { 1 } else { 2 }
        }
    } else if i + 10 < n {
        i + 10
    } else {
        if (i - 3) % 10 < 5 { 1 } else { 2 }
    };
    set_focus(p, next.min(n - 1));
}
pub(crate) fn key(app: &mut App, code: &str, key: &str, repeat: bool) -> bool {
    if app.pause.is_some() && app.setup.is_some() {
        crate::during_setup(app, code);
        return true;
    }
    if app.pause.is_none() {
        if code == "Escape" {
            open(app, Screen::Root);
            return true;
        }
        return false;
    }
    if app.pause.as_ref().unwrap().busy {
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
    } else {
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
fn adjust(app: &mut App, delta: f64) {
    let r = rows(app);
    let p = app.pause.as_mut().unwrap();
    let i = focus(p).min(r.len() - 1);
    if let Action::Field(id) = &r[i].action {
        if let Ok(value) = field(&p.draft, id).parse::<f64>() {
            p.draft
                .fields
                .insert(id.clone(), format!("{}", value + delta));
        }
    }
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
        for button in [9, 1, 0, 12, 13, 14, 15] {
            if pad.buttons.get(button).copied().unwrap_or(0.0) > 0.5
                && before
                    .and_then(|p| p.buttons.get(button))
                    .copied()
                    .unwrap_or(0.0)
                    <= 0.5
            {
                edges.push(button);
            }
        }
    }
    for button in edges {
        if button == 9 {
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
        if button == 1 {
            back(app);
            break;
        }
        if button == 0 {
            let r = rows(app);
            let i = focus(app.pause.as_ref().unwrap()).min(r.len() - 1);
            activate(app, r[i].action.clone());
        } else if app.pause.as_ref().unwrap().edit.is_some() {
            edit_move(
                app,
                if button == 12 || button == 14 { -1 } else { 1 },
                button == 12 || button == 13,
            );
        } else {
            match button {
                12 => move_focus(app, -1),
                13 => move_focus(app, 1),
                14 => adjust(app, -1.0),
                15 => adjust(app, 1.0),
                _ => {}
            }
        }
    }
    publish(app);
    active || app.pause.is_some()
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
            Panel { s, left: r.left as f32 * k, width: r.width() as f32 * k, margin: 6.0 * k, top: y + 62.0 * s, reserve: 34.0 * s, touch: true, y, bottom: r.bottom as f32 * k, k, portrait }
        }
        None => Panel { s, left: 0.0, width: w, margin: 40.0 * s, top: 104.0 * s, reserve: 120.0 * s, touch: false, y: 0.0, bottom: h, k: 1.0, portrait: false },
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
    if app.pause.as_ref().unwrap().edit.is_some() {
        capacity = r.len();
    }
    let start = f.saturating_sub(capacity - 1);
    (scale, top, height, capacity, start)
}
fn row_bounds(app: &App, i: usize, start: usize, top: f32, height: f32) -> (f32, f32, f32) {
    let p = panel(app);
    let (left, width) = (p.left + p.margin, p.width - 2.0 * p.margin);
    if app.pause.as_ref().unwrap().edit.is_some() && i >= 3 {
        let cell = width / 10.0;
        (
            left + ((i - 3) % 10) as f32 * cell,
            top + (2 + (i - 3) / 10) as f32 * height,
            cell,
        )
    } else if app.pause.as_ref().unwrap().edit.is_some() && i > 0 {
        let cell = width / 2.0;
        (left + (i - 1) as f32 * cell, top + height, cell)
    } else {
        (left, top + (i - start) as f32 * height, width)
    }
}
pub(crate) fn pointer(app: &mut App, x: f32, y: f32) -> bool {
    if app.pause.is_none() {
        if x < 210.0 && y < 55.0 {
            open(app, Screen::Root);
            return true;
        }
        return false;
    }
    if app.pause.as_ref().unwrap().busy {
        return true;
    }
    let (scale, top, height, capacity, start) = geometry(app);
    if y < 55.0 * scale {
        back(app);
        return true;
    }
    let r = rows(app);
    for (i, row) in r.iter().enumerate().skip(start).take(capacity) {
        let (left, at, width) = row_bounds(app, i, start, top, height);
        if !matches!(row.action, Action::None) && x >= left && x < left + width && y >= at - 9.0 * scale && y < at + height - 9.0 * scale {
            set_focus(app.pause.as_mut().unwrap(), i);
            activate(app, row.action.clone());
            break;
        }
    }
    app.rested = None;
    publish(app);
    true
}
fn chart(frame: &mut Frame, d: &Draft) {
    let Some(l) = &d.base.description.loading else {
        return;
    };
    if l.envelopes.is_empty() {
        return;
    }
    let b = sim::loading::balance(l, d.base.description.datum, &loads(d));
    let balance_point = [b.mass, b.arm];
    let points = l
        .envelopes
        .iter()
        .flat_map(|e| e.forward.iter().chain(&e.aft))
        .chain(std::iter::once(&balance_point));
    let (mut mass0, mut mass1, mut arm0, mut arm1) = (l.empty.mass, b.mass, b.arm, b.arm);
    for p in points {
        mass0 = mass0.min(p[0]);
        mass1 = mass1.max(p[0]);
        arm0 = arm0.min(p[1]);
        arm1 = arm1.max(p[1]);
    }
    let (dm, da) = (
        (mass1 - mass0).max(1.0) * 0.1,
        (arm1 - arm0).max(0.01) * 0.1,
    );
    let (mass0, mass1, arm0, arm1) = (mass0 - dm, mass1 + dm, arm0 - da, arm1 + da);
    let (w, h) = (frame.size.0 as f32, frame.size.1 as f32);
    let (left, top, width, height) = (w * 0.57, h * 0.28, w * 0.36, h * 0.34);
    let point = |mass: f64, arm: f64| {
        [
            left + ((arm - arm0) / (arm1 - arm0)) as f32 * width,
            top + height - ((mass - mass0) / (mass1 - mass0)) as f32 * height,
        ]
    };
    frame.text(left, top - 26.0, 10.0, "CENTRE OF GRAVITY ENVELOPE", DIM);
    frame.line([left, top], [left, top + height], 1.0, DIM);
    frame.line([left, top + height], [left + width, top + height], 1.0, DIM);
    for (i, e) in l.envelopes.iter().enumerate() {
        let mut outline: Vec<[f32; 2]> =
            e.forward.iter().rev().map(|p| point(p[0], p[1])).collect();
        outline.push(point(mass0, e.forward[0][1]));
        outline.push(point(mass0, e.aft[0][1]));
        outline.extend(e.aft.iter().map(|p| point(p[0], p[1])));
        if let Some(first) = outline.first().copied() {
            outline.push(first);
        }
        let color = if i % 2 == 0 {
            DIM
        } else {
            [0.45, 0.7, 0.67, 1.0]
        };
        for p in outline.windows(2) {
            frame.line(p[0], p[1], 1.5, color);
        }
    }
    let at = point(b.mass, b.arm);
    frame.rect(at[0] - 3.0, at[1] - 3.0, 6.0, 6.0, GOLD);
    frame.text(
        left,
        top + height + 18.0,
        9.0,
        &format!(
            "{:.1} - {:.1} {} aft of datum",
            arm0 / l.units.arm_m,
            arm1 / l.units.arm_m,
            l.units.arm
        ),
        DIM,
    );
    frame.text(
        left,
        top + height + 38.0,
        9.0,
        &format!(
            "{:.0} - {:.0} {}",
            mass0 / l.units.mass_kg,
            mass1 / l.units.mass_kg,
            l.units.mass
        ),
        DIM,
    );
}
const HUD_LABEL_HEIGHT: f32 = 8.0;

/// Whether the weight-and-balance chart, or the aircraft's picture, is
/// drawn beside the rows.
fn beside(app: &App, p: &State) -> (bool, bool) {
    let pn = panel(app);
    let w = app.renderer.size().0 as f32;
    (p.screen == Screen::Loading && p.edit.is_none() && w > 700.0 && !pn.touch,
     p.screen == Screen::Aircraft && p.edit.is_none())
}

/// How wide a row is drawn, renderer pixels: the panel's, or half of it
/// beside a chart or a picture.
fn row_width(app: &App, p: &State) -> f32 {
    let pn = panel(app);
    let (chart, preview) = beside(app, p);
    if chart || preview { pn.width * 0.52 } else { pn.width - 2.0 * pn.margin }
}

/// A row's label as drawn: from `x`, its first line's top at `y`, in
/// lines `pitch` apart, of letters `size` high.
struct RowText {
    x: f32,
    y: f32,
    size: f32,
    pitch: f32,
    lines: Vec<String>,
}

/// The most lines a row holds: three of the label's size, 12 apart, in
/// its 34.
const ROW_LINES: usize = 3;

/// A row's label laid out in the row: on one line if it fits, and else
/// wrapped onto as many as it needs, up to `ROW_LINES`, inside the
/// row's margins, never cut off: on a phone held upright a binding's
/// row ("R F   R1 L1 (tap/hold; …)   throttle up, down") is longer than
/// the screen is wide. A key of the edit grid is its one character.
fn row_text(app: &App, p: &State, label: &str, left: f32, row_top: f32, cell_width: f32) -> RowText {
    let s = panel(app).s;
    let size = HUD_LABEL_HEIGHT * s;
    let row_height = 36.0 * s - 2.0 * s;
    let x = left + 16.0 * s;
    let advance = 7.0 * size / 8.0;
    let mut label = label.to_string();
    if p.screen == Screen::Root && p.edit.is_none() {
        label.make_ascii_uppercase();
    }
    let lines = if p.edit.is_some() {
        let chars = ((cell_width - 16.0 * s) / advance).floor() as usize;
        vec![label.chars().take(chars).collect()]
    } else {
        wrap(&label, line_chars(app, cell_width), ROW_LINES)
    };
    let pitch = 12.0 * s;
    let block = size + (lines.len() - 1) as f32 * pitch;
    RowText { x, y: row_top + (row_height - block) * 0.5, size, pitch, lines }
}

/// How many characters a line of a row `cell_width` wide holds, with a
/// margin on the right as on the left.
fn line_chars(app: &App, cell_width: f32) -> usize {
    let s = panel(app).s;
    ((cell_width - 32.0 * s) / (7.0 * HUD_LABEL_HEIGHT * s / 8.0)).floor().max(1.0) as usize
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

/// A row too long for its lines (`ROW_LINES`) at the menu's width, as
/// rows of as many lines each, which do what it does: a credit's long
/// citation on a phone.
fn split(row: Row, width: usize) -> Vec<Row> {
    let all = lines(&row.label, width);
    if all.len() <= ROW_LINES {
        return vec![row];
    }
    all.chunks(ROW_LINES)
        .map(|chunk| {
            let (start, last) = (offset(&row.label, chunk[0]), chunk[chunk.len() - 1]);
            let end = offset(&row.label, last) + last.len();
            Row { label: row.label[start..end].to_string(), action: row.action.clone() }
        })
        .collect()
}

/// Where the Aircraft Actions list goes with the touch controls shown,
/// renderer pixels (left, top, width, scale): in the column between them,
/// as tall as the screen allows. None: where it always is.
pub(crate) fn actions_place(app: &App, rows: usize) -> Option<(f32, f32, f32, f32)> {
    let pn = panel(app);
    if !pn.touch {
        return None;
    }
    let y = pn.y + pn.margin;
    let scale = pn.s.min((pn.bottom - y - pn.margin) / ((rows as f32 + 2.0) * 30.0));
    Some((pn.left, y, pn.width, scale))
}

/// The instruments' strip with the touch controls shown: in rows within
/// the column between them, at sizes read on a phone, above the notice
/// at the foot. Renderer pixels: the backing (left, top, width,
/// height), each readout's middle and baseline, and the sizes of value
/// and label.
struct Strip {
    backing: [f32; 4],
    cells: Vec<(f32, f32)>,
    value: f32,
    label: f32,
}
fn touch_strip(app: &App, n: usize) -> Strip {
    let pn = panel(app);
    let k = pn.k;
    // Shorter on a short screen: an iPhone in Safari in landscape.
    let short = (pn.bottom - pn.y) / k < 320.0;
    let (value, label) = if short { (12.0 * k, 7.0 * k) } else { (14.0 * k, 7.5 * k) };
    let room = pn.width - 2.0 * pn.margin;
    // As few rows as fit, as even as they can be.
    let most = ((room / (if short { 54.0 } else { 60.0 } * k)).floor() as usize).clamp(1, n.max(1));
    let rows = n.div_ceil(most);
    let per_row = n.div_ceil(rows.max(1)).max(1);
    let cell = (room / per_row as f32).min(84.0 * k);
    let row_height = value + label + if short { 6.0 } else { 9.0 } * k;
    let height = rows as f32 * row_height + 6.0 * k;
    let width = cell * per_row as f32 + 12.0 * k;
    let left = pn.left + (pn.width - width) / 2.0;
    // At the top of the panel, where the picture is sky, not the aircraft.
    let top = pn.y + 6.0 * k;
    let cells = (0..n)
        .map(|i| {
            let (row, column) = (i / per_row, i % per_row);
            let in_row = (n - row * per_row).min(per_row);
            let x = left + 6.0 * k + (column as f32 + 0.5 + (per_row - in_row) as f32 / 2.0) * cell;
            (x, top + 6.0 * k + row as f32 * row_height)
        })
        .collect();
    Strip { backing: [left, top, width, height], cells, value, label }
}

/// With the touch controls, the line of the notice and the frame rate:
/// upright under the instruments, in landscape at the column's foot.
fn notice_y(app: &App, pn: &Panel) -> Option<f32> {
    pn.touch.then(|| {
        if pn.portrait && app.pause.is_none() {
            let n = STRIP.iter().filter(|(id, _)| !app.hud.text(id).is_empty()).count();
            let b = touch_strip(app, n).backing;
            b[1] + b[3] + 8.0 * pn.k
        } else {
            pn.bottom - 12.0 * pn.k
        }
    })
}

/// The instruments the strip shows, in its order, with their labels.
const STRIP: [(&str, &str); 14] = [
    ("ias", "IAS KT"),
    ("alt", "ALT FT"),
    ("hdg", "HDG"),
    ("vs", "VS FPM"),
    ("g", "G"),
    ("ceiling", "CEILING FT"),
    ("thr", "THR %"),
    ("rpm", "RPM"),
    ("trim", "TRIM"),
    ("aileron_trim", "AIL TRIM"),
    ("rudder_trim", "RUD TRIM"),
    ("flaps", "FLAPS"),
    ("gear", "GEAR"),
    ("airbrake", "AIRBRAKE"),
];

/// Where the menu's rows and the instruments' strip are drawn with the
/// touch controls shown, CSS pixels as [left, top, right, bottom], for
/// the tests that hold them clear of the controls.
pub(crate) fn drawn(app: &App, css: f64) -> serde_json::Value {
    let w = app.renderer.size().0 as f32;
    if css <= 0.0 || w <= 0.0 {
        return serde_json::Value::Null;
    }
    let k = w / css as f32;
    let css_rect = |l: f32, t: f32, width: f32, height: f32| [l / k, t / k, (l + width) / k, (t + height) / k];
    let rows: Vec<[f32; 4]> = match &app.pause {
        Some(p) => {
            let r = rows(app);
            let (s, top, height, capacity, start) = geometry(app);
            let row_width = panel(app).width - 2.0 * panel(app).margin;
            (start..r.len().min(start + capacity))
                .map(|j| {
                    let (left, y, cell) = row_bounds(app, j, start, top, height);
                    let width = if p.edit.is_some() { cell } else { row_width };
                    css_rect(left, y - 9.0 * s, width, height - 2.0 * s)
                })
                .collect()
        }
        None => Vec::new(),
    };
    let strip = (app.pause.is_none() && !app.flight.actions.open && app.flight.camera != crate::flight::Camera::Cockpit && panel(app).touch).then(|| {
        let n = STRIP.iter().filter(|(id, _)| !app.hud.text(id).is_empty()).count();
        let b = touch_strip(app, n).backing;
        css_rect(b[0], b[1], b[2], b[3])
    });
    let list = (app.pause.is_none() && app.flight.actions.open).then(|| {
        let n = session::actions::rows(&app.aircraft, &app.flight).len();
        actions_place(app, n).map(|(x, y, width, scale)| css_rect(x, y, width, (n as f32 + 2.0) * 30.0 * scale))
    }).flatten();
    serde_json::json!({"rows": rows, "strip": strip, "list": list})
}

pub(crate) fn draw(app: &App, frame: &mut Frame) {
    let size = app.renderer.size();
    let (w, h) = (size.0 as f32, size.1 as f32);
    let s = (h / 800.0).clamp(0.65, 1.5);
    let pn = panel(app);
    // With the touch controls, text starts at the column's edge.
    let lx = |desktop: f32| if pn.touch { pn.left + pn.margin } else { desktop };
    if let Some(p) = &app.pause {
        let s = pn.s;
        frame.rect(0.0, 0.0, w, h, [0.015, 0.025, 0.04, 0.80]);
        frame.text(
            lx(28.0 * s),
            if pn.touch { pn.y + 14.0 * s } else { 24.0 * s },
            10.0 * s,
            &format!("FLIGHT / {}", p.screen.title()),
            DIM,
        );
        frame.text(
            lx(56.0 * s),
            if pn.touch { pn.y + 30.0 * s } else { 65.0 * s },
            17.0 * s,
            &if p.edit.is_some() {
                "EDIT VALUE".into()
            } else {
                p.screen.title().to_ascii_uppercase()
            },
            INK,
        );
        let (chart_shown, preview_shown) = beside(app, p);
        let row_width = row_width(app, p);
        let r = rows(app);
        let f = focus(p).min(r.len() - 1);
        let (_, top, height, capacity, start) = geometry(app);
        for (j, row) in r.iter().enumerate().skip(start).take(capacity) {
            let (left, y, cell_width) = row_bounds(app, j, start, top, height);
            let cell_width = if p.edit.is_some() {
                cell_width
            } else {
                row_width
            };
            let row_top = y - 9.0 * s;
            let row_height = height - 2.0 * s;
            if j == f {
                frame.rect(left, row_top, cell_width, row_height, [0.4, 0.56, 0.68, 0.20]);
                frame.rect(left, row_top, 2.0 * s, row_height, GOLD);
            }
            let t = row_text(app, p, &row.label, left, row_top, cell_width);
            for (i, line) in t.lines.iter().enumerate() {
                frame.text(t.x, t.y + i as f32 * t.pitch, t.size, line, if j == f { INK } else { DIM });
            }
        }
        if preview_shown {
            let selected = r
                .iter()
                .take(f + 1)
                .rev()
                .find_map(|r| {
                    if let Action::Aircraft(i) = r.action {
                        Some(i)
                    } else {
                        None
                    }
                })
                .unwrap_or(p.draft.entry);
            if let Some(Some((iw, ih))) = p.previews.get(&selected) {
                let width = (pn.width * 0.36).min(400.0 * s);
                let height = width * (*ih as f32) / (*iw as f32);
                frame.image(selected as u64, [pn.left + pn.width * 0.59, top, width, height]);
                frame.text(
                    pn.left + pn.width * 0.59,
                    top + height + 18.0 * s,
                    10.0 * s,
                    &app.entries[selected].name,
                    INK,
                );
            }
        }
        if chart_shown {
            chart(frame, &p.draft);
        }
        if r.len() > capacity {
            // With the touch controls, at the foot, right of the note.
            frame.text(
                pn.left + pn.width - if pn.touch { pn.margin + 48.0 * s } else { 145.0 * s },
                if pn.touch { pn.bottom - 26.0 * s } else { 67.0 * s },
                10.0 * s,
                &format!("{} / {}", f + 1, r.len()),
                DIM,
            );
        }
        if pn.touch {
            // The keys and buttons are not what a thumb works it by.
            frame.text(lx(0.0), pn.bottom - 26.0 * s, 10.0 * s, &p.note, GOLD);
        } else {
        frame.text(56.0 * s, h - 86.0 * s, 10.0 * s, &p.note, GOLD);
        frame.text(
            56.0 * s,
            h - 59.0 * s,
            10.0 * s,
            if p.edit.is_some() {
                "Type / A: append selected character   Enter: done   B / Esc: cancel"
            } else {
                "D-pad: move / adjust   A / Enter: select   B / Esc: back   Start / P: resume"
            },
            DIM,
        );
        frame.text(
            56.0 * s,
            h - 34.0 * s,
            9.0 * s,
            "Changes stay staged across screens. Resume applies them together.",
            DIM,
        );
        }
    } else if app.flight.camera != crate::flight::Camera::Cockpit {
        if !pn.touch {
            frame.text(24.0 * s, 22.0 * s, 10.0 * s, if app.pads.pad.is_some() { "Flight / Start to pause" } else { "Flight / Esc to pause" }, DIM);
        }
        // Keep the established strip order, labels, units and optional entries.
        let strip = STRIP;
        let visible = strip
            .iter()
            .filter(|(id, _)| !app.hud.text(id).is_empty())
            .collect::<Vec<_>>();
        // With the touch controls the Aircraft Actions list has the
        // column, the strip's place too, while it is open: it shows the
        // trims and flaps it sets.
        if pn.touch {
            if !app.flight.actions.open {
                let t = touch_strip(app, visible.len());
                let [left, top, width, height] = t.backing;
                // Over the picture, faint: no panel.
                frame.rect(left, top, width, height, [0.02, 0.04, 0.07, 0.3]);
                for ((id, label), (x, y)) in visible.iter().zip(&t.cells) {
                    let text = app.hud.text(id);
                    frame.text(x - text.chars().count() as f32 * t.value * 7.0 / 16.0, *y, t.value, text, INK);
                    frame.text(x - label.len() as f32 * t.label * 7.0 / 16.0, y + t.value + 3.0 * t.label / 7.5, t.label, label, DIM);
                }
            }
        } else {
            let cell = (74.0 * s).min((w - 40.0) / visible.len().max(1) as f32);
            let left = (w - cell * visible.len() as f32) / 2.0;
            frame.rect(
                left - 12.0 * s,
                h - 86.0 * s,
                cell * visible.len() as f32 + 24.0 * s,
                62.0 * s,
                [0.02, 0.04, 0.07, 0.62],
            );
            for (i, (id, label)) in visible.iter().enumerate() {
                let text = app.hud.text(id);
                let x = left + cell * (i as f32 + 0.5);
                let value_size = (17.0 * s).min(cell / 5.0);
                let label_size = (HUD_LABEL_HEIGHT * s).min(cell / 9.0);
                frame.text(
                    x - text.chars().count() as f32 * value_size * 7.0 / 16.0,
                    h - 73.0 * s,
                    value_size,
                    text,
                    INK,
                );
                frame.text(
                    x - label.len() as f32 * label_size * 7.0 / 16.0,
                    h - 44.0 * s,
                    label_size,
                    label,
                    DIM,
                );
            }
        }
        let warning = app.hud.text("warning");
        if !warning.is_empty() {
            frame.text(
                (w - warning.chars().count() as f32 * 12.0 * s) / 2.0,
                h * 0.18,
                14.0 * s,
                warning,
                GOLD,
            );
        }
        frame.text(
            lx(24.0 * s),
            if !pn.touch {
                h - 117.0 * s
            } else {
                let b = touch_strip(app, visible.len()).backing;
                b[1] + b[3] + 22.0 * pn.k
            },
            10.0 * pn.s.max(s),
            app.hud.text("brake"),
            GOLD,
        );
        // Build-supplied mandatory attribution remains visible on both platforms.
        for (i, id) in ["status", "setup", "pad-raw"].iter().enumerate() {
            for (j, line) in app.hud.text(id).lines().take(8).enumerate() {
                frame.text(
                    lx(24.0 * s),
                    55.0 * s + (i * 8 + j) as f32 * 12.0 * s,
                    9.0 * s,
                    line,
                    DIM,
                );
            }
        }
    }
    if app.pause.is_none() {
        // With the touch controls, in the panel, clear of them.
        frame.text(
            if pn.touch { pn.left + pn.width - pn.margin - 60.0 * pn.k } else { w - 90.0 * s },
            notice_y(app, &pn).unwrap_or(22.0 * s),
            11.0 * s,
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
    frame.text(lx(20.0 * s), notice_y(app, &pn).unwrap_or(h - 14.0 * s), 8.0 * s, &notice, DIM);
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn watch_pointer(shared: &crate::Shared) {
    use wasm_bindgen::JsValue;
    let window = shared.borrow().window.clone();
    crate::listen(&window, "pointerdown", {
        let shared = shared.clone();
        move |event: web_sys::Event| {
            let get = |key: &str| {
                js_sys::Reflect::get(event.as_ref(), &JsValue::from_str(key))
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32
            };
            let (x, y) = (get("clientX"), get("clientY"));
            let app = &mut *shared.borrow_mut();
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
            if pointer(app, x * w as f32 / cw, y * h as f32 / ch) {
                event.prevent_default();
            }
        }
    });
    let _ = window;
}

/// A platform-neutral inspection surface for end-to-end tests and hosts.
/// The rows on the screen as they are drawn, for the tests: each one's
/// lines, the right end of its longest, and the characters the font
/// lacks of any row; renderer pixels, with the picture's width and the
/// panel's left and right.
fn drawn_rows(app: &App, p: &State) -> serde_json::Value {
    let r = rows(app);
    let (s, top, height, capacity, start) = geometry(app);
    let width = row_width(app, p);
    let text = (start..r.len().min(start + capacity)).map(|j| {
        let (left, y, cell) = row_bounds(app, j, start, top, height);
        let t = row_text(app, p, &r[j].label, left, y - 9.0 * s, if p.edit.is_some() { cell } else { width });
        let longest = t.lines.iter().map(|l| drawn_len(l)).max().unwrap_or(0);
        serde_json::json!({"row": j, "lines": t.lines, "right": t.x + longest as f32 * 7.0 * t.size / 8.0})
    }).collect::<Vec<_>>();
    let missing = r.iter().filter_map(|row| {
        let m = render::ui::missing_glyphs(&row.label);
        (!m.is_empty()).then(|| serde_json::json!({"label": row.label, "missing": m.iter().collect::<String>()}))
    }).collect::<Vec<_>>();
    let pn = panel(app);
    serde_json::json!({"text": text, "missing": missing, "width": app.renderer.size().0, "panel": [pn.left, pn.left + pn.width]})
}
pub(crate) fn publish(app: &App) {
    let state=app.pause.as_ref().map(|p| {
        let actions=rows(app).iter().map(|r| {
            let (kind,value)=match &r.action {
                Action::Field(id)=>("field",id.clone()),Action::Aircraft(i)=>("aircraft",app.entries[*i].id.clone()),Action::Runway(id)=>("runway",id.clone()),
                Action::WeatherPreset(preset)=>("preset",preset.name.into()),
                Action::Preset(name)=>("preset",(*name).into()),Action::Resume=>("resume",String::new()),Action::Discard=>("discard",String::new()),
                Action::Back=>("back",String::new()),Action::Lookup=>("lookup",String::new()),
                Action::NearbyAirport(code) => ("nearby-airport", code.clone()),
                _ => ("row", r.label.clone()),
            };serde_json::json!({"kind":kind,"value":value,"label":r.label})
        }).collect::<Vec<_>>();
        let loading=p.draft.base.description.loading.as_ref().map(|l| {
            let b=sim::loading::balance(l,p.draft.base.description.datum,&loads(&p.draft));
            serde_json::json!({"stations":l.stations.iter().map(|s|s.name.clone()).collect::<Vec<_>>(),"mass":b.mass,"arm":b.arm,"within":l.envelopes.iter().map(|e|e.holds(&b)).collect::<Vec<_>>()})
        });
        let airport=p.draft.airport.as_ref().map(|(code,a,r)|serde_json::json!({"code":code,"name":a.name,"runway":r,"ends":a.runways.iter().flat_map(|r|r.ends.iter().map(|e|e.id.clone())).collect::<Vec<_>>()}));
        serde_json::json!({"screen":p.screen.title(),"airports_ready":app.index.is_some(),"focus":focus(p),"busy":p.busy,"note":p.note,"fields":p.draft.fields,"entry":p.draft.entry,"previews":p.previews,"entries":app.entries,"credits":app.credits,"loading":loading,"airport":airport,"sun_elevation":time(&p.draft).map(|t|sky::day::sun_elevation(t,app.flight.state.pos).to_degrees()),"editing":p.edit.as_ref().map(|(id,value,_)|serde_json::json!({"id":id,"value":value})),"actions":actions,"rows":rows(app).iter().map(|r|r.label.clone()).collect::<Vec<_>>(),"drawn":drawn_rows(app,p)})
    });
    platform::set_body(
        &app.window,
        "data-pause",
        state.as_ref().map(|s| s.to_string()).as_deref(),
    );
    platform::set_body(
        &app.window,
        "data-weather",
        serde_json::to_string(&app.flight.weather).ok().as_deref(),
    );
}
