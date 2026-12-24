//! An aircraft at idle and at full power, heard from the chase camera and
//! from the cockpit, beside recordings of the real one and beside itself
//! before a change: the data of `page`, which draws and plays them, and that
//! page. sound/README.md says how to run it.
//!
//! The clips and the spectra are all brought to one A-weighted level: a
//! camera's recording has none of its own.

use base64::Engine;
use cases::{Audio, ROUND, Recording, Recordings, cases, heard};
use clap::Parser;
use flights::{Listeners, RATE, spectrogram, wav};
use page::{BANDS, Band, Clip, Look, Recorded, Round, Sound, centre};
use sound::spectrum::{a_weight, level_a};
use std::path::{Path, PathBuf};

mod cases;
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
    /// Where to write <name>.sound.json, the clips as WAV files, and
    /// index.html.
    #[arg(long, required_unless_present = "data")]
    out: Option<PathBuf>,
    /// Where to write <name>.sound.json alone, a file.
    #[arg(long)]
    data: Option<PathBuf>,
    /// Without recordings the page has the synthesizer alone.
    #[command(flatten)]
    audio: Audio,
    /// An earlier run's --out.
    #[arg(long, requires = "out")]
    before: Option<PathBuf>,
    /// Seconds of each flight.
    #[arg(long, default_value_t = 7.0)]
    seconds: f64,
}

/// The A-weighted level the clips are brought to, of full scale.
const CLIP: f64 = 0.08;

/// Where a recording and the synthesizer beside it end, Hz: past it a
/// camera's and a video's own sound is most of it. And their samples a second.
const END: f64 = 10_000.0;
const THIN: usize = 2;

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

/// What brings a sound to `CLIP`, and its picture.
fn level(x: &[f32]) -> (f64, Look) {
    let (bands, weighted) = spectrum(x);
    let gain = CLIP / weighted.sqrt().max(1e-12);
    // As pressure, at 90 dB(A).
    let shown: Vec<f32> = x.iter().take((SHOWN * RATE) as usize).map(|v| v * (gain * 0.632 / CLIP) as f32).collect();
    let mut png = Vec::new();
    spectrogram(&mut png, &shown, WINDOW, 1024, 300).expect("the spectrogram");
    let look = Look {
        spectrogram: base64::engine::general_purpose::STANDARD.encode(png),
        seconds: shown.len() as f64 / RATE,
        // To a hundredth: more would only make the file longer.
        bands: bands.iter().map(|p| (1000.0 * (p / weighted).max(1e-9).log10()).round() / 100.0).collect(),
    };
    (gain, look)
}

fn amplified(x: &[f32], gain: f64) -> Vec<f32> {
    x.iter().take((SHOWN * RATE) as usize).map(|v| sound::synth::limit(*v as f64 * gain) as f32).collect()
}

/// A sound to `END`, at `CLIP`.
fn ended(x: &[f32]) -> Clip {
    let x = sound::spectrum::between(x, RATE, 0.0, END);
    let gain = CLIP / spectrum(&x).1.sqrt().max(1e-12);
    Clip::new(RATE as u32 / THIN as u32, &amplified(&x, gain).into_iter().step_by(THIN).collect::<Vec<_>>())
}

/// At how many angles the directivity is worked out.
const ANGLES: usize = 72;

/// The level all round the aircraft at the hub's height, by source.
fn round(ac: &sound::Aircraft, s: &sound::Inputs) -> Round {
    let levels = |keep: fn(&mut sound::Voices)| {
        let level = |k: usize| {
            let (sin, cos) = (k as f64 / ANGLES as f64 * std::f64::consts::TAU).sin_cos();
            let mut v = sound::mixed(ac, &sound::Inputs { listener: [ROUND * cos, ROUND * sin, 0.0], inside: false, ..*s });
            keep(&mut v);
            // A source that an aircraft does not have, as the propeller of a
            // jet, is at 0 dB: JSON has no infinity.
            (100.0 * level_a(&v).max(0.0)).round() / 100.0
        };
        (0..ANGLES).map(level).collect::<Vec<f64>>()
    };
    Round {
        metres: ROUND,
        all: levels(|_| ()),
        propeller: levels(|v| {
            v.exhaust = Default::default();
            (v.whines, v.rings, v.shaft) = Default::default();
            for i in [sound::model::WING, sound::model::CORE, sound::model::JET, sound::model::SHOCK] {
                v.bands[i].rms = 0.0;
            }
        }),
        engine: levels(|v| {
            v.harmonics = Default::default();
            for i in [sound::model::WING, sound::model::VORTEX] {
                v.bands[i].rms = 0.0;
            }
        }),
    }
}

/// How far apart two spectra are over 50 Hz to 5 kHz: the root mean
/// square of the bands' differences, dB, their mean taken out.
fn apart(a: &[f64], b: &[f64]) -> f64 {
    let d: Vec<f64> = (0..BANDS).filter(|i| (45.0..5500.0).contains(&centre(*i))).map(|i| a[i].max(-50.0) - b[i].max(-50.0)).collect();
    let mean = d.iter().sum::<f64>() / d.len() as f64;
    (d.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / d.len() as f64).sqrt()
}

/// The part of a clip that has a band.
fn during(x: &[f32], b: &cases::Stands) -> Vec<f32> {
    let at = |t: f64| ((t * RATE) as usize).min(x.len());
    b.during.map_or(x.to_vec(), |[from, to]| x[at(from)..at(to)].to_vec())
}

