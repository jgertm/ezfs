//! An aircraft's sound beside recordings of the real one and beside its
//! sound on main, as a part of an HTML page. `compare` makes the data
//! (sound/README.md), and //comparisons shows what a change did to them.
//!
//! One file holds all of an aircraft's cases, so that a change to one shows
//! them all.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use std::fmt::Write;

/// What a page needs once: in its head.
pub const STYLE: &str = include_str!("page.css");
pub const SCRIPT: &str = include_str!("page.js");

/// The end of the name of a file with a `Sound`, as JSON.
pub const SUFFIX: &str = ".sound.json";

/// Third-octave bands, 25 Hz to 10 kHz.
pub const BANDS: usize = 27;

pub fn centre(i: usize) -> f64 {
    1000.0 * 2f64.powf((i as f64 - 16.0) / 3.0)
}

/// Samples of 16 bits, base64.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Clip {
    pub rate: u32,
    pub samples: String,
}

impl Clip {
    pub fn new(rate: u32, x: &[f32]) -> Clip {
        let bytes: Vec<u8> = x.iter().flat_map(|x| ((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()).collect();
        Clip { rate, samples: STANDARD.encode(bytes) }
    }

    /// The samples, little-endian.
    pub fn bytes(&self) -> Vec<u8> {
        STANDARD.decode(&self.samples).expect("samples in base64")
    }

    fn values(&self) -> Result<Vec<f64>, String> {
        let bytes = STANDARD.decode(&self.samples).map_err(|e| e.to_string())?;
        Ok(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f64).collect())
    }
}

/// A sound's picture and its third octaves, dB of its A-weighted level.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Look {
    /// A PNG, base64, and the seconds it shows.
    pub spectrogram: String,
    pub seconds: f64,
    pub bands: Vec<f64>,
}

/// A recording, and the synthesizer heard as it was: both cut where a
/// camera's own sound begins, and equally loud.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Recorded {
    pub source: String,
    pub recording: Clip,
    pub synthesizer: Clip,
    pub look: Look,
    /// The synthesizer's picture, heard as it was.
    #[serde(default)]
    pub there: Option<Look>,
    #[serde(default)]
    pub bands: Vec<Band>,
}

/// A band that stands out in the recording: its middle and width, Hz, what
/// makes it, and how far it stands out over the bands beside it, dB, in the
/// recording and in the synthesizer.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Band {
    pub at: f64,
    pub width: f64,
    pub cause: String,
    pub recording: f64,
    pub change: f64,
}

/// The A-weighted level round the aircraft, dB(A), from ahead by the right,
/// at equal angles: all of it, its propeller's and its engine's.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Round {
    pub metres: f64,
    pub all: Vec<f64>,
    pub propeller: Vec<f64>,
    pub engine: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Case {
    pub power: String,
    pub place: String,
    /// The propeller's speed, rev/min, and the level in the simulator.
    pub rpm: f64,
    pub dba: f64,
    /// As the simulator plays it, brought to one level.
    pub clip: Clip,
    pub look: Look,
    pub recorded: Option<Recorded>,
    /// For the first case at each power.
    pub round: Option<Round>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Sound {
    pub cases: Vec<Case>,
}

/// Two clips differ by less than this part of their pressure if no one can
/// hear it: 60 dB down.
const SAME: f64 = 1e-3;

/// How far the pressure of a case is from another's, from 0 to 1.
fn apart(a: &Case, b: &Case) -> Result<f64, String> {
    let (x, y) = (a.clip.values()?, b.clip.values()?);
    if x.len() != y.len() || a.clip.rate != b.clip.rate {
        return Ok(1.0);
    }
    // The clips are at one level: with their own back.
    let k = 10f64.powf((a.dba - b.dba) / 20.0);
    let square = |v: f64| v * v;
    let far: f64 = x.iter().zip(&y).map(|(x, y)| square(k * x - y)).sum();
    let all: f64 = x.iter().zip(&y).map(|(x, y)| square(k * x).max(square(*y))).sum();
    Ok((far / all.max(1e-9)).sqrt().min(1.0))
}

/// The part of the cases that changed and how far they are apart on average,
/// each from 0 to 1, or nothing if all is the same.
pub fn difference(before: &Sound, after: &Sound) -> Result<Option<(f64, f64)>, String> {
    let of = |s: &Sound, c: &Case| s.cases.iter().find(|b| (&b.power, &b.place) == (&c.power, &c.place)).cloned();
    let far = after.cases.iter().map(|c| of(before, c).map_or(Ok(1.0), |b| apart(&b, c))).collect::<Result<Vec<f64>, _>>()?;
    let level = |s: &Sound| s.cases.iter().filter_map(|c| c.round.clone()).flat_map(|r| [r.all, r.propeller, r.engine]).flatten().collect::<Vec<_>>();
    let (a, b) = (level(before), level(after));
    let round = a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 0.05);
    let recorded = |s: &Sound| s.cases.iter().map(|c| c.recorded.as_ref().map(|r| r.recording.clone())).collect::<Vec<_>>();
    if before.cases.len() == after.cases.len() && far.iter().all(|f| *f < SAME) && round && recorded(before) == recorded(after) {
        return Ok(None);
    }
    let n = far.len().max(1) as f64;
    Ok(Some((far.iter().filter(|f| **f >= SAME).count() as f64 / n, far.iter().sum::<f64>() / n)))
}

