//! The settings of a session that the pause menu changes, as plain data,
//! and as the page's address says them: one reader (`Settings::read`)
//! and one printer (`Settings::print`) over one value, so that what the
//! menu writes into the address is what a page opened with it reads
//! back. A setting at its default is not printed. README, "The address".
//!
//! | Key | Menu | Value | Default |
//! |---|---|---|---|
//! | `aircraft` | Aircraft | its id in the list of aircraft | the first |
//! | `armament` | Aircraft | the `id` of one of the aircraft's armaments, as `cannon` | its first |
//! | `airport` | Airport / runway | four letters, as `KSQL` | the aircraft's own, or Palo Alto from its own file |
//! | `runway` | Airport / runway | an end, as `31` or `28R` | 31 at Palo Alto, else the end most into the wind |
//! | `mode` | Mode | `free`, or `combat`: a round of Air Combat, for an aircraft with guns | `free` |
//! | `enemy-fire` | Enemy fire, in Air Combat | `off`: the enemies do not shoot | on |
//! | `date` | Time of day | UTC, as `2026-06-21` | today |
//! | `time` | Time of day | UTC, as `05:42` or `05:42:30` | now |
//! | `wind` | Weather | from, degrees true, and speed, kt: `270,15` | `300,5` |
//! | `temperature` | Weather | at sea level, °C, -90 to 60 | 15 |
//! | `pressure` | Weather | at sea level (QNH), hPa, 850 to 1100 | 1013.25 |
//! | `visibility` | Weather | at sea level, km, 1 to 250 | 32 |
//! | `aerosol` | Weather | an OPAC type, as `maritime-clean` | `continental-average` |
//! | `haze-height` | Weather | the haze's scale height, m, 100 to 10000 | 1200 |
//! | `clouds` | Weather | a METAR's groups joined by `+`: `SCT035CU+BKN080SC/095` | none |
//! | `marine` | Weather | inversion and thickness, m: `427,300`; `summer` | none |
//! | `turbulence` | Weather | `off`, `light`, `moderate`, `severe`; `auto` from the wind, the sun and the clouds | `auto` |
//! | `load` | Weight & balance | each station's load in its own unit, in the menu's order: `170,170,0,0,0,53` | the reference loading |
//! | `sound` | Paused's Sound row, J | `off` | on |
//! | `damage` | Paused's Damage row | `off`: the aircraft goes through everything but the ground | on |
//! | `lesson` | Paused's Fighter lessons | a lesson's name, as `guns`, with `mode=combat` | none |
//! | `tutorial` | Paused's Tutorial row | a step's name, as `climb`; empty for the first | none |
//! | `auto-rudder` | Aircraft Actions | `on`: feet that hold the slip at zero while the pilot's are off the pedals (`session::auto_rudder`); without it the one kept from the last flight | `off` |
//! | `stick` | Controls | the flying pad's stick: dead zone %, curve %, snap °, as `12,30,7`; or `relaxed`, `direct` | `12,30,7` |
//! | `trigger` | Controls | the flying pad's triggers' dead zone, % | `12` |
//! | `look` | Controls | the flying pad's look speed, % | `100` |
//! | `touch` | Controls | the touch stick's travel, mm | `12` |
//! | `invert` | Controls | the flying pad's axes turned round, as `pitch,look-y` | none |
//!
//! | `mouse` | Controls, the mouse flying | the mouse yoke's `travel,deadzone,wheel`: CSS pixels from centre to the stop and still centre, and wheel pixels a trim step, negative to turn the wheel round; any may be empty, as `600` or `,,-40` | `400,8,40` |
//!
//! `stick` to `invert` are one `input::tuning::Tuning`. The address gives it to
//! every pad of the page; without them each pad has the tuning stored
//! for it (`tunings.rs`).
//!
//! Nothing here needs the rest of the page, so that the reader and the
//! printer are tested alone (`//app:settings_test`).

use sim::atmosphere::{Aerosol, AerosolKind, SEA_LEVEL_TEMPERATURE, Turbulence, Weather};

/// One knot, m/s.
pub const KNOT: f64 = 1852.0 / 3600.0;
/// 0 °C, K.
const KELVIN: f64 = 273.15;

