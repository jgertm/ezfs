//! The F4U's guns fired in the simulation and heard, beside recordings of
//! real guns: clips, spectrograms, spectra and the pattern of the shots, on
//! one page. sound/README.md, "The guns", says how to run it; `guns.toml`
//! has the cases.

use audio::{Audio, found};
use clap::Parser;
use combat::{Flown, Listener};
use flights::{FRAME, Listeners, RATE, spectrogram, wav};
use glam::DVec3;
use looks::{amplified, apart, ended, level, spectrum};
use page::{CHANGE, Clip, RECORDING};
use serde::Deserialize;
use sim::{Aircraft, DT, State};
use std::fmt::Write;
use std::path::PathBuf;

mod audio;
mod flights;
mod looks;

#[derive(Parser)]
struct Args {
    /// The aircraft's flight model, its glTF model, and the cases: the
    /// target's own arguments give these.
    #[arg(long)]
    flight: PathBuf,
    #[arg(long)]
    model: PathBuf,
    #[arg(long)]
    list: PathBuf,
    /// Where to write index.html and the clips as WAV files.
    #[arg(long)]
    out: PathBuf,
    /// The directory of an earlier run, to say which cases are unchanged.
    #[arg(long)]
    before: Option<PathBuf>,
    #[command(flatten)]
    audio: Audio,
}

#[derive(Deserialize)]
struct List {
    case: Vec<Case>,
}

/// guns.toml says what each is.
#[derive(Clone, Deserialize)]
struct Case {
    name: String,
    #[serde(default)]
    about: String,
    armament: String,
    video: Option<String>,
    #[serde(default)]
    from: f64,
    #[serde(default)]
    to: f64,
    bursts: Vec<[f64; 2]>,
    rate: Option<[f64; 2]>,
    muzzles: Option<usize>,
    mass: Option<f64>,
    velocity: Option<f64>,
    calibre: Option<f64>,
    height: Option<f64>,
    #[serde(default)]
    engine: bool,
    seconds: Option<f64>,
    #[serde(default)]
    sweep: Vec<f64>,
    #[serde(default)]
    bearing: f64,
    #[serde(default)]
    speed: f64,
    place: Option<String>,
    #[serde(default)]
    ear: DVec3,
    camera: Option<[f64; 2]>,
    shown: Option<f64>,
}

/// Longest without a recording, s.
const SECONDS: f64 = 5.5;

/// A case as played: the sound pressure, Pa, and as the simulator plays it.
struct Played {
    pa: Vec<f32>,
    game: Vec<f32>,
    fired: u32,
}

/// The aircraft with the case's guns.
fn armed(ac: &Aircraft, c: &Case) -> Aircraft {
    let number = ac.description.armaments.iter().position(|a| a.id == c.armament).unwrap_or_else(|| panic!("no armament {}", c.armament));
    let mut ac = ac.armed(Some(number));
    let guns = ac.description.armaments[number].guns.as_mut().expect("guns");
    guns.rate = c.rate.unwrap_or(guns.rate);
    guns.muzzles.truncate(c.muzzles.unwrap_or(usize::MAX));
    guns.round.calibre = c.calibre.unwrap_or(guns.round.calibre);
    guns.round.mass = c.mass.unwrap_or(guns.round.mass);
    guns.round.muzzle_velocity = c.velocity.unwrap_or(guns.round.muzzle_velocity);
    ac
}

