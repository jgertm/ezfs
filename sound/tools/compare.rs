//! An aircraft at idle and at full power, heard from the chase camera and
//! from the cockpit, beside recordings of the real one: WAV files and a page
//! that plays them side by side, with their spectra and spectrograms, how
//! far apart the spectra are, and how loud the aircraft is all round.
//! sound/README.md says how to run it.
//!
//! The clips and the spectra are all brought to one A-weighted level: a
//! camera's recording has none of its own.

use base64::Engine;
use clap::Parser;
use flights::{FRAME, Listeners, RATE, spectrogram, wav};
use serde::Deserialize;
use sound::spectrum::{a_weight, level_a};
use sim::{Controls, DT, State, step};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

mod flights;

#[derive(Parser)]
struct Args {
    /// The aircraft's name, its flight model and its glTF model, and the
    /// list of its recordings: the target's own arguments give these.
    #[arg(long)]
    name: String,
    #[arg(long)]
    flight: PathBuf,
    #[arg(long)]
    model: PathBuf,
    #[arg(long)]
    list: Option<PathBuf>,
    /// Where to write the files.
    #[arg(long)]
    out: PathBuf,
    /// Where the recordings are kept, as <video>.wav; without it the page
    /// has the synthesiser alone.
    #[arg(long)]
    recordings: Option<PathBuf>,
    /// An earlier run's --out.
    #[arg(long)]
    before: Option<PathBuf>,
    /// Seconds of each flight.
    #[arg(long, default_value_t = 8.0)]
    seconds: f64,
}

#[derive(Default, Deserialize)]
struct Recordings {
    recording: Vec<Recording>,
}

#[derive(Clone, Deserialize)]
struct Recording {
    power: String,
    place: String,
    video: String,
    from: f64,
    to: f64,
    /// The propeller's speed as heard, rev/min: the comparison has it too, so
    /// that the pitches are alike. At full power the governor holds it;
    /// without one, and at idle, the propeller's load is taken as its square.
    speed: Option<f64>,
    /// How far the aircraft was, m, if far: the clip is then heard through as
    /// much air, which takes the high frequencies. Its place stays the
    /// camera's.
    distance: Option<f64>,
    /// The resonances of the camera and what holds it: Hz, dB and Q. The
    /// synthesizer's clip is heard through them too.
    #[serde(default)]
    colour: Vec<[f64; 3]>,
}

impl Recordings {
    fn of(&self, power: &str, place: &str) -> Option<&Recording> {
        self.recording.iter().find(|r| (&*r.power, &*r.place) == (power, place))
    }
}

/// The A-weighted level the clips are brought to, of full scale.
const CLIP: f64 = 0.08;

/// Third-octave bands, 25 Hz to 10 kHz.
const BANDS: usize = 27;
fn centre(i: usize) -> f64 {
    1000.0 * 2f64.powf((i as f64 - 16.0) / 3.0)
}

/// The power in each third octave, and the A-weighted power.
fn spectrum(x: &[f32]) -> ([f64; BANDS], f64) {
    const N: usize = 1 << 15;
    let (mut bands, mut weighted) = ([0.0; BANDS], 0.0);
    let frames: Vec<_> = (0..).map(|k| k * N / 2).take_while(|a| a + N <= x.len()).collect();
    for a in &frames {
        for (k, p) in sound::spectrum::power(&x[*a..a + N]).iter().enumerate().skip(1) {
            let f = k as f64 * RATE / N as f64;
            weighted += p * 10f64.powf(a_weight(f) / 10.0) / frames.len() as f64;
            let i = (3.0 * (f / 1000.0).log2()).round() + 16.0;
            if (0.0..BANDS as f64).contains(&i) {
                bands[i as usize] += p / frames.len() as f64;
            }
        }
    }
    (bands, weighted)
}

/// A clip brought to `CLIP`, and its third octaves, dB of its A-weighted level.
fn level(x: &[f32]) -> (Vec<f32>, [f64; BANDS]) {
    let (bands, weighted) = spectrum(x);
    let k = CLIP / weighted.sqrt().max(1e-12);
    let clip = x.iter().map(|v| sound::synth::limit(*v as f64 * k) as f32).collect();
    (clip, bands.map(|p| 10.0 * (p / weighted).max(1e-9).log10()))
}