/// The visibilities, km, and the haze's scale heights, m, that may be
/// asked for: from a haze just short of mist (WMO: mist and haze below
/// 1 km are fog) to air cleaner than any OPAC type, and from a layer
/// lying on the sea to one through the troposphere.
pub const MIN_VISIBILITY: f64 = 1.0;
pub const MAX_VISIBILITY: f64 = 250.0;
pub const MIN_HAZE_HEIGHT: f64 = 100.0;
pub const MAX_HAZE_HEIGHT: f64 = 10_000.0;
/// The sea level temperatures, °C, and pressures, hPa, that may be
/// asked for: beyond the coldest and hottest air and the lowest and
/// highest sea level pressures recorded (WMO's archive of extremes).
pub const TEMPERATURE: (f64, f64) = (-90.0, 60.0);
pub const PRESSURE: (f64, f64) = (850.0, 1100.0);
/// The lowest and highest inversion a marine layer may have, m, and the
/// thinnest and thickest deck: from a layer lying on the sea to the
/// deepest the coast sees (Iacobellis and Cayan 2013, table 2, has
/// Oakland's on frontal days at 828 m).
pub const MIN_INVERSION: f64 = 50.0;
pub const MAX_INVERSION: f64 = 2000.0;
pub const MAX_DECK: f64 = 1000.0;

/// The wind a page's flights start in, unless the address says
/// otherwise: where it blows from, degrees true, and its speed, kt. A
/// placeholder until the weather comes from data or from a generated
/// field: a light breeze from the north-west, the Bay Area's prevailing
/// sea breeze, nearly down Palo Alto's runway 31, so that the default
/// take-off has a light headwind and almost no crosswind, and the water
/// is not the mirror a dead calm makes it. `Weather::STANDARD` stays
/// calm: the flight model's tests and the handbook's figures are flown
/// in still air.
pub const DEFAULT_WIND: (f64, f64) = (300.0, 5.0);

/// The keys of the settings, in the order they are printed.
pub const KEYS: &[&str] = &[
    "aircraft", "armament", "airport", "runway", "mode", "enemy-fire", "date", "time", "wind", "temperature", "pressure", "visibility", "aerosol", "haze-height", "clouds",
    "marine", "turbulence", "load", "sound", "damage", "tutorial", "lesson", "auto-rudder", "stick", "trigger", "look", "touch", "invert", "mouse",
];

/// What is played: a flight with nothing to do but fly, or a round of
/// Air Combat (`air_combat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Free,
    Combat,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Free, Mode::Combat];

    /// Its value in the address.
    pub fn id(self) -> &'static str {
        match self {
            Mode::Free => "free",
            Mode::Combat => "combat",
        }
    }

    /// Its name in the menu.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Free => "Free flight",
            Mode::Combat => "Air Combat",
        }
    }

    pub fn from_id(id: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.id() == id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// The aircraft's id in the list of aircraft; None for the first.
    pub aircraft: Option<String>,
    /// The id of the armament it carries; None for its first.
    pub armament: Option<String>,
    /// The airport, by its location indicator in capitals; None for the
    /// aircraft's own, or Palo Alto from its own file.
    pub airport: Option<String>,
    /// The end of the runway to start from, in capitals.
    pub runway: Option<String>,
    pub mode: Mode,
    /// The enemies of Air Combat shoot.
    pub enemy_fire: bool,
    /// The date, UTC: year, month, day.
    pub date: Option<(i64, u32, u32)>,
    /// The time of day, UTC, s.
    pub time: Option<f64>,
    /// Where the wind blows from, degrees true, and its speed, kt.
    pub wind: (f64, f64),
    /// The temperature at sea level, °C.
    pub temperature: f64,
    /// The pressure at sea level, hPa: QNH.
    pub pressure: f64,
    /// The visibility at sea level, km.
    pub visibility: f64,
    pub aerosol: AerosolKind,
    /// The haze's scale height, m.
    pub haze_height: f64,
    /// Cloud groups as a METAR's, in capitals, joined by `+`; empty for
    /// none. Kept as written: a group without a top has its kind's
    /// depth, which a top in hundreds of feet would round.
    pub clouds: String,
    pub marine: Option<clouds::Marine>,
    pub turbulence: Turbulence,
    /// Each station's load in the unit the menu shows it in (the
    /// handbook's unit of mass, or the station's own: fuel in gallons);
    /// None for the aircraft's reference loading.
    pub load: Option<Vec<f64>>,
    /// The engine's sound.
    pub sound: bool,
    /// Whether the aircraft strikes what stands on the ground.
    pub damage: bool,
    /// The tutorial's step that runs, by its name
    /// (`session::tutorial::STEPS`); None when no tutorial runs. The
    /// tutorial's own flight (`session::tutorial`) is not written here.
    pub tutorial: Option<String>,
    /// The fighter lesson that runs, by its name (`lessons::LESSONS`).
    pub lesson: Option<String>,
    /// The automatic rudder (`session::auto_rudder`).
    pub auto_rudder: bool,
    /// The flying pad's tuning, if the address gives one.
    pub tuning: Option<input::tuning::Tuning>,
    /// The mouse yoke's travel, dead zone and wheel (`input::mouse`).
    pub mouse: input::mouse::Tuning,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            aircraft: None,
            armament: None,
            airport: None,
            runway: None,
            mode: Mode::Free,
            enemy_fire: true,
            date: None,
            time: None,
            wind: DEFAULT_WIND,
            temperature: SEA_LEVEL_TEMPERATURE - KELVIN,
            pressure: sim::atmosphere::SEA_LEVEL_PRESSURE / 100.0,
            visibility: Aerosol::CLEAR.visibility / 1000.0,
            aerosol: Aerosol::CLEAR.kind,
            haze_height: Aerosol::CLEAR.scale_height,
            clouds: String::new(),
            marine: None,
            turbulence: Turbulence::Auto,
            load: None,
            sound: true,
            damage: true,
            tutorial: None,
            lesson: None,
            auto_rudder: false,
            tuning: None,
            mouse: input::mouse::Tuning::default(),
        }
    }
}