/// Plays a round of combat as the page does, frame by frame.
fn play(ac: &Aircraft, table: &session::sound::Table, listeners: &Listeners, c: &Case, seconds: f64) -> Played {
    let ac = armed(ac, c);
    let voice = session::sound::aircraft(&ac, table);
    let day = flightlab::Day::STANDARD;
    day.earth(|earth| {
        let riding = c.place.as_deref();
        let site = flightlab::site();
        // In flight at full power, as in a fight; else its guns alone.
        let mut s = if riding.is_some() || c.engine {
            let t = flightlab::trim::trim(&ac, earth, &flightlab::trim::Problem::at_throttle(c.height.unwrap_or(500.0), 140.0, 1.0));
            assert!(t.converged, "the flight did not trim");
            t.state
        } else {
            State::at(sim::geodesy::Geodetic { height: c.height.unwrap_or(1.5), ..site }, 0.0, c.speed)
        };
        let ear = s.pos + s.att * c.ear;
        let mut round = combat::begin(&ac, earth, &combat::field::Place { lat: site.lat, lon: site.lon, heading: 0.0 });
        round.targets.clear();
        round.chosen = None;
        let (mut synth, mut volume) = (sound::Synth::new(RATE), sound::Volume::new(RATE));
        let gain = table.gains()[usize::from(riding == Some("cockpit"))];
        let block = (RATE * FRAME).round() as usize;
        let (mut pa, mut game) = (Vec::new(), Vec::new());
        for n in 0..(seconds / FRAME) as usize {
            let steps = ((n + 1) as f64 * FRAME / DT) as usize - (n as f64 * FRAME / DT) as usize;
            let next = State { pos: s.pos + s.vel * (steps as f64 * DT), ..s };
            let held = c.bursts.iter().any(|b| (b[0]..b[1]).contains(&(n as f64 * FRAME)));
            round = combat::tick(round, &ac, earth, Flown { before: &s, after: &next }, held, steps);
            s = next;
            let heading = sim::telemetry(&ac, earth, &s).heading;
            let (at, moves) = match riding {
                Some("cockpit") => (listeners.cockpit(&s), s.vel),
                Some(_) => (listeners.chase(&s, heading), s.vel),
                None => (ear, DVec3::ZERO),
            };
            let inputs = session::sound::inputs(&ac, earth, &s, at, riding == Some("cockpit"));
            let blasts = combat::heard(&round, &ac, earth, &s, &Listener { at, moves, speed_of_sound: inputs.speed_of_sound });
            let passing = if riding.is_some() { DVec3::ZERO } else { s.att.conjugate() * -s.vel };
            let voices = match riding.is_some() || c.engine {
                true => sound::mixed(&voice, &sound::Inputs { blasts, listener_velocity: passing.to_array(), ..inputs }),
                false => sound::Voices { blasts, ..Default::default() },
            };
            let mut out = vec![0.0f32; block];
            // In the worklet's blocks.
            out.chunks_mut(128).for_each(|b| synth.render(&voices, b));
            pa.extend_from_slice(&out);
            volume.apply(&mut out, gain);
            game.extend_from_slice(&out);
        }
        Played { pa, game, fired: round.fired }
    })
}

/// One listener after the other, as far away as `sweep` says.
fn swept(ac: &Aircraft, table: &session::sound::Table, listeners: &Listeners, c: &Case, seconds: f64) -> Played {
    if c.sweep.is_empty() {
        return play(ac, table, listeners, c, seconds);
    }
    let (sin, cos) = c.bearing.to_radians().sin_cos();
    let below = c.height.unwrap_or(1.5) - 1.5;
    // From a fifth of a second before the first of it that comes.
    let each = laps::parallel::map(&c.sweep, |_, far| {
        let p = play(ac, table, listeners, &Case { ear: DVec3::new(far * cos, far * sin, below), ..c.clone() }, seconds + far / 330.0);
        let first = p.pa.iter().position(|v| v.abs() > 1e-3).unwrap_or(0).saturating_sub((0.2 * RATE) as usize);
        let heard = |x: &[f32]| x.iter().skip(first).take((seconds * RATE) as usize).copied().collect::<Vec<_>>();
        Played { pa: heard(&p.pa), game: heard(&p.game), fired: p.fired }
    });
    Played { pa: each.iter().flat_map(|p| p.pa.clone()).collect(), game: each.iter().flat_map(|p| p.game.clone()).collect(), fired: each.iter().map(|p| p.fired).sum() }
}

/// A sound as a camera with a high-pass (Hz) that is driven into its limit by
/// so many dB records it.
fn filmed(x: &[f32], [low, drive]: [f64; 2]) -> Vec<f32> {
    let peak = x.iter().fold(1e-9f64, |a, v| a.max(f64::from(v.abs())));
    let drive = 10f64.powf(drive / 20.0) / peak;
    // Twice over: such microphones fall by 12 dB an octave.
    let k = 1.0 / (1.0 + std::f64::consts::TAU * low / RATE);
    let mut states = [[0.0f64; 2]; 2];
    let high_passed = |v: f64, [last, y]: &mut [f64; 2]| {
        *y = k * (*y + v - *last);
        *last = v;
        *y
    };
    x.iter()
        .map(|v| {
            let y = states.iter_mut().fold(f64::from(*v), |v, state| high_passed(v, state));
            (y * drive).tanh() as f32
        })
        .collect()
}

/// The sound's level over the clip in steps of `STEP`, dB of its loudest.
const STEP: f64 = 0.004;

fn pattern(x: &[f32]) -> Vec<f64> {
    let n = (STEP * RATE) as usize;
    let rms: Vec<f64> = x.chunks_exact(n).map(|b| b.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / n as f64).collect();
    let most = rms.iter().fold(1e-30f64, |a, b| a.max(*b));
    rms.iter().map(|p| 10.0 * (p / most).max(1e-6).log10()).collect()
}