/// The names of the sounds, with the class that gives each its colour.
pub const RECORDING: (&str, &str) = ("Recording", "recording");
const MAIN: (&str, &str) = ("main", "main");
pub const CHANGE: (&str, &str) = ("This change", "change");

pub fn chart(lines: &[((&str, &str), &Look)]) -> String {
    let (w, h) = (520.0, 190.0);
    let x = |i: usize| 34.0 + (w - 44.0) * i as f64 / (BANDS - 1) as f64;
    let y = |db: f64| 8.0 + (h - 30.0) * (8.0 - db.clamp(-52.0, 8.0)) / 60.0;
    let mut s = format!("<svg viewBox='0 0 {w} {h}' role='img' aria-label='Third octaves'>");
    for db in [0, -20, -40] {
        let y = y(db as f64);
        let _ = write!(s, "<path class='grid' d='M34 {y:.1}H{}'/><text x='28' y='{:.1}' text-anchor='end'>{db}</text>", w - 10.0, y + 4.0);
    }
    for (i, label) in [(1, "31"), (4, "63"), (7, "125"), (10, "250"), (13, "500"), (16, "1k"), (19, "2k"), (22, "4k"), (25, "8k")] {
        let _ = write!(s, "<text x='{:.1}' y='{}' text-anchor='middle'>{label}</text>", x(i), h - 6.0);
    }
    for ((_, class), look) in lines {
        let d: String = look.bands.iter().enumerate().map(|(i, db)| format!("{}{:.1} {:.1}", if i == 0 { 'M' } else { 'L' }, x(i), y(*db))).collect();
        let _ = write!(s, "<path class='line {class}' d='{d}'/>");
    }
    s + "</svg>"
}

/// The levels at the middle and at the outermost ring of every polar chart,
/// dB(A): one scale, to compare powers and aircraft by. A turboprop at idle
/// and a jet with its afterburner are both within it.
const QUIETEST: f64 = 20.0;
const LOUDEST: f64 = 140.0;