fn number(key: &str, value: &str) -> Result<f64, String> {
    value.parse::<f64>().ok().filter(|n| n.is_finite()).ok_or_else(|| format!("{key}={value}: use a number"))
}

/// Two numbers as `a,b`.
fn pair(value: &str) -> Option<(f64, f64)> {
    let (a, b) = value.split_once(',')?;
    let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (a.is_finite() && b.is_finite()).then_some((a, b))
}

/// A marine layer as `summer` or `427,300`.
pub fn marine(value: &str) -> Option<clouds::Marine> {
    if value == "summer" {
        return Some(clouds::Marine::SUMMER);
    }
    let (inversion, thickness) = pair(value)?;
    (thickness > 0.0).then(|| clouds::Marine { inversion: inversion.clamp(MIN_INVERSION, MAX_INVERSION), thickness: thickness.min(MAX_DECK) })
}

/// Cloud groups as `Settings::clouds` keeps them, or why they are not
/// any: separated by spaces, commas or `+`, of any case; a clear sky's
/// own words (`CLR`, `SKC`, ...) are none.
pub fn clouds(text: &str) -> Result<String, String> {
    clouds::Clouds::parse_layers(text)?;
    let groups: Vec<String> = text
        .split([' ', ',', '+'])
        .filter(|g| !g.is_empty())
        .map(str::to_ascii_uppercase)
        .filter(|g| !["SKC", "CLR", "NSC", "NCD"].contains(&g.as_str()))
        .collect();
    Ok(groups.join("+"))
}