/// A recording's bands: how far each stands out in it and in the synthesizer.
fn bands(r: &Recording, real: &[f32], there: &[f32]) -> Vec<Band> {
    let out = |x: &[f32], b: &cases::Stands| (10.0 * sound::spectrum::prominence(&during(x, b), RATE, b.at, b.width)).round() / 10.0;
    r.bands.iter().map(|b| Band { at: b.at, width: b.width, cause: b.cause.clone(), recording: out(real, b), change: out(there, b) }).collect()
}

/// The spectrogram's window, samples: 5.9 Hz, to part a radial's orders.
const WINDOW: usize = 8192;

/// The longest part of a clip that is kept, s.
const SHOWN: f64 = 6.0;

fn main() {
    let args = Args::parse();
    let absolute = |p: &PathBuf| match std::env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) if p.is_relative() => PathBuf::from(dir).join(p),
        _ => p.clone(),
    };
    let [out, data, before] = [&args.out, &args.data, &args.before].map(|p| p.as_ref().map(absolute));
    let read = |p: &Path| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let list: Recordings = args.list.as_ref().map_or_else(Recordings::default, |p| toml::from_str(&read(p)).expect("the list of recordings"));

    let text = read(&args.flight);
    let ac = sim::Aircraft::from_json(&text).unwrap();
    let Some(table) = session::sound::table(&text).unwrap() else {
        // The aircraft is silent: a pull request compares no cases.
        let data = data.expect("a [sound] table, to hear the aircraft");
        std::fs::write(data, serde_json::to_string(&Sound { cases: vec![] }).unwrap()).expect("the data");
        return;
    };
    let sound = session::sound::aircraft(&ac, &table);
    let cases = cases(&ac, &Listeners::new(&ac, &std::fs::read(&args.model).expect("the model")), &list, args.seconds);
    laps::lap("fly");

    let made = laps::parallel::map(&cases, |_, c| {
        let pa = heard(&sound, c);
        let last = c.frames.last().unwrap();
        let (gain, look) = level(&pa);
        let beside = list.of(c.power, c.place).filter(|_| args.audio.given()).map(|r| {
            // Heard as the camera was: from its side, through as much air,
            // and in its place.
            let mut there = r.angle.map_or_else(|| pa.clone(), |degrees| heard(&sound, &c.from_angle(degrees)));
            if let Some(metres) = r.distance {
                there = sound::spectrum::through_air(&there, RATE, metres);
            }
            if !r.colour.is_empty() {
                there = sound::spectrum::coloured(&there, RATE, &r.colour);
            }
            if let Some(low) = r.low_cut {
                there = sound::spectrum::above(&there, RATE, low);
            }
            if let Some(g) = &r.ground {
                there = g.heard().heard(&there, RATE);
            }
            let real = args.audio.of(r);
            // As long as each other, to look at.
            let (look, there_look) = (level(&real).1, level(&there[..there.len().min(real.len())]).1);
            println!("{} {} {}: {:.1} dB from the recording", args.name, c.power, c.place, apart(&there_look.bands, &look.bands));
            let bands = bands(r, &real, &there);
            for b in &bands {
                println!("  {:.0} Hz: {:.1} dB, {:.1} in the recording", b.at, b.change, b.recording);
            }
            Recorded { source: format!("https://www.youtube.com/watch?v={}&t={:.0}s", r.video, r.from), recording: ended(&real), synthesizer: ended(&there), look, there: Some(there_look), bands }
        });
        page::Case {
            power: c.power.into(),
            place: c.place.into(),
            rpm: last.shaft_speed * 60.0 / std::f64::consts::TAU,
            dba: 10.0 * (spectrum(&pa).1 / 4e-10).log10(),
            clip: Clip::new(RATE as u32, &amplified(&pa, gain)),
            look,
            recorded: beside,
            round: (c.place == "chase").then(|| round(&sound, last)),
        }
    });
    let now = Sound { cases: made };
    let json = serde_json::to_string(&now).unwrap();
    laps::lap("render");

    if let Some(path) = data {
        std::fs::write(path, &json).expect("the data");
    }
    let Some(out) = out else { return };
    let name = format!("{}{}", args.name, page::SUFFIX);
    std::fs::create_dir_all(&out).expect("the output directory");
    let before: Option<Sound> = before.map(|d| {
        let mut s: Sound = serde_json::from_str(&read(&d.join(&name))).expect("the earlier run's data");
        for c in &mut s.cases {
            // Measured now if the earlier run did not.
            if let (Some(r), Some(o)) = (list.of(&c.power, &c.place), c.recorded.as_mut().filter(|o| o.bands.is_empty())) {
                let x: Vec<f32> = c.clip.bytes().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32).collect();
                o.bands = bands(r, &x, &x);
            }
        }
        s
    });
    std::fs::write(out.join(&name), &json).expect("the data");
    for (c, made) in cases.iter().zip(&now.cases) {
        let file = |what: &str| out.join(format!("{}-{}-{}-{what}.wav", args.name, c.power, c.place));
        wav(&file("now"), RATE as u32, &made.clip.bytes()).expect("the WAV");
        if let Some(r) = &made.recorded {
            wav(&file("beside"), r.synthesizer.rate, &r.synthesizer.bytes()).expect("the WAV");
            wav(&file("recording"), r.recording.rate, &r.recording.bytes()).expect("the WAV");
        }
    }
    let html = format!(
        "<!DOCTYPE html><html lang='en'><meta charset='utf-8'><meta name='viewport' content='width=device-width'><title>{0} sound</title><style>:root{{color-scheme:light dark;font:14px/1.4 system-ui}}body{{margin:1.5rem}}{1}</style><script>{2}</script><h1>{0} sound</h1>{3}</html>",
        args.name,
        page::STYLE,
        page::SCRIPT,
        page::html(before.as_ref(), &now)
    );
    std::fs::write(out.join("index.html"), html).expect("the page");
    println!("{}", out.join("index.html").display());
}
