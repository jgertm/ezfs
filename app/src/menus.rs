//! The pop-up menus: weight and balance, weather and time of day, the
//! aircraft, the airport, and the credits (`credits.rs`). Each is HTML written into the page's `#menu` panel when it
//! opens. The form's fields hold what the pilot is changing; nothing
//! takes effect until Apply (an aircraft takes effect when it is
//! picked), and the summary under the fields is written again as they
//! change. While a menu is open the flight is held.
//!
//! Elements the page reacts to carry `data-action`: `apply`, `close`,
//! `preset` (with `data-preset`), `aircraft` (with `data-id`), `runway`
//! (with `data-end`). Fields are named by id: `load-<station>`, and
//! `date`, `time`, `wind-from`, `wind-speed`, `temperature`,
//! `pressure`, `visibility`, `aerosol` (a select), `haze-height`, and
//! `airport-code`, beside which `airport-note` says what is wrong with
//! a code.

use glam::DVec3;
use input::Menu;
use sim::Aircraft;
use sim::atmosphere::{Aerosol, AerosolKind, SEA_LEVEL_TEMPERATURE, Weather};
use sim::loading::{self, Balance, Loading, Loads};

use crate::assets::{Entry, Speed};

pub const KNOT: f64 = 1852.0 / 3600.0;
const KELVIN: f64 = 273.15;

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

/// The title row of every menu, and the line of buttons under it.
pub(crate) fn frame(title: &str, subtitle: &str, body: &str, apply: bool) -> String {
    let apply = if apply { r#"<button data-action="apply" class="primary">Apply</button>"# } else { "" };
    format!(
        r#"<h2>{title}<span>{}</span></h2>{body}<div class="buttons">{apply}<button data-action="close">Close</button><span class="hint">Esc closes{}</span></div>"#,
        escape(subtitle),
        if apply.is_empty() { "" } else { " · Enter applies" },
    )
}

pub fn title(menu: Menu) -> &'static str {
    match menu {
        Menu::Loading => "Weight and balance",
        Menu::Weather => "Weather and time",
        Menu::Aircraft => "Aircraft",
        Menu::Airport => "Airport",
        Menu::Credits => "Credits",
    }
}

// ---------------------------------------------------------------------------
// Weight and balance

/// A load in a station's own unit, and the unit's name.
fn in_unit(l: &Loading, station: usize, kg: f64) -> (f64, &str) {
    match &l.stations[station].unit {
        Some((name, per)) => (kg / per, name),
        None => (kg / l.units.mass_kg, &l.units.mass),
    }
}

/// The weight and balance menu for `ac` as built, with the fields at
/// `loads`; `flying` is the aircraft as it flies now.
pub fn loading(ac: &Aircraft, loads: &Loads, flying: &Aircraft) -> String {
    let Some(l) = &ac.description.loading else {
        return frame(title(Menu::Loading), &ac.name, "<p>This aircraft's files give no loading data: it flies as its flight model describes it.</p>", false);
    };
    let u = &l.units;
    let mut rows = format!(
        r#"<tr><td>Empty aircraft</td><td class="num">{:.0}</td><td>{}</td><td></td></tr>"#,
        l.empty.mass / u.mass_kg,
        escape(&u.mass)
    );
    for (i, station) in l.stations.iter().enumerate() {
        let (value, unit) = in_unit(l, i, loads[i]);
        let max = station.max.map(|max| format!("max {:.0}", in_unit(l, i, max).0)).unwrap_or_default();
        rows += &format!(
            r#"<tr><td><label for="load-{i}">{}</label></td><td><input id="load-{i}" type="number" min="0" step="any" value="{}"></td><td>{}</td><td class="dim">{max}</td></tr>"#,
            escape(&station.name),
            round(value),
            escape(unit),
        );
    }
    // The aircraft flying is loaded about its own centre of gravity.
    let now = Balance { mass: flying.mass, centre: flying.cg, arm: flying.description.datum.x };
    let body = format!(
        r#"<table class="form">{rows}</table><div id="menu-summary">{}</div><p class="dim">Flying now: {}. Apply loads the aircraft where it is.</p>"#,
        loading_summary(ac, loads),
        describe(l, &now),
    );
    frame(title(Menu::Loading), &ac.name, &body, true)
}