/// A date as `2026-06-21`.
pub fn date(value: &str) -> Option<(i64, u32, u32)> {
    let mut parts = value.splitn(3, '-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    let valid = (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && sky::time::civil_from_days(sky::time::days_from_civil(year, month, day)) == (year, month, day);
    valid.then_some((year, month, day))
}

/// A time of day as `05:42` or `05:42:30`, s.
pub fn time_of_day(value: &str) -> Option<f64> {
    let parts: Vec<&str> = value.split(':').collect();
    let (h, m, s) = match parts.as_slice() {
        [h, m] => (h, m, &"0"),
        [h, m, s] => (h, m, s),
        _ => return None,
    };
    let (h, m, s): (u32, u32, f64) = (h.parse().ok()?, m.parse().ok()?, s.parse().ok()?);
    (h < 24 && m < 60 && (0.0..60.0).contains(&s)).then_some((h * 3600 + m * 60) as f64 + s)
}

/// A time of day, s, as `time_of_day` reads it: whole minutes as `05:42`,
/// whole seconds as `05:42:30`, and a part of a second as it is.
fn print_time(t: f64) -> String {
    // The quotient rounded up to a whole minute just under it: one less.
    let mut minutes = (t / 60.0).floor();
    if minutes * 60.0 > t {
        minutes -= 1.0;
    }
    let (h, m) = ((minutes / 60.0) as u32, minutes as u32 % 60);
    // Exact: a whole number of minutes no more than t is a multiple of
    // t's last place.
    let s = t - minutes * 60.0;
    if s == 0.0 {
        format!("{h:02}:{m:02}")
    } else if s.fract() == 0.0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else if s < 10.0 {
        format!("{h:02}:{m:02}:0{s}")
    } else {
        format!("{h:02}:{m:02}:{s}")
    }
}

impl Settings {
    /// Reads one pair of an address into the settings: None if `key` is
    /// not a setting's, else whether its value is one.
    pub fn read(&mut self, key: &str, value: &str) -> Option<Result<(), String>> {
        let s = self;
        let result = || {
            match key {
                "aircraft" | "armament" | "runway" if value.is_empty() => return Err(format!("{key}=: give a value")),
                "aircraft" => s.aircraft = Some(value.into()),
                "armament" => s.armament = Some(value.into()),
                "airport" => s.airport = Some(session::index::code(value).ok_or_else(|| format!("airport={value}: use four letters, for example KSQL"))?),
                "runway" => s.runway = Some(value.to_ascii_uppercase()),
                "mode" => s.mode = Mode::from_id(value).ok_or_else(|| format!("mode={value}: use free or combat"))?,
                "enemy-fire" => {
                    s.enemy_fire = match value {
                        "off" => false,
                        "on" | "" => true,
                        _ => return Err(format!("enemy-fire={value}: use off or on")),
                    }
                }
                "date" => s.date = Some(date(value).ok_or_else(|| format!("date={value}: use a date, for example 2026-06-21"))?),
                "time" => s.time = Some(time_of_day(value).ok_or_else(|| format!("time={value}: use a time, for example 05:42 or 05:42:30"))?),
                "wind" => {
                    s.wind = pair(value)
                        .filter(|&(_, speed)| speed >= 0.0)
                        .ok_or_else(|| format!("wind={value}: use the direction in degrees and the speed in kt, for example 270,15"))?
                }
                "temperature" => s.temperature = number(key, value)?.clamp(TEMPERATURE.0, TEMPERATURE.1),
                "pressure" => s.pressure = number(key, value)?.clamp(PRESSURE.0, PRESSURE.1),
                "visibility" => s.visibility = number(key, value)?.clamp(MIN_VISIBILITY, MAX_VISIBILITY),
                "aerosol" => s.aerosol = AerosolKind::from_id(value).ok_or_else(|| format!("aerosol={value}: use an OPAC type, for example continental-average"))?,
                "haze-height" => s.haze_height = number(key, value)?.clamp(MIN_HAZE_HEIGHT, MAX_HAZE_HEIGHT),
                "clouds" => s.clouds = clouds(value).map_err(|e| format!("clouds={value}: {e}"))?,
                "marine" if value == "none" => s.marine = None,
                "marine" => s.marine = Some(marine(value).ok_or_else(|| format!("marine={value}: use summer, or the top and the depth in m, for example 427,300"))?),
                "turbulence" => s.turbulence = Turbulence::from_id(value).ok_or_else(|| format!("turbulence={value}: use auto, off, light, moderate or severe"))?,
                "load" => {
                    let bad = || format!("load={value}: use one load for each station, for example 170,170,0,0,0,53");
                    let loads = value
                        .split(',')
                        .map(|v| v.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0))
                        .collect::<Option<Vec<f64>>>()
                        .filter(|l| (1..=sim::loading::MAX_STATIONS).contains(&l.len()));
                    s.load = Some(loads.ok_or_else(bad)?);
                }
                "sound" if value == "off" => s.sound = false,
                "sound" if value == "on" || value.is_empty() => s.sound = true,
                "sound" => return Err(format!("sound={value}: use off or on")),
                "damage" if value == "off" => s.damage = false,
                "damage" if value == "on" || value.is_empty() => s.damage = true,
                "damage" => return Err(format!("damage={value}: use off or on")),
                "lesson" => {
                    lessons::plan::named(value).ok_or_else(|| {
                        let names: Vec<&str> = lessons::LESSONS.iter().map(|l| l.id).collect();
                        format!("lesson={value}: use one of {}", names.join(", "))
                    })?;
                    s.lesson = Some(value.to_string());
                }
                "tutorial" => {
                    let name = if value.is_empty() { session::tutorial::STEPS[0].name } else { value };
                    session::tutorial::named(name).ok_or_else(|| {
                        let names: Vec<&str> = session::tutorial::STEPS.iter().map(|s| s.name).collect();
                        format!("tutorial={value}: use one of {}", names.join(", "))
                    })?;
                    s.tutorial = Some(name.to_string());
                }
                "auto-rudder" if value == "off" => s.auto_rudder = false,
                "auto-rudder" if value == "on" || value.is_empty() => s.auto_rudder = true,
                "auto-rudder" => return Err(format!("auto-rudder={value}: use off or on")),
                "stick" => s.tuning.get_or_insert_default().parse_stick(value)?,
                "trigger" => s.tuning.get_or_insert_default().parse_trigger(value)?,
                "look" => s.tuning.get_or_insert_default().parse_look(value)?,
                "touch" => s.tuning.get_or_insert_default().parse_touch(value)?,
                "mouse" => {
                    s.mouse = input::mouse::Tuning::parse(value)
                        .ok_or_else(|| format!("mouse={value}: use the travel, the dead zone and the wheel step in pixels, for example 400,8,40"))?
                }
                "invert" => s.tuning.get_or_insert_default().parse_invert(value)?,
                _ => unreachable!("a key of KEYS"),
            }
            Ok(())
        };
        KEYS.contains(&key).then(result)
    }

    /// The settings as the pairs of an address, each that is not at its
    /// default, in the order of `KEYS`: what `read` reads back as these
    /// settings.
    pub fn print(&self) -> Vec<(&'static str, String)> {
        let d = Settings::default();
        let mut out = Vec::new();
        let mut put = |key: &'static str, differs: bool, value: String| {
            if differs {
                out.push((key, value));
            }
        };
        put("aircraft", self.aircraft.is_some(), self.aircraft.clone().unwrap_or_default());
        put("armament", self.armament.is_some(), self.armament.clone().unwrap_or_default());
        put("airport", self.airport.is_some(), self.airport.clone().unwrap_or_default());
        put("runway", self.runway.is_some(), self.runway.clone().unwrap_or_default());
        put("mode", self.mode != d.mode, self.mode.id().into());
        put("enemy-fire", !self.enemy_fire, "off".into());
        put("date", self.date.is_some(), self.date.map_or(String::new(), |(y, m, d)| format!("{y:04}-{m:02}-{d:02}")));
        put("time", self.time.is_some(), self.time.map_or(String::new(), print_time));
        put("wind", self.wind != d.wind, format!("{},{}", self.wind.0, self.wind.1));
        put("temperature", self.temperature != d.temperature, self.temperature.to_string());
        put("pressure", self.pressure != d.pressure, self.pressure.to_string());
        put("visibility", self.visibility != d.visibility, self.visibility.to_string());
        put("aerosol", self.aerosol != d.aerosol, self.aerosol.id().into());
        put("haze-height", self.haze_height != d.haze_height, self.haze_height.to_string());
        put("clouds", !self.clouds.is_empty(), self.clouds.clone());
        put("marine", self.marine.is_some(), self.marine.map_or(String::new(), |m| format!("{},{}", m.inversion, m.thickness)));
        put("turbulence", self.turbulence != d.turbulence, self.turbulence.id().into());
        put(
            "load",
            self.load.is_some(),
            self.load.as_ref().map_or(String::new(), |l| l.iter().map(f64::to_string).collect::<Vec<_>>().join(",")),
        );
        put("sound", !self.sound, "off".into());
        put("damage", !self.damage, "off".into());
        put("lesson", self.lesson.is_some(), self.lesson.clone().unwrap_or_default());
        put("tutorial", self.tutorial.is_some(), self.tutorial.clone().unwrap_or_default());
        put("auto-rudder", self.auto_rudder, "on".into());
        if let Some(t) = &self.tuning {
            for (key, value) in [("stick", t.print_stick()), ("trigger", t.print_trigger()), ("look", t.print_look()), ("touch", t.print_touch()), ("invert", t.print_invert())] {
                if let Some(value) = value {
                    out.push((key, value));
                }
            }
        }
        let m = self.mouse;
        if m != input::mouse::Tuning::default() {
            out.push(("mouse", format!("{},{},{}", m.travel, m.deadzone, m.trim_px)));
        }
        out
    }

    /// The weather the settings say.
    pub fn weather(&self) -> Weather {
        let (from, speed) = self.wind;
        Weather {
            temperature_offset: self.temperature - (SEA_LEVEL_TEMPERATURE - KELVIN),
            sea_level_pressure: self.pressure * 100.0,
            wind: Weather::wind_from(from.to_radians(), speed * KNOT),
            aerosol: Aerosol { visibility: self.visibility * 1000.0, scale_height: self.haze_height, kind: self.aerosol },
            clouds: clouds::Clouds {
                layers: clouds::Clouds::parse_layers(&self.clouds).expect("clouds read by `clouds`"),
                marine: self.marine,
            },
            turbulence: self.turbulence,
        }
    }

    /// The armament an aircraft has when none is asked for: its first, and
    /// in Air Combat the first with guns.
    pub fn usual(&self, all: &[sim::armament::Armament]) -> Option<usize> {
        let armed = all.iter().position(|a| a.guns.is_some()).filter(|_| self.mode == Mode::Combat);
        armed.or((!all.is_empty()).then_some(0))
    }

    /// An aircraft with the armament the settings say; an error if it has
    /// none of that id. In Air Combat one without guns is no choice.
    pub fn armed(&self, ac: &sim::Aircraft) -> Result<sim::Aircraft, String> {
        let all = &ac.description.armaments;
        let chosen = match &self.armament {
            None => self.usual(all),
            Some(id) => Some(all.iter().position(|a| a.id == *id).ok_or_else(|| {
                let ids = all.iter().map(|a| a.id.as_str()).collect::<Vec<_>>().join(", ");
                format!("armament={id}: this aircraft has {}", if ids.is_empty() { "none" } else { &ids })
            })?),
        };
        let chosen = chosen.filter(|&i| self.mode != Mode::Combat || all[i].guns.is_some()).or(self.usual(all));
        Ok(if chosen == ac.description.fitted { ac.clone() } else { ac.armed(chosen) })
    }

    /// The loads, kg a station, of an aircraft with `loading`: None for
    /// its reference loading; an error if the settings' loads are not
    /// one for each of its stations.
    pub fn loads(&self, loading: Option<&sim::loading::Loading>) -> Result<Option<sim::loading::Loads>, String> {
        let Some(load) = &self.load else { return Ok(None) };
        let text = load.iter().map(f64::to_string).collect::<Vec<_>>().join(",");
        let l = loading.ok_or_else(|| format!("load={text}: this aircraft has no loading data"))?;
        let Some(load) = sim::loading::split(l, load) else {
            let names = l.stations.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ");
            return Err(format!("load={text}: use {} loads, one for each of {names}", l.stations.len()));
        };
        Ok(Some(sim::loading::loads(&load.iter().enumerate().map(|(i, v)| v * per(l, i)).collect::<Vec<_>>())))
    }
}