fn traces(lines: &[(&str, &[f64])]) -> String {
    let (w, h) = (900.0, 40.0 + 110.0 * lines.len() as f64);
    let n = lines.iter().map(|l| l.1.len()).max().unwrap_or(1) as f64;
    let mut s = format!("<svg viewBox='0 0 {w} {h}' role='img' aria-label='Level over time'>");
    for t in 0..=((n * STEP * 2.0) as usize) {
        let x = 20.0 + (w - 40.0) * t as f64 * 0.5 / (n * STEP);
        let _ = write!(s, "<path class='grid' d='M{x:.1} 5V{:.0}'/><text x='{x:.1}' y='{:.0}' text-anchor='middle'>{:.1} s</text>", h - 25.0, h - 8.0, t as f64 * 0.5);
    }
    for (row, (class, line)) in lines.iter().enumerate() {
        let d: String = line.iter().enumerate().map(|(i, db)| format!("{}{:.1} {:.1}", if i == 0 { 'M' } else { 'L' }, 20.0 + (w - 40.0) * i as f64 / n, 8.0 + 110.0 * row as f64 + 100.0 * (-db / 40.0).min(1.0))).collect();
        let _ = write!(s, "<path class='line {class}' style='stroke-width:1' d='{d}'/>");
    }
    s + "</svg>"
}

/// How much is shown closely enough to part the shots, s.
const SHORT: f64 = 1.6;

/// A spectrogram of `seconds` of a sound, a PNG, base64.
fn close(x: &[f32], from: f64, seconds: f64) -> String {
    use base64::Engine;
    let (_, weighted) = spectrum(x);
    let k = (0.632 / weighted.sqrt().max(1e-12)) as f32;
    let shown: Vec<f32> = x.iter().skip((from * RATE) as usize).take((seconds * RATE) as usize).map(|v| v * k).collect();
    let mut png = Vec::new();
    spectrogram(&mut png, &shown, 512, (60.0 * seconds) as usize, 220).expect("the spectrogram");
    base64::engine::general_purpose::STANDARD.encode(png)
}

fn picture(name: (&str, &str), png: &str) -> String {
    format!("<figure><figcaption class='{}'>{}</figcaption><img alt='Spectrogram' style='width:100%;height:220px' src='data:image/png;base64,{png}'></figure>", name.1, name.0)
}