/// A number for a field: whole where it is nearly whole.
fn round(value: f64) -> String {
    let tenth = (value * 10.0).round() / 10.0;
    if (tenth - tenth.round()).abs() < 1e-9 { format!("{:.0}", tenth) } else { format!("{tenth:.1}") }
}

fn describe(l: &Loading, b: &Balance) -> String {
    format!(
        "{:.0} {} at {:.1} {} aft of the datum",
        b.mass / l.units.mass_kg,
        escape(&l.units.mass),
        b.arm / l.units.arm_m,
        escape(&l.units.arm)
    )
}

/// What a loading comes to: weight and centre of gravity, the handbook's
/// limits, and the envelopes drawn with the loading on them.
pub fn loading_summary(ac: &Aircraft, loads: &Loads) -> String {
    let Some(l) = &ac.description.loading else { return String::new() };
    let b = loading::balance(l, ac.description.datum, loads);
    let verdicts: String = l
        .envelopes
        .iter()
        .map(|e| {
            let (ok, why) = if e.holds(&b) {
                (true, "within limits".to_string())
            } else if b.mass > e.max_mass() {
                (false, format!("{:.0} {} over its maximum weight", (b.mass - e.max_mass()) / l.units.mass_kg, escape(&l.units.mass)))
            } else {
                let (forward, aft) = e.limits(b.mass);
                let (off, side) = if b.arm < forward { (forward - b.arm, "forward of") } else { (b.arm - aft, "aft of") };
                (false, format!("{:.1} {} {side} its limit", off / l.units.arm_m, escape(&l.units.arm)))
            };
            let class = if ok { "ok" } else { "bad" };
            format!(r#"<div class="{class}">{} category: {why}</div>"#, escape(&capital(&e.name)))
        })
        .collect();
    let over: String = loading::overloads(l, loads)
        .iter()
        .map(|name| format!(r#"<div class="bad">{}: over its limit</div>"#, escape(name)))
        .collect();
    format!(
        r#"<div class="total" id="menu-total" data-mass="{}" data-arm="{}">{}</div>{verdicts}{over}{}"#,
        b.mass,
        b.arm,
        describe(l, &b),
        envelope_chart(l, &b)
    )
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The centre of gravity envelopes, weight up and arm across, with the
/// loading on them: the handbook's chart.
fn envelope_chart(l: &Loading, b: &Balance) -> String {
    let (w, h, pad) = (360.0, 170.0, 30.0);
    let points = l.envelopes.iter().flat_map(|e| e.forward.iter().chain(&e.aft));
    let (mut arm0, mut arm1, mut mass0, mut mass1) = (f64::MAX, f64::MIN, l.empty.mass, f64::MIN);
    for p in points.chain(std::iter::once(&[b.mass, b.arm])) {
        mass0 = mass0.min(p[0]);
        mass1 = mass1.max(p[0]);
        arm0 = arm0.min(p[1]);
        arm1 = arm1.max(p[1]);
    }
    let (da, dm) = ((arm1 - arm0) * 0.08, (mass1 - mass0) * 0.08);
    let (arm0, arm1, mass0, mass1) = (arm0 - da, arm1 + da, mass0 - dm, mass1 + dm);
    let x = |arm: f64| pad + (arm - arm0) / (arm1 - arm0) * (w - pad - 8.0);
    let y = |mass: f64| h - 18.0 - (mass - mass0) / (mass1 - mass0) * (h - 26.0);
    let outline = |e: &loading::Envelope| {
        // Down the forward limit from its top, along the bottom, and up
        // the aft limit: below its lowest point each limit holds.
        let mut p: Vec<(f64, f64)> = e.forward.iter().rev().map(|q| (q[1], q[0])).collect();
        p.push((e.forward[0][1], mass0));
        p.push((e.aft[0][1], mass0));
        p.extend(e.aft.iter().map(|q| (q[1], q[0])));
        p.iter().map(|(a, m)| format!("{:.1},{:.1}", x(*a), y(*m))).collect::<Vec<_>>().join(" ")
    };
    let shapes: String = l
        .envelopes
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let label = (x(e.aft.last().unwrap()[1]) - 4.0, y(e.max_mass()) + 12.0);
            format!(
                r#"<polygon class="envelope e{i}" points="{}"/><text class="label" x="{:.1}" y="{:.1}" text-anchor="end">{}</text>"#,
                outline(e),
                label.0,
                label.1,
                escape(&e.name)
            )
        })
        .collect();
    let u = &l.units;
    let within = l.envelopes.first().is_some_and(|e| e.holds(b));
    format!(
        r#"<svg class="chart" viewBox="0 0 {w} {h}" role="img" aria-label="centre of gravity envelope">{shapes}<text class="axis" x="{pad}" y="{:.1}">{:.0} {arm}</text><text class="axis" x="{:.1}" y="{:.1}" text-anchor="end">{:.0} {arm}</text><text class="axis" x="2" y="{:.1}">{:.0}</text><text class="axis" x="2" y="{:.1}">{:.0} {mass}</text><circle class="{}" cx="{:.1}" cy="{:.1}" r="5"/></svg>"#,
        h - 4.0,
        arm0 / u.arm_m,
        w - 8.0,
        h - 4.0,
        arm1 / u.arm_m,
        y(mass0),
        mass0 / u.mass_kg,
        y(mass1) + 10.0,
        mass1 / u.mass_kg,
        if within { "point ok" } else { "point bad" },
        x(b.arm),
        y(b.mass),
        arm = escape(&u.arm),
        mass = escape(&u.mass),
    )
}

/// The loads the fields say, kg: an empty or unreadable field is
/// nothing, and a load is never below nothing.
pub fn read_loads(l: &Loading, fields: &[String]) -> Loads {
    let mut loads = [0.0; loading::MAX_STATIONS];
    for (i, (station, field)) in l.stations.iter().zip(fields).enumerate() {
        let value = field.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0);
        loads[i] = value * station.unit.as_ref().map_or(l.units.mass_kg, |(_, per)| *per);
    }
    loads
}

// ---------------------------------------------------------------------------
// Weather and time

/// A time as the date and time fields show it, UTC.
fn date_and_time(utc: f64) -> (String, String) {
    let days = (utc / sky::time::DAY).floor();
    let (y, m, d) = sky::time::civil_from_days(days as i64);
    let seconds = (utc - days * sky::time::DAY).round() as i64;
    (format!("{y:04}-{m:02}-{d:02}"), format!("{:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60))
}

/// The time the date and time fields say, UTC POSIX seconds.
pub fn read_time(date: &str, time: &str) -> Option<f64> {
    let query = format!("date={date}&time={time}");
    let start = crate::start::parse(&query).ok()?;
    Some(crate::start::utc(&start, 0.0))
}

/// Where a wind blows from (degrees, true) and its speed (kt), from the
/// wind's velocity.
fn wind_from(w: &Weather) -> (f64, f64) {
    let speed = w.wind.truncate().length();
    let from = if speed > 1e-9 { (-w.wind.y).atan2(-w.wind.x).to_degrees().rem_euclid(360.0) } else { 0.0 };
    (from, speed / KNOT)
}

pub fn weather(w: &Weather, utc: f64, observer: DVec3) -> String {
    let (date, time) = date_and_time(utc);
    let (from, speed) = wind_from(w);
    let sea = SEA_LEVEL_TEMPERATURE + w.temperature_offset - KELVIN;
    let field = |id: &str, label: &str, input: String, unit: &str| {
        format!(r#"<tr><td><label for="{id}">{label}</label></td><td>{input}</td><td>{unit}</td></tr>"#)
    };
    let number = |id: &str, value: f64, min: f64, max: f64| {
        format!(r#"<input id="{id}" type="number" min="{min}" max="{max}" step="any" value="{}">"#, round(value))
    };
    let presets = ["dawn", "noon", "dusk", "night"]
        .iter()
        .map(|p| format!(r#"<button data-action="preset" data-preset="{p}">{}</button>"#, capital(p)))
        .collect::<String>();
    let body = format!(
        r#"<table class="form">{}{}<tr><td>Preset</td><td colspan="2" class="presets">{presets}</td></tr>{}{}{}{}</table><div id="menu-summary">{}</div><p class="dim">Dawn and dusk are sunrise and sunset, noon and night the sun at its highest and lowest, on the local day at the aircraft. The wind is the same everywhere, down to the ground; the temperature is the standard's plus one offset at every height. The haze is one of the aerosol types of OPAC, thinning with height above sea level; the visibility is how far the air and the haze together let one see at sea level. Clouds are a METAR's groups, the same everywhere, their bases and tops in hundreds of feet above sea level; the marine layer is its inversion and the thickness of its deck over the sea, m, and goes where the terrain lets the sea's air go.</p>"#,
        field("date", "Date", format!(r#"<input id="date" type="date" value="{date}">"#), "UTC"),
        field("time", "Time", format!(r#"<input id="time" type="time" value="{time}">"#), "UTC"),
        field("wind-from", "Wind from", number("wind-from", from.round(), 0.0, 360.0), "° true"),
        field("wind-speed", "Wind speed", number("wind-speed", speed, 0.0, 200.0), "kt"),
        field("temperature", "Temperature at sea level", number("temperature", sea, -80.0, 60.0), "°C"),
        field("pressure", "Pressure at sea level", number("pressure", w.sea_level_pressure / 100.0, 900.0, 1100.0), "hPa")
            + &field(
                "visibility",
                "Visibility at sea level",
                number("visibility", w.aerosol.visibility / 1000.0, crate::start::MIN_VISIBILITY, crate::start::MAX_VISIBILITY),
                "km",
            )
            + &field("aerosol", "Haze", aerosol_select(w.aerosol.kind), "")
            + &field(
                "haze-height",
                "Haze scale height",
                number("haze-height", w.aerosol.scale_height, crate::start::MIN_HAZE_HEIGHT, crate::start::MAX_HAZE_HEIGHT),
                "m",
            )
            + &field(
                "clouds",
                "Clouds",
                format!(r#"<input id="clouds" type="text" spellcheck="false" placeholder="SCT035CU BKN080SC/095" value="{}">"#, escape(&w.clouds.layers_text())),
                "ft MSL",
            )
            + &field(
                "marine",
                "Marine layer",
                format!(
                    r#"<input id="marine" type="text" spellcheck="false" placeholder="427,300 or none" value="{}">"#,
                    w.clouds.marine.map_or(String::new(), |m| format!("{},{}", round(m.inversion), round(m.thickness)))
                ),
                "m",
            ),
        weather_summary(utc, observer, w),
    );
    frame(title(Menu::Weather), "", &body, true)
}

/// The choice of aerosol types, `kind` chosen.
fn aerosol_select(kind: AerosolKind) -> String {
    let options: String = AerosolKind::ALL
        .iter()
        .map(|k| {
            let selected = if *k == kind { " selected" } else { "" };
            format!(r#"<option value="{}"{selected}>{}</option>"#, k.id(), k.name())
        })
        .collect();
    format!(r#"<select id="aerosol">{options}</select>"#)
}

/// The sun at the time in the fields, and the day's departure from the
/// standard atmosphere.
pub fn weather_summary(utc: f64, observer: DVec3, w: &Weather) -> String {
    let elevation = sky::day::sun_elevation(utc, observer).to_degrees();
    let sun = if elevation >= 0.0 {
        format!("Sun {elevation:.0}° above the horizon at the aircraft")
    } else {
        format!("Sun {:.0}° below the horizon at the aircraft", -elevation)
    };
    format!(
        r#"<div class="total" id="menu-sun" data-elevation="{elevation:.3}">{sun}</div><div class="dim">ISA {:+.0} °C, QNH {:.0} hPa, haze of optical depth <span id="menu-haze">{:.2}</span> at 550 nm</div>"#,
        w.temperature_offset,
        w.sea_level_pressure / 100.0,
        sky::atmosphere::aerosol_optical_depth(w),
    )
}

/// What the weather menu's fields say, as typed.
pub struct WeatherFields {
    pub wind_from: String,
    pub wind_speed: String,
    pub temperature: String,
    pub pressure: String,
    /// km.
    pub visibility: String,
    /// An `AerosolKind::id`.
    pub aerosol: String,
    /// m.
    pub haze_height: String,
    /// Cloud groups: `clouds::Clouds::parse_layers`.
    pub clouds: String,
    /// The marine layer: empty for none, else as `start::marine`.
    pub marine: String,
}

/// The weather the fields say. A field that does not read as a number
/// keeps what `before` had.
pub fn read_weather(before: &Weather, f: &WeatherFields) -> Weather {
    let number = |text: &str| text.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    let (from0, speed0) = self::wind_from(before);
    let (from, speed) = (number(&f.wind_from).unwrap_or(from0), number(&f.wind_speed).unwrap_or(speed0).max(0.0));
    let temperature_offset = number(&f.temperature)
        .map_or(before.temperature_offset, |c| c.clamp(-90.0, 60.0) + KELVIN - SEA_LEVEL_TEMPERATURE);
    let sea_level_pressure = number(&f.pressure).map_or(before.sea_level_pressure, |hpa| (hpa * 100.0).clamp(85_000.0, 110_000.0));
    let visibility = number(&f.visibility).map_or(before.aerosol.visibility, |km| {
        km.clamp(crate::start::MIN_VISIBILITY, crate::start::MAX_VISIBILITY) * 1000.0
    });
    let scale_height = number(&f.haze_height).map_or(before.aerosol.scale_height, |m| {
        m.clamp(crate::start::MIN_HAZE_HEIGHT, crate::start::MAX_HAZE_HEIGHT)
    });
    let layers = clouds::Clouds::parse_layers(&f.clouds).unwrap_or(before.clouds.layers);
    let marine = match f.marine.trim() {
        "" | "none" => None,
        text => crate::start::marine(text).or(before.clouds.marine),
    };
    Weather {
        clouds: clouds::Clouds { layers, marine },
        temperature_offset,
        sea_level_pressure,
        wind: Weather::wind_from(from.to_radians(), speed * KNOT),
        aerosol: Aerosol {
            visibility,
            scale_height,
            kind: AerosolKind::from_id(f.aerosol.trim()).unwrap_or(before.aerosol.kind),
        },
    }
}

/// The time of a preset on the local day holding `utc`, at `observer`.
pub fn preset(name: &str, utc: f64, observer: DVec3) -> Option<f64> {
    let day = sky::day::solar_day(utc, observer);
    match name {
        "dawn" => day.sunrise,
        "noon" => Some(day.noon),
        "dusk" => day.sunset,
        "night" => Some(day.midnight),
        _ => None,
    }
}

/// The date and time fields for a time: (date, time).
pub fn fields_for(utc: f64) -> (String, String) {
    date_and_time(utc)
}

// ---------------------------------------------------------------------------
// Airport

/// The airport menu: a field for a location indicator, with the
/// airport and runway flown from in its title.
pub fn airport(code: &str, name: &str, runway: &str) -> String {
    let body = r#"<table class="form"><tr><td><label for="airport-code">Code</label></td><td><input id="airport-code" class="code" type="text" maxlength="4" spellcheck="false" autocomplete="off" placeholder="KSQL"></td><td id="airport-note" class="bad"></td></tr></table><div id="menu-summary"></div>"#;
    frame(title(Menu::Airport), &format!("{code} {name} · {runway}"), body, true)
}

/// What is wrong with a code, for `airport-note`: it is not four
/// letters, or no airport has it.
pub const NOT_A_CODE: &str = "4 letters";
pub const UNKNOWN: &str = "unknown";

/// The airport a code found, and its runways' ends to start from, the
/// one Apply starts from marked.
pub fn airport_found(airport: &session::airport::Airport, chosen: &str) -> String {
    let ends: String = airport
        .runways
        .iter()
        .flat_map(|r| &r.ends)
        .map(|end| {
            let current = if end.id == chosen { " current" } else { "" };
            format!(r#"<button class="runway{current}" data-action="runway" data-end="{0}">{0}</button>"#, escape(&end.id))
        })
        .collect();
    format!(r#"<div class="total" id="menu-airport">{}</div><div class="runways">{ends}</div>"#, escape(&airport.name))
}

// ---------------------------------------------------------------------------
// Aircraft

pub fn aircraft(entries: &[Entry], current: usize) -> String {
    let cards: String = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let picture = e
                .preview
                .as_ref()
                .map(|p| format!(r#"<img src="/{}" alt="" width="120" height="72" loading="lazy" decoding="async">"#, escape(p)))
                .unwrap_or_default();
            let flying = if i == current { r#" <span class="dim">· flying</span>"# } else { "" };
            format!(
                r#"<button class="aircraft{}" data-action="aircraft" data-id="{}">{picture}<b>{}</b><span class="dim">{}{flying}</span>{}</button>"#,
                if i == current { " current" } else { "" },
                escape(&e.id),
                escape(&e.name),
                escape(&e.icao_type),
                speeds(e),
            )
        })
        .collect();
    frame(
        title(Menu::Aircraft),
        "",
        &format!(r#"<div class="cards">{cards}</div>"#),
        false,
    )
}

/// What the pilot is told of each speed, in the chooser's order.
const SPEEDS: [(&str, &str); 5] = [
    ("rotation", "Rotate"),
    ("best_climb", "Best climb"),
    ("approach", "Approach"),
    ("cruise", "Cruise"),
    ("never_exceed", "Never exceed"),
];

/// An aircraft's speeds as a table: each with its symbol, its value in
/// the unit it is published in and, for a cruise, its altitude; a speed
/// not published says so.
fn speeds(e: &Entry) -> String {
    if e.speeds.is_empty() {
        return String::new();
    }
    let rows: String = SPEEDS
        .iter()
        .filter_map(|(kind, name)| {
            let s = e.speeds.iter().find(|s| s.kind == *kind)?;
            Some(format!(
                r#"<tr data-kind="{kind}"><td class="sym">{}</td><td>{name}</td><td class="speed">{}</td></tr>"#,
                escape(s.symbol.as_deref().unwrap_or("")),
                speed_value(s)
            ))
        })
        .collect();
    format!(r#"<table class="speeds">{rows}</table>"#)
}

/// A speed as the chooser writes it: `60–70 KIAS`, `370 KEAS · M 0.72`,
/// `124 KTAS at 8,500 ft`. Where a speed comes from is in the aircraft's
/// data, not on the page.
fn speed_value(s: &Speed) -> String {
    let number = if s.low == s.high { format!("{:.0}", s.low) } else { format!("{:.0}–{:.0}", s.low, s.high) };
    let mut out = format!("<b>{number}</b> {}", escape(&s.unit));
    if let Some(mach) = s.mach {
        out += &format!(" · <b>M {mach:.2}</b>");
    }
    if let Some(feet) = s.altitude_ft {
        out += &format!(r#" <span class="dim">at {}&nbsp;ft</span>"#, thousands(feet));
    }
    out
}

/// A whole number with commas between its thousands: 8,500.
fn thousands(n: f64) -> String {
    let digits = format!("{:.0}", n);
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