/// One of the unit station `i`'s load is shown in, kg.
pub fn per(l: &sim::loading::Loading, i: usize) -> f64 {
    l.stations[i].unit.as_ref().map_or(l.units.mass_kg, |(_, per)| *per)
}

/// The query of an address, `?` and all (or empty), with its settings'
/// pairs and those of the keys `dropped` taken out and `settings`'
/// printed after the rest: every other pair (`telemetry`, `fresh`,
/// `scale=`, ...) stays as it was, where it was.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn address(query: &str, settings: &Settings, dropped: &[&str]) -> String {
    let mut pairs: Vec<String> = query
        .trim_start_matches('?')
        .split('&')
        .filter(|p| !p.is_empty())
        .filter(|p| {
            let key = p.split('=').next().unwrap_or("");
            !KEYS.contains(&key) && !dropped.contains(&key)
        })
        .map(String::from)
        .collect();
    pairs.extend(settings.print().into_iter().map(|(key, value)| format!("{key}={value}")));
    match pairs.is_empty() {
        true => String::new(),
        false => format!("?{}", pairs.join("&")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(query: &str) -> Result<Settings, String> {
        let mut s = Settings::default();
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            s.read(key, value).unwrap_or_else(|| Err(format!("{key}: not a setting")))?;
        }
        Ok(s)
    }

    fn printed(s: &Settings) -> String {
        s.print().into_iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&")
    }

    /// Every setting set, each away from its default.
    const EVERY: &str = "aircraft=pc21&armament=cannon&airport=KSQL&runway=30&mode=combat&enemy-fire=off&date=2026-06-21&time=05:42:30&wind=270,15&temperature=22.5\
        &pressure=1002&visibility=12&aerosol=maritime-clean&haze-height=600&clouds=SCT035CU+BKN080SC/095&marine=427,300\
        &turbulence=light&load=170,120.5,0,10,0,40&sound=off&lesson=guns&tutorial=climb&auto-rudder=on";

    #[test]
    fn an_address_printed_reads_back_as_itself() {
        let s = read(EVERY).unwrap();
        assert_eq!(printed(&s), EVERY);
        assert_eq!(read(&printed(&s)).unwrap(), s);
        assert_eq!(printed(&Settings::default()), "");
    }

    /// Settings made as the menu makes them, from typed numbers and
    /// numbers worked out (a preset's time, a field's tenths), read back
    /// from their printing as the same, to the bit; and printed again
    /// the same.
    #[test]
    fn settings_round_trip_to_the_bit() {
        // A sequence of numbers that is the same on every run: a hash of
        // the index (README, "Randomness": no stateful generator).
        let u = |i: u64, k: u64| {
            let mut x = (i << 8 | k).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            x ^= x >> 31;
            x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x ^= x >> 29;
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        let kinds = AerosolKind::ALL;
        let groups = ["", "FEW030", "SCT035CU", "SCT035CU+BKN080SC/095", "OVC008ST/012+BKN250CI"];
        for i in 0..2000 {
            let s = Settings {
                aircraft: (u(i, 0) < 0.5).then(|| "pc21".into()),
                armament: (u(i, 51) < 0.5).then(|| "cannon".into()),
                airport: (u(i, 1) < 0.5).then(|| "KHAF".into()),
                runway: (u(i, 2) < 0.5).then(|| "12".into()),
                date: (u(i, 3) < 0.7).then(|| sky::time::civil_from_days((u(i, 4) * 40_000.0) as i64)),
                mode: if u(i, 50) < 0.5 { Mode::Free } else { Mode::Combat },
                enemy_fire: u(i, 52) < 0.5,
                time: (u(i, 5) < 0.7).then(|| match i % 3 {
                    0 => (u(i, 6) * 1440.0).floor() * 60.0,
                    1 => (u(i, 6) * 86_400.0).floor(),
                    _ => u(i, 6) * 86_399.0,
                }),
                wind: ((u(i, 7) * 3600.0).round() / 10.0, (u(i, 8) * 600.0).round() / 10.0),
                temperature: TEMPERATURE.0 + u(i, 9) * (TEMPERATURE.1 - TEMPERATURE.0),
                pressure: (PRESSURE.0 * 10.0 + (u(i, 10) * 2500.0).floor()) / 10.0,
                visibility: MIN_VISIBILITY + u(i, 11) * (MAX_VISIBILITY - MIN_VISIBILITY),
                aerosol: kinds[(u(i, 12) * kinds.len() as f64) as usize],
                haze_height: (MIN_HAZE_HEIGHT + u(i, 13) * (MAX_HAZE_HEIGHT - MIN_HAZE_HEIGHT)).round(),
                clouds: groups[(u(i, 14) * groups.len() as f64) as usize].into(),
                marine: (u(i, 15) < 0.5).then(|| clouds::Marine { inversion: 50.0 + u(i, 16) * 1950.0, thickness: 1.0 + u(i, 17) * 999.0 }),
                turbulence: Turbulence::ALL[(u(i, 52) * 5.0) as usize],
                load: (u(i, 18) < 0.5).then(|| (0..1 + (u(i, 19) * 7.99) as u64).map(|k| (u(i, 20 + k) * 4000.0).round() / 10.0).collect()),
                sound: u(i, 30) < 0.5,
                damage: u(i, 49) < 0.5,
                tutorial: (u(i, 31) < 0.5).then(|| session::tutorial::STEPS[(u(i, 32) * session::tutorial::STEPS.len() as f64) as usize].name.into()),
                lesson: (u(i, 53) < 0.5).then(|| lessons::LESSONS[(u(i, 54) * lessons::LESSONS.len() as f64) as usize].id.into()),
                auto_rudder: u(i, 55) < 0.5,
                tuning: (u(i, 31) < 0.5)
                    .then(|| {
                        let mut t = input::tuning::Tuning {
                            deadzone: (u(i, 32) * 30.0).round() / 100.0,
                            curve: (u(i, 33) * 20.0).round() * 5.0 / 100.0,
                            snap: (u(i, 34) * 15.0).round(),
                            trigger: (u(i, 35) * 30.0).round() / 100.0,
                            look: (1.0 + (u(i, 36) * 11.0).round()) * 25.0 / 100.0,
                            stick: 8.0 + (u(i, 43) * 10.0).round(),
                            ..Default::default()
                        };
                        for (k, axis) in input::tuning::Invert::AXES.into_iter().enumerate() {
                            t.invert.set(axis, u(i, 37 + k as u64) < 0.3);
                        }
                        t
                    })
                    .filter(|t| *t != input::tuning::Tuning::default()),
                mouse: input::mouse::Tuning {
                    travel: 100.0 + (u(i, 44) * 22.0).round() * 50.0,
                    deadzone: (u(i, 45) * 20.0).round(),
                    trim_px: if u(i, 46) < 0.5 { 40.0 } else { -40.0 },
                },
            };
            let text = printed(&s);
            let again = read(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
            // f64's NaN aside, which no setting holds, equality is to the bit.
            assert_eq!(again, s, "{text}");
            assert_eq!(printed(&again), text);
        }
    }

    #[test]
    fn values_read_are_the_canonical_ones() {
        let s = read("clouds=sct035cu,bkn080sc/095&marine=summer").unwrap();
        assert_eq!(printed(&s), "clouds=SCT035CU+BKN080SC/095&marine=427,300");
        assert_eq!(read("clouds=CLR&wind=300,5&sound=on&temperature=15&pressure=1013.25").unwrap(), Settings::default());
        // The weather of the defaults is the page's default weather: the
        // standard atmosphere's, in the default breeze.
        let w = Settings::default().weather();
        assert_eq!((w.temperature_offset, w.sea_level_pressure), (0.0, sim::atmosphere::SEA_LEVEL_PRESSURE));
        assert_eq!((w.aerosol, w.clouds), (Aerosol::CLEAR, clouds::Clouds::CLEAR));
        // Groups as an address had them before there was a printer, the
        // same layers to the bit: the gallery's scenes draw as they did.
        for text in ["SCT035CU", "sct035cu,BKN080SC/095", "FEW030 OVC250CI"] {
            let s = read(&format!("clouds={text}")).unwrap();
            assert_eq!(s.weather().clouds.layers, clouds::Clouds::parse_layers(text).unwrap(), "{text}");
        }
    }

    #[test]
    fn bad_values_are_said() {
        for bad in [
            "date=2026-02-30", "time=24:00", "wind=270", "wind=270,-1", "temperature=warm", "pressure=", "aerosol=smog", "clouds=BKN30",
            "marine=427", "load=", "load=1,,2", "load=-1", "load=1,2,3,4,5,6,7,8,9", "sound=loud", "airport=SQL", "runway=", "aircraft=", "armament=", "tutorial=nowhere",
            "marine=427", "load=", "load=1,,2", "load=-1", "load=1,2,3,4,5,6,7,8,9", "sound=loud", "auto-rudder=loud", "mouse=10", "mouse=400,500", "stick=12,30", "stick=99,30,7", "trigger=x", "look=0", "invert=sideways", "airport=SQL", "runway=", "aircraft=",
        ] {
            let (key, value) = bad.split_once('=').unwrap();
            assert!(Settings::default().read(key, value).unwrap().is_err(), "{bad}");
        }
        assert!(Settings::default().read("telemetry", "").is_none());
    }

    #[test]
    fn the_address_keeps_what_is_not_a_setting() {
        let mut s = read("wind=0,0").unwrap();
        s.temperature = 20.0;
        assert_eq!(
            address("?telemetry&wind=270,15&scale=off&lat=37&fresh", &s, &["lat"]),
            "?telemetry&scale=off&fresh&wind=0,0&temperature=20"
        );
        assert_eq!(address("?wind=270,15", &Settings::default(), &[]), "");
    }

    #[test]
    fn a_tutorial_is_read_by_its_step_and_the_first_without_one() {
        assert_eq!(read("tutorial").unwrap().tutorial.as_deref(), Some("intro"));
        assert_eq!(printed(&read("tutorial=roll-out").unwrap()), "tutorial=roll-out");
        // Ended, it leaves the address and every other pair stays.
        let mut s = read("aircraft=pc21&tutorial=climb").unwrap();
        s.tutorial = None;
        assert_eq!(address("?telemetry&aircraft=pc21&tutorial=climb", &s, &[]), "?telemetry&aircraft=pc21");
    }
}