/// The level all round the aircraft at the hub's height, by source: a polar
/// chart, the nose up.
fn polar(name: &str, r: &Round) -> String {
    let radius = |db: f64| 120.0 * ((db - QUIETEST) / (LOUDEST - QUIETEST)).clamp(0.0, 1.0);
    let mut s = format!("<figure><figcaption>{name}</figcaption><svg viewBox='-170 -140 340 295' role='img' aria-label='Level all round'>");
    for ring in 1..=6 {
        let db = QUIETEST + 20.0 * ring as f64;
        let _ = write!(s, "<circle class='grid' r='{}'/><text x='3' y='{}'>{db:.0}</text>", radius(db), 11.0 - radius(db));
    }
    s += "<path class='grid' d='M-120 0H120M0-120V120'/><text y='-125' text-anchor='middle'>nose</text><text x='125' y='4'>right</text>";
    for (i, (name, class, level)) in [("all", "all", &r.all), ("propeller", "propeller", &r.propeller), ("engine", "engine", &r.engine)].iter().enumerate() {
        let d: String = level
            .iter()
            .enumerate()
            .map(|(k, db)| {
                let (sin, cos) = (k as f64 / level.len() as f64 * std::f64::consts::TAU).sin_cos();
                format!("{}{:.1} {:.1}", if k == 0 { 'M' } else { 'L' }, radius(*db) * sin, -radius(*db) * cos)
            })
            .collect();
        let _ = write!(s, "<path class='line {class}' d='{d}Z'/><text class='{class}' x='{}' y='148'>{name}</text>", -120 + 90 * i as i32);
    }
    s + "</svg></figure>"
}

/// A sound for page.js: its name, its samples and its gain.
pub fn clip(((name, class), clip, gain): ((&str, &str), &Clip, f64)) -> String {
    format!("<data class='{class}' value='{}' data-rate='{}' data-gain='{gain:.4}' data-name='{name}'></data>", clip.samples, clip.rate)
}

/// A button that plays two sounds in turn.
pub fn switch(a: ((&str, &str), &Clip, f64), b: ((&str, &str), &Clip, f64)) -> String {
    format!("<button type='button'>{} ⇄ {}{}{}</button>", a.0.0, b.0.0, clip(a), clip(b))
}

/// The bands that stand out in the recording, each with its number.
fn bands(before: Option<&Case>, r: &Recorded) -> String {
    if r.bands.is_empty() {
        return String::new();
    }
    let old = before.and_then(|b| b.recorded.as_ref());
    let mut s = String::from("<table><tr><th>Hz<th>Width<th class='recording'>Recording");
    if old.is_some() {
        s += "<th class='main'>main";
    }
    s += "<th class='change'>This change<th>Cause</tr>";
    for b in &r.bands {
        let _ = write!(s, "<tr><td>{:.0}<td>{:.0}<td>{:.1}", b.at, b.width, b.recording);
        if let Some(old) = old {
            s += &old.bands.iter().find(|o| (o.at, o.width) == (b.at, b.width)).map_or("<td>–".into(), |o| format!("<td>{:.1}", o.change));
        }
        let _ = write!(s, "<td>{:.1}<td>{}</tr>", b.change, b.cause);
    }
    s + "</table>"
}

fn case(before: Option<&Case>, c: &Case) -> String {
    let mut s = format!("<article><h3>{}, {}</h3><p>{:.0} dB(A)", c.power, c.place, c.dba);
    // A jet has no propeller.
    if c.rpm > 0.0 {
        let _ = write!(s, ", propeller {:.0} rev/min", c.rpm);
    }
    if let Some(b) = before {
        let _ = write!(s, " · on main {:.0} dB(A)", b.dba);
    }
    if let Some(r) = &c.recorded {
        let _ = write!(s, " · <a href='{}'>source</a>", r.source);
    }
    s += "</p><div class='switches'>";
    if let Some(r) = &c.recorded {
        s += &switch((RECORDING, &r.recording, 1.0), (CHANGE, &r.synthesizer, 1.0));
    }
    if let Some(b) = before {
        // As loud beside each other as in the simulator.
        let k = 10f64.powf((b.dba - c.dba) / 20.0);
        s += &switch((MAIN, &b.clip, k.min(1.0)), (CHANGE, &c.clip, (1.0 / k).min(1.0)));
    }
    if c.recorded.is_none() && before.is_none() {
        s += &format!("<button type='button'>{}{}</button>", CHANGE.0, clip((CHANGE, &c.clip, 1.0)));
    }
    s += "</div><output></output>";
    let mut looks: Vec<((&str, &str), &Look)> = Vec::new();
    looks.extend(c.recorded.as_ref().map(|r| (RECORDING, &r.look)));
    looks.extend(before.map(|b| (MAIN, &b.look)));
    // Beside a recording, as heard in its place.
    looks.insert(looks.len().min(1), (CHANGE, c.recorded.as_ref().and_then(|r| r.there.as_ref()).unwrap_or(&c.look)));
    let longest = looks.iter().map(|l| l.1.seconds).fold(0.1, f64::max);
    for ((name, class), look) in &looks {
        let _ = write!(s, "<figure><figcaption class='{class}'>{name}</figcaption><img alt='Spectrogram' src='data:image/png;base64,{}' style='width:{:.0}%'></figure>", look.spectrogram, 100.0 * look.seconds / longest);
    }
    s += &c.recorded.as_ref().map_or(String::new(), |r| bands(before, r));
    s + &chart(&looks) + "</article>"
}