fn main() {
    let args = Args::parse();
    let out = match std::env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) if args.out.is_relative() => PathBuf::from(dir).join(&args.out),
        _ => args.out.clone(),
    };
    std::fs::create_dir_all(&out).expect("the output directory");
    let read = |p: &PathBuf| std::fs::read_to_string(found(p)).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let list: List = toml::from_str(&read(&args.list)).expect("the cases");
    let text = read(&args.flight);
    let ac = Aircraft::from_json(&text).expect("the flight model");
    let table = session::sound::table(&text).expect("the [sound] table").expect("a [sound] table");
    let listeners = Listeners::new(&ac, &std::fs::read(found(&args.model)).expect("the model"));

    let made = laps::parallel::map(&list.case, |_, c| {
        let seconds = if c.video.is_some() { c.to - c.from } else { c.seconds.unwrap_or(SECONDS) };
        let p = swept(&ac, &table, &listeners, c, seconds);
        let most = p.game.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        let bent = p.game.iter().filter(|v| v.abs() > 0.7).count() as f64 / p.game.len() as f64;
        let mut told = format!("{}: {} rounds, {:.0} dB(A), peak {most:.2} of full scale, {:.1} % limited", c.name, p.fired, 10.0 * (spectrum(&p.pa).1 / 4e-10).log10(), 100.0 * bent);
        let from = (c.bursts[0][0] - 0.1).max(0.0);
        let shown = if c.sweep.is_empty() { c.shown.unwrap_or(SHORT) } else { p.pa.len() as f64 / RATE };
        let n: String = c.name.chars().map(|k| if k.is_ascii_alphanumeric() || k == '.' { k } else { '-' }).collect();
        let before = args.before.as_ref().and_then(|dir| std::fs::read(found(&dir.join(format!("{n}-game.wav")))).ok());
        let write = |what: &str, x: &[f32]| wav(&out.join(format!("{n}-{what}.wav")), RATE as u32, &Clip::new(RATE as u32, x).bytes()).expect("the WAV");
        write("game", &p.game);
        let game = Clip::new(RATE as u32, &p.game);
        // The same as it was, to the sample: the file is.
        let same = before.map(|b| b == std::fs::read(out.join(format!("{n}-game.wav"))).expect("the WAV"));
        let same = match same {
            Some(true) => "<p><b>Unchanged: the same samples as before.</b></p>",
            Some(false) => "<p>Changed.</p>",
            None => "",
        };
        told += if same.contains("same") { ", unchanged" } else { "" };
        let mut html = format!("<article><h3>{}</h3>{same}", c.name);
        match &c.video {
            Some(video) => {
                let real = args.audio.of(video, c.from, c.to);
                let there = c.camera.map_or(p.pa.clone(), |camera| filmed(&p.pa, camera));
                let ((_, a), (_, b)) = (level(&real), level(&there));
                let bands = |l: &page::Look| (0..9).map(|o| format!("{:5.1}", 10.0 * (0..3).map(|i| 10f64.powf(l.bands[3 * o + i] / 10.0)).sum::<f64>().log10())).collect::<String>();
                let _ = write!(told, "\n  {:.1} dB apart\n  recording {}\n  model     {}", apart(&b.bands, &a.bands), bands(&a), bands(&b));
                let look = |x: &[f32]| { let (gain, _) = level(x); amplified(x, gain) };
                write("recording", &look(&real));
                write("beside", &look(&there));
                let source = match video.as_str() {
                    "a10_strafe" => "https://www.dvidshub.net/video/858493/422nd-tes-10-strafe".to_string(),
                    _ => format!("https://www.youtube.com/watch?v={video}&t={:.0}s", c.from),
                };
                let _ = write!(html, "<p>Recording: {}, from {:.0} s. <a href='{source}'>source</a></p><div class='switches'>", c.about, c.from);
                html += &page::switch((RECORDING, &ended(&real), 1.0), (CHANGE, &ended(&there), 1.0));
                for (name, x) in [(RECORDING, &real), (CHANGE, &there)] {
                    let _ = write!(html, "<button type='button'>{}{}</button>", name.0, page::clip((name, &ended(x), 1.0)));
                }
                let _ = write!(html, "<button type='button'>In the game{}</button></div><output></output>", page::clip((("In the game", "change"), &game, 1.0)));
                html += &picture(RECORDING, &close(&real, from, shown));
                html += &picture(CHANGE, &close(&there, from, shown));
                html += &traces(&[("recording", &pattern(&real)), ("change", &pattern(&there))]);
                html += &page::chart(&[(RECORDING, &a), (CHANGE, &b)]);
            }
            None => {
                let (_, look) = level(&p.pa);
                let _ = write!(html, "<p>No recording</p><div class='switches'><button type='button'>In the game{}</button>", page::clip((("In the game", "change"), &game, 1.0)));
                if !c.sweep.is_empty() {
                    let each = p.pa.chunks(p.pa.len().div_ceil(c.sweep.len()));
                    let even: Vec<f32> = each.flat_map(|x| amplified(x, level(x).0)).collect();
                    let _ = write!(html, "<button type='button'>Each distance equally loud{}</button>", page::clip((("Each distance equally loud", "change"), &Clip::new(RATE as u32, &even), 1.0)));
                    write("even", &even);
                }
                html += "</div><output></output>";
                html += &picture(CHANGE, &close(&p.pa, from, shown));
                html += &traces(&[("change", &pattern(&p.pa))]);
                html += &page::chart(&[(CHANGE, &look)]);
            }
        }
        println!("{told}");
        html + "</article>"
    });
    let html = format!(
        "<!DOCTYPE html><html lang='en'><meta charset='utf-8'><meta name='viewport' content='width=device-width'><title>Guns</title><style>:root{{color-scheme:light dark;font:14px/1.4 system-ui}}body{{margin:1.5rem}}{}.sound{{grid-template-columns:repeat(auto-fit,minmax(min(100%,640px),1fr))}}</style><script>{}</script><h1>Guns</h1><p>“Recording ⇄ This change” plays two seconds of each in turn, equally loud, to 10 kHz, this change as the recording’s camera hears it. “In the game” is as loud as the game plays it. Spectrograms: from the trigger on, 20 Hz to 20 kHz. Below them: level over time, 40 dB; third octaves. The far cases come first, the near ones after them.</p><div class='sound'>{}</div></html>",
        page::STYLE,
        page::SCRIPT,
        made.concat()
    );
    std::fs::write(out.join("index.html"), html).expect("the page");
    println!("{}", out.join("index.html").display());
}
