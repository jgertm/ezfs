//! The aircraft the build offers, as data the build compiles in: each
//! aircraft's id, name and cockpit panel. The build writes `AIRCRAFT`
//! from the airframe files of `//assets/aircraft:aircraft`, in its order
//! (tools/aircraft/table.py). The page's list, `aircraft.json`, has the
//! same aircraft with the files to fetch.

mod fleet;

pub use fleet::AIRCRAFT;

/// What the panel shows, and so which code draws it
/// (app/src/instruments.rs). An airframe file's `panel.kind` names one
/// in snake case. Each kind has fixed dial ranges and markings: another
/// aircraft may use a kind only if they are also its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelKind {
    /// Six round instruments of a light aircraft, with the airspeed arcs
    /// and the red line of the 172S.
    SixPack,
    /// Six round instruments of a 1940s fighter: a 400 kt airspeed
    /// dial, a needle-and-ball turn indicator and a drum directional gyro.
    FighterSixPack,
    /// Three displays of a tandem turboprop trainer.
    Glass,
}

/// The attitude indicator's face, for a test of what covers it.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    /// The pilot's eye in the model's axes, m: the model's `pilot_eye`.
    pub eye: [f32; 3],
    /// The face's centre, panel pixels.
    pub centre: [f32; 2],
    /// The face's radius, panel pixels.
    pub radius: f32,
}

/// A cockpit panel: an airframe file's `[panel]`.
#[derive(Clone, Copy, Debug)]
pub struct Panel {
    pub kind: PanelKind,
    /// Width and height, panel pixels.
    pub size: (u32, u32),
    /// The panel's centre in the model's axes, m.
    pub centre: [f32; 3],
    /// Metres for each panel pixel.
    pub scale: f32,
    pub face: Face,
}

#[derive(Clone, Copy, Debug)]
pub struct Aircraft {
    /// The id in `aircraft.json` and in the page's `aircraft` setting.
    pub id: &'static str,
    pub name: &'static str,
    /// None for an aircraft whose cockpit has no drawn panel.
    pub panel: Option<Panel>,
}

/// The aircraft with `id`.
pub fn find(id: &str) -> Option<&'static Aircraft> {
    AIRCRAFT.iter().find(|a| a.id == id)
}

/// Every id, as a message names them: "c172sp, pc21 or f4u".
pub fn ids() -> String {
    let ids: Vec<&str> = AIRCRAFT.iter().map(|a| a.id).collect();
    match ids.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => ids.concat(),
    }
}