fn read_wav(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let at = bytes.windows(4).position(|w| w == b"data").expect("a WAV file's data") + 8;
    bytes[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect()
}

fn run(command: &mut Command) {
    let status = command.status().unwrap_or_else(|e| panic!("{command:?}: {e}"));
    assert!(status.success(), "{command:?}: {status}");
}

/// The recording's samples, fetched if they are not in `dir`.
fn recorded(dir: &Path, r: &Recording) -> Vec<f32> {
    let path = dir.join(format!("{}.wav", r.video));
    if !path.exists() {
        let (raw, partial) = (dir.join(format!("{}.audio", r.video)), dir.join(format!("{}.partial.wav", r.video)));
        run(Command::new("yt-dlp").args(["-q", "--no-warnings", "-f", "bestaudio", "-o"]).arg(&raw).arg(format!("https://www.youtube.com/watch?v={}", r.video)));
        run(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y", "-i"]).arg(&raw).args(["-ac", "1", "-ar", "48000"]).arg(&partial));
        std::fs::rename(&partial, &path).unwrap();
    }
    let x = read_wav(&path);
    let at = |t: f64| ((t * RATE) as usize).min(x.len());
    x[at(r.from)..at(r.to)].to_vec()
}

struct Case {
    power: &'static str,
    place: &'static str,
    frames: Vec<sound::Inputs>,
}

/// The aircraft held on its brakes at idle, and climbing at full power at
/// its speed of best climb, each heard from both places.
fn cases(ac: &sim::Aircraft, listeners: &Listeners, list: &Recordings, seconds: f64) -> Vec<Case> {
    let day = flightlab::Day::STANDARD;
    // Near the speed of best climb: 4 m/s apart, near enough for a sound.
    let speeds: Vec<f64> = (7..30).map(|k| 4.0 * k as f64).collect();
    let rates = laps::parallel::map(&speeds, |_, v| {
        day.earth(|earth| {
            let t = flightlab::measure::climb(ac, earth, 300.0, *v, 1.0, 0.0);
            if t.converged { flightlab::measure::rate_of_climb(&t) } else { f64::MIN }
        })
    });
    let climb = speeds[(0..speeds.len()).max_by(|a, b| rates[*a].total_cmp(&rates[*b])).unwrap()];
    day.earth(|earth| {
        let site = flightlab::site();
        let idle = Controls { brake: 1.0, ..Controls::default() };
        let rest = State::at_rest(ac, earth, site.lat, site.lon, 0.0, &idle);
        let steps = (FRAME / DT).round() as usize;
        [("idle", "chase"), ("idle", "cockpit"), ("full", "chase"), ("full", "cockpit")].map(|(power, place)| {
            let mut ac = ac.clone();
            let speed = list.of(power, place).and_then(|r| r.speed);
            let governed = power == "full" && ac.rotor.governor.is_some();
            if let (true, Some(speed), Some(g)) = (governed, speed, ac.rotor.governor.as_mut()) {
                g.rpm = speed;
            }
            let (mut s, controls) = if power == "idle" {
                (rest, idle)
            } else {
                let full = flightlab::trim::trim(&ac, earth, &flightlab::trim::Problem::at_throttle(300.0, climb, 1.0));
                assert!(full.converged, "the climb did not trim");
                (full.state, full.controls)
            };
            let mut frames = Vec::new();
            for i in 0..(seconds / DT) as usize {
                if i % steps == 0 {
                    let inside = place == "cockpit";
                    let at = if inside { listeners.cockpit(&s) } else { listeners.chase(&s, sim::telemetry(&ac, earth, &s).heading) };
                    let mut heard = session::sound::inputs(&ac, earth, &s, at, inside);
                    if let (false, Some(speed)) = (governed, speed) {
                        let k = speed * std::f64::consts::TAU / 60.0 / heard.shaft_speed;
                        heard.shaft_speed *= k;
                        heard.thrust *= k * k;
                        heard.torque *= k * k;
                    }
                    frames.push(heard);
                }
                s = step(&ac, earth, &s, &controls, DT);
            }
            Case { power, place, frames }
        }).into()
    })
}

/// How far from the hub the directivity is worked out, m.
const ROUND: f64 = 30.0;

/// The A-weighted level all round the aircraft at the hub's height, by
/// source: a polar chart, the nose up.
fn directivity(ac: &sound::Aircraft, s: &sound::Inputs) -> String {
    let parts: [(&str, &str, fn(&mut sound::Voices)); 3] = [
        ("all", "#1a1a1a", |_| ()),
        ("propeller", "#c2570c", |v| {
            v.exhaust = Default::default();
            (v.whine, v.shaft) = (0.0, 0.0);
            for i in [sound::model::WING, sound::model::CORE, sound::model::JET] {
                v.bands[i].rms = 0.0;
            }
        }),
        ("engine", "#1d6fd1", |v| {
            v.harmonics = Default::default();
            for i in [sound::model::WING, sound::model::VORTEX] {
                v.bands[i].rms = 0.0;
            }
        }),
    ];
    let levels = parts.map(|(_, _, keep)| {
        (0..72).map(|k| {
            let (sin, cos) = (k as f64 * 5f64.to_radians()).sin_cos();
            let mut v = sound::mixed(ac, &sound::Inputs { listener: [ROUND * cos, ROUND * sin, 0.0], inside: false, ..*s });
            keep(&mut v);
            level_a(&v)
        }).collect::<Vec<f64>>()
    });
    let top = (levels[0].iter().cloned().fold(f64::MIN, f64::max) / 10.0).ceil() * 10.0;
    let radius = |db: f64| 120.0 * ((db - top + 40.0) / 40.0).clamp(0.0, 1.0);
    let mut out = String::from("<svg viewBox='-170 -140 340 295'>");
    for ring in 1..=4 {
        let db = top - 40.0 + 10.0 * ring as f64;
        write!(out, "<circle r='{}' fill='none' stroke='#ddd'/><text x='3' y='{}'>{db:.0}</text>", radius(db), 11.0 - radius(db)).unwrap();
    }
    out += "<path d='M-120 0H120M0-120V120' stroke='#ddd'/><text y='-125' text-anchor='middle'>nose</text><text x='125' y='4'>right</text>";
    for ((name, colour, _), (i, level)) in parts.iter().zip(levels.iter().enumerate()) {
        let d: String = level.iter().enumerate().map(|(k, db)| {
            let (sin, cos) = (k as f64 * 5f64.to_radians()).sin_cos();
            format!("{}{:.1} {:.1}", if k == 0 { 'M' } else { 'L' }, radius(*db) * sin, -radius(*db) * cos)
        }).collect();
        write!(out, "<path d='{d}Z' fill='none' stroke='{colour}' stroke-width='2'/><text x='{}' y='148' style='fill:{colour};font-weight:600'>{name}</text>", -120 + 90 * i as i32).unwrap();
    }
    out + "</svg>"
}

/// How far apart two spectra are over 50 Hz to 5 kHz: the root mean
/// square of the bands' differences, dB, their mean taken out.
fn apart(a: &[f64; BANDS], b: &[f64; BANDS]) -> f64 {
    let d: Vec<f64> = (0..BANDS).filter(|i| (45.0..5500.0).contains(&centre(*i))).map(|i| a[i].max(-50.0) - b[i].max(-50.0)).collect();
    let mean = d.iter().sum::<f64>() / d.len() as f64;
    (d.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / d.len() as f64).sqrt()
}

const COLOURS: [(&str, &str); 3] = [("recording", "#1a1a1a"), ("before", "#c2570c"), ("now", "#1d6fd1")];

fn chart(lines: &[(usize, [f64; BANDS])]) -> String {
    let (w, h) = (520.0, 190.0);
    let x = |i: usize| 34.0 + (w - 44.0) * i as f64 / (BANDS - 1) as f64;
    let y = |db: f64| 8.0 + (h - 30.0) * (8.0 - db.clamp(-52.0, 8.0)) / 60.0;
    let mut s = format!("<svg viewBox='0 0 {w} {h}'>");
    for db in [0, -20, -40] {
        let y = y(db as f64);
        write!(s, "<path d='M34 {y:.1}H{}' stroke='#ddd'/><text x='28' y='{:.1}' text-anchor='end'>{db}</text>", w - 10.0, y + 4.0).unwrap();
    }
    for (i, label) in [(1, "31"), (4, "63"), (7, "125"), (10, "250"), (13, "500"), (16, "1k"), (19, "2k"), (22, "4k"), (25, "8k")] {
        write!(s, "<text x='{:.1}' y='{}' text-anchor='middle'>{label}</text>", x(i), h - 6.0).unwrap();
    }
    for (colour, bands) in lines {
        let d: String = bands.iter().enumerate().map(|(i, db)| format!("{}{:.1} {:.1}", if i == 0 { 'M' } else { 'L' }, x(i), y(*db))).collect();
        write!(s, "<path d='{d}' fill='none' stroke='{}' stroke-width='2'/>", COLOURS[*colour].1).unwrap();
    }
    s + "</svg>"
}

/// A file as a data URI, so that the page is one file.
fn embedded(path: &Path, kind: &str) -> String {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// The spectrogram's window, samples: 5.9 Hz, to part a radial's orders.
const WINDOW: usize = 8192;

/// The longest part of a clip its spectrogram shows, s.
const SHOWN: f64 = 6.0;

fn main() {
    let args = Args::parse();
    let absolute = |p: &PathBuf| match std::env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) if p.is_relative() => PathBuf::from(dir).join(p),
        _ => p.clone(),
    };
    let (out, before, dir) = (absolute(&args.out), args.before.as_ref().map(absolute), args.recordings.as_ref().map(absolute));
    std::fs::create_dir_all(&out).expect("the output directory");
    let read = |p: &PathBuf| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let list: Recordings = args.list.as_ref().map_or_else(Recordings::default, |p| toml::from_str(&read(p)).expect("the list of recordings"));

    let text = read(&args.flight);
    let ac = sim::Aircraft::from_json(&text).unwrap();
    let heard = session::sound::aircraft(&ac, &session::sound::table(&text).unwrap().expect("the aircraft's [sound]"));
    let cases = cases(&ac, &Listeners::new(&ac, &std::fs::read(&args.model).expect("the model")), &list, args.seconds);
    laps::lap("fly");

    if let Some(dir) = &dir {
        std::fs::create_dir_all(dir).expect("the recordings' directory");
        // One case's video may be another's: each once, one at a time.
        let mut seen = std::collections::BTreeSet::new();
        for r in list.recording.iter().filter(|r| seen.insert(&r.video)) {
            recorded(dir, r);
        }
    }
    laps::lap("fetch");

    let sections = laps::parallel::map(&cases, |_, c| {
        let name = format!("{}-{}-{}", args.name, c.power, c.place);
        let recording = list.of(c.power, c.place);
        let mut synth = sound::Synth::new(RATE);
        let per_frame = (RATE * FRAME).round() as usize;
        let mut pa = vec![0.0f32; c.frames.len() * per_frame];
        for (inputs, block) in c.frames.iter().zip(pa.chunks_mut(per_frame)) {
            synth.render(&sound::mixed(&heard, inputs), block);
        }
        if let Some(metres) = recording.and_then(|r| r.distance) {
            pa = sound::spectrum::through_air(&pa, RATE, metres);
        }
        // From the second on, when the voices have settled.
        let settled = (RATE as usize).min(pa.len() / 2);
        let dba = 10.0 * (spectrum(&pa[settled..]).1 / 4e-10).log10();
        if let Some(r) = recording.filter(|r| !r.colour.is_empty()) {
            pa = sound::spectrum::coloured(&pa, RATE, &r.colour);
        }
        let (now, bands) = level(&pa[settled..]);
        let mut clips = vec![(2, now, bands)];
        if let Some(b) = before.as_ref().map(|d| d.join(format!("{name}-now.wav"))).filter(|p| p.exists()) {
            let (x, bands) = level(&read_wav(&b));
            clips.insert(0, (1, x, bands));
        }
        if let (Some(dir), Some(r)) = (&dir, recording) {
            let (x, bands) = level(&recorded(dir, r));
            clips.insert(0, (0, x, bands));
        }
        let last = c.frames.last().unwrap();
        let mut section = format!("<section><h2>{}, {}</h2><p>{dba:.0} dB(A), propeller {:.0} rev/min", c.power, c.place, last.shaft_speed * 60.0 / std::f64::consts::TAU);
        if let Some(r) = recording {
            if r.speed.is_some() {
                section += " as in the recording";
            }
            write!(section, " · <a href='https://www.youtube.com/watch?v={}&t={:.0}s'>source</a>", r.video, r.from).unwrap();
        }
        section += "</p>";
        for (kind, x, _) in &clips {
            let (label, colour) = COLOURS[*kind];
            let (sound, picture) = (out.join(format!("{name}-{label}.wav")), out.join(format!("{name}-{label}.png")));
            wav(&sound, x).expect("the WAV");
            // As pressure, at 90 dB(A).
            let shown: Vec<f32> = x.iter().take((SHOWN * RATE) as usize).map(|v| v * (0.632 / CLIP) as f32).collect();
            spectrogram(&picture, &shown, WINDOW).expect("the spectrogram");
            write!(section, "<label style='color:{colour}'>{label}<audio controls loop preload='none' src='{}'></audio></label><img alt='{label}: spectrogram' src='{}' style='width:{:.0}%'>", embedded(&sound, "audio/wav"), embedded(&picture, "image/png"), 100.0 * shown.len() as f64 / RATE / SHOWN).unwrap();
        }
        let lines: Vec<_> = clips.iter().map(|(k, _, b)| (*k, *b)).collect();
        section += &chart(&lines);
        let differences: Vec<String> = match clips.first() {
            Some((0, _, real)) => clips[1..].iter().map(|(k, _, b)| format!("{} {:.1} dB", COLOURS[*k].0, apart(b, real))).collect(),
            _ => vec![],
        };
        println!("{name:22} {dba:6.1} dB(A)  from the recording: {}", differences.join(", "));
        section + &format!("<p>From the recording: {}</p></section>", differences.join(", "))
    });
    let round: String = cases.iter().filter(|c| c.place == "chase").map(|c| format!("<section><h2>{}, all round</h2><p>dB(A) {ROUND:.0} m from the hub</p>{}</section>", c.power, directivity(&heard, c.frames.last().unwrap()))).collect();
    laps::lap("render");

    let page = format!(
        "<!DOCTYPE html><html lang='en'><meta charset='utf-8'><meta name='viewport' content='width=device-width'><title>{0} sound</title>\
         <style>body{{font:15px system-ui;margin:24px;background:#fff;color:#1a1a1a}}main{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,420px),1fr));gap:28px}}\
         h2{{font-size:17px;margin:0}}p{{margin:4px 0 10px;color:#555}}label{{display:flex;align-items:center;gap:10px;font-weight:600}}audio{{flex:1;height:34px;margin-left:auto;max-width:300px}}img{{display:block;height:150px;margin:4px 0 12px}}svg{{width:100%}}text{{font-size:11px;fill:#666}}</style>\
         <h1>{0} sound</h1><p>All clips play at one level. Spectrograms: 20 Hz to 20 kHz, lines at 100 Hz, 1 kHz and 10 kHz. Curves: third octaves, dB of the A-weighted level.</p><main>{1}{round}</main>\
         <script>addEventListener('play',e=>document.querySelectorAll('audio').forEach(a=>a!==e.target&&a.pause()),true)</script></html>",
        args.name,
        sections.join("\n")
    );
    std::fs::write(out.join("index.html"), page).expect("the page");
    println!("{}", out.join("index.html").display());
}
