//! An aircraft at idle and at full power, heard from the chase camera and
//! from the cockpit, beside recordings of the real one and beside itself
//! before a change: the data of `page`, which draws and plays them, and that
//! page. sound/README.md says how to run it.
//!
//! The clips and the spectra are all brought to one A-weighted level: a
//! camera's recording has none of its own.

use audio::Audio;
use cases::{Recordings, cases, heard};
use clap::Parser;
use flights::{Listeners, RATE, wav};
use looks::{amplified, apart, ended, level, spectrum};
use page::{Clip, Recorded, Round, Sound};
use sound::spectrum::level_a;
use std::path::{Path, PathBuf};

mod audio;
mod cases;
mod flights;
mod looks;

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
    #[arg(long, requires = "recordings")]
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

/// How far from the hub the directivity is worked out, m, and at how many
/// angles.
const ROUND: f64 = 30.0;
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
            (v.whine, v.shaft) = (0.0, 0.0);
            for i in [sound::model::WING, sound::model::CORE, sound::model::JET] {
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
        let beside = list.of(c.power, c.place).map(|r| {
            // Heard as the camera was: through as much air, and in its place.
            let mut there = r.distance.map_or(pa.clone(), |metres| sound::spectrum::through_air(&pa, RATE, metres));
            if !r.colour.is_empty() {
                there = sound::spectrum::coloured(&there, RATE, &r.colour);
            }
            let real = args.audio.of(&r.video, r.from, r.to);
            let look = level(&real).1;
            println!("{} {} {}: {:.1} dB from the recording", args.name, c.power, c.place, apart(&level(&there).1.bands, &look.bands));
            Recorded { source: format!("https://www.youtube.com/watch?v={}&t={:.0}s", r.video, r.from), recording: ended(&real), synthesizer: ended(&there), look }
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
    let before: Option<Sound> = before.map(|d| serde_json::from_str(&read(&d.join(&name))).expect("the earlier run's data"));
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