/// The cases of `after` beside those of `before`.
pub fn html(before: Option<&Sound>, after: &Sound) -> String {
    let of = |c: &Case| before.and_then(|s| s.cases.iter().find(|b| (&b.power, &b.place) == (&c.power, &c.place)));
    let mut s = String::from("<p>A button plays two sounds in turn, two seconds each. A recording and the synthesizer are equally loud and end at 10 kHz. main and this change are as loud as in the simulator. Spectrograms: 20 Hz to 20 kHz, lines at 100 Hz, 1 kHz and 10 kHz. Beside a recording, this change is heard from the direction of its camera, with the reflection of its ground and the resonances of the camera. Curves: third octaves, dB of the A-weighted level. Tables: how far a band stands out over the bands beside it, dB.</p><div class='sound'>");
    after.cases.iter().for_each(|c| s += &case(of(c), c));
    for c in &after.cases {
        let Some(r) = &c.round else { continue };
        let old = of(c).and_then(|b| b.round.as_ref());
        let _ = write!(s, "<article><h3>{}, all round</h3><p>dB(A) {:.0} m from the hub</p><div class='round'>", c.power, r.metres);
        s += &old.map_or(String::new(), |r| polar(MAIN.0, r));
        s += &polar(CHANGE.0, r);
        s += "</div></article>";
    }
    s + "</div>"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(level: f32, dba: f64) -> Sound {
        let look = Look { spectrogram: String::new(), seconds: 1.0, bands: vec![0.0; BANDS] };
        let clip = Clip::new(100, &(0..400).map(|i| level * (i as f32 / 7.0).sin()).collect::<Vec<_>>());
        let round = Round { metres: 30.0, all: vec![90.0; 8], propeller: vec![80.0; 8], engine: vec![85.0; 8] };
        let case = |place: &str| Case { power: "idle".into(), place: place.into(), rpm: 500.0, dba, clip: clip.clone(), look: look.clone(), recorded: None, round: Some(round.clone()) };
        Sound { cases: vec![case("chase"), case("cockpit")] }
    }

    #[test]
    fn a_change_is_told_by_its_size() {
        let a = sound(0.5, 80.0);
        assert_eq!(difference(&a, &a), Ok(None));
        // Louder alone, which the clips do not show: they are at one level.
        let (part, far) = difference(&a, &sound(0.5, 86.0)).unwrap().unwrap();
        assert!(part == 1.0 && (far - 0.5).abs() < 0.01, "{part} {far}");
        // One case of two.
        let mut b = a.clone();
        b.cases[1] = sound(0.25, 80.0).cases[1].clone();
        assert_eq!(difference(&a, &b).unwrap().unwrap().0, 0.5);
    }

    #[test]
    fn main_and_the_change_play_as_loud_as_they_are() {
        let page = html(Some(&sound(0.5, 80.0)), &sound(0.5, 86.0206));
        assert_eq!(page.matches("main ⇄ This change").count(), 2);
        assert_eq!((page.matches("data-gain='0.5000' data-name='main'").count(), page.matches("data-gain='1.0000' data-name='This change'").count()), (2, 2));
        assert_eq!(page.matches("Level all round").count(), 4);
    }
}
