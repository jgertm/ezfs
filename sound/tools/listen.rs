//! The PC-21 flown through a scripted sequence (start and idle, a run-up
//! to take-off power, a climb, a cruise, a descent at idle) and heard
//! from its cockpit and from the chase camera, as the page hears it:
//! a WAV file of each, and its spectrogram as a PNG beside it.
//!
//! `bazelisk run //sound:listen -- --out <dir>`. The spectrograms run
//! left to right over the segment's time, a column every 512 samples
//! (10.7 ms), and up from 20 Hz to 20 kHz on a logarithmic scale, with
//! lines at 100 Hz, 1 kHz and 10 kHz; brightness is the level from
//! 0 dB (black) to 110 dB (white) re 20 uPa per 23 Hz bin.

use clap::Parser;
use flights::{FRAME, Listeners, RATE, spectrogram, wav};
use sound::spectrum::a_weight;
use sim::{Aircraft, Controls, DT, Earth, State, step};
use std::path::PathBuf;

mod flights;

#[derive(Parser)]
struct Args {
    /// Where to write the files.
    #[arg(long)]
    out: PathBuf,
    /// Seconds of each segment.
    #[arg(long, default_value_t = 15.0)]
    seconds: f64,
}

/// A segment of flight: where it starts, and the controls at a time.
struct Segment {
    name: &'static str,
    start: State,
    controls: Box<dyn Fn(f64) -> Controls>,
}

/// The inputs once a frame, for both listeners, over the segment.
fn fly(ac: &Aircraft, earth: &Earth, listeners: &Listeners, seg: &Segment, seconds: f64) -> (Vec<sound::Inputs>, Vec<sound::Inputs>, State) {
    let (mut cockpit, mut chase) = (Vec::new(), Vec::new());
    let mut s = seg.start;
    let mut t = 0.0;
    let mut next_frame = 0.0;
    while t < seconds {
        if t >= next_frame {
            let tel = sim::telemetry(ac, earth, &s);
            cockpit.push(session::sound::inputs(ac, earth, &s, listeners.cockpit(&s), true));
            chase.push(session::sound::inputs(ac, earth, &s, listeners.chase(&s, tel.heading), false));
            next_frame += FRAME;
        }
        s = step(ac, earth, &s, &(seg.controls)(t), DT);
        t += DT;
    }
    (cockpit, chase, s)
}

/// Sound as the page makes it: the synthesiser given each frame's
/// inputs, the volume at 1 with the aircraft's own gain, the output limited.
fn render(ac: &sound::Aircraft, frames: &[sound::Inputs], gain: f64) -> Vec<f32> {
    let mut synth = sound::Synth::new(RATE);
    let mut volume = sound::Volume::new(RATE);
    let per_frame = (RATE * FRAME).round() as usize;
    let mut out = vec![0.0f32; frames.len() * per_frame];
    for (inputs, block) in frames.iter().zip(out.chunks_mut(per_frame)) {
        let v = sound::mixed(ac, inputs);
        synth.render(&v, block);
        volume.apply(block, gain);
    }
    out
}

fn main() {
    let args = Args::parse();
    let out = match std::env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) if args.out.is_relative() => PathBuf::from(dir).join(&args.out),
        _ => args.out.clone(),
    };
    std::fs::create_dir_all(&out).expect("the output directory");
    let path = std::env::var("PC21").expect("PC21");
    let text = std::fs::read_to_string(&path).unwrap();
    let ac = sim::Aircraft::from_json(&text).unwrap();
    let table = session::sound::table(&text).unwrap().expect("the PC-21's [sound]");
    let heard = session::sound::aircraft(&ac, &table);
    let glb = std::fs::read(std::env::var("PC21_MODEL").expect("PC21_MODEL: the PC-21's .glb")).unwrap();
    let listeners = Listeners::new(&ac, &glb);
    laps::lap("load");

    let day = flightlab::Day::STANDARD;
    let seconds = args.seconds;
    let segments = day.earth(|earth| {
        let site = flightlab::site();
        let parked = State { engine_speed: 0.0, core: 0.0, ..State::parked(&ac, earth, site.lat, site.lon, 0.0) };
        let idle = Controls { throttle: 0.0, brake: 1.0, ..Controls::default() };
        let trimmed = |p: flightlab::trim::Problem| {
            let t = flightlab::trim::trim(&ac, earth, &p);
            assert!(t.converged, "{p:?} did not trim");
            (t.state, t.controls)
        };
        let (climb, climb_c) = trimmed(flightlab::trim::Problem::at_throttle(600.0, 85.0, 1.0));
        let (cruise, cruise_c) = trimmed(flightlab::trim::Problem::level(3000.0, 120.0));
        let (descent, descent_c) = trimmed(flightlab::trim::Problem::at_throttle(3000.0, 120.0, 0.0));
        let mut segments = vec![Segment { name: "1-start-and-idle", start: parked, controls: Box::new(move |_| idle) }];
        // The run-up starts where the idle ends.
        let (_, _, idled) = fly(&ac, earth, &listeners, &segments[0], seconds);
        segments.push(Segment {
            name: "2-run-up",
            start: idled,
            controls: Box::new(move |t| Controls { throttle: ((t - 2.0) / 4.0).clamp(0.0, 1.0), ..idle }),
        });
        segments.push(Segment { name: "3-climb", start: climb, controls: Box::new(move |_| climb_c) });
        segments.push(Segment { name: "4-cruise", start: cruise, controls: Box::new(move |_| cruise_c) });
        segments.push(Segment { name: "5-descent-at-idle", start: descent, controls: Box::new(move |_| descent_c) });
        segments
            .iter()
            .map(|seg| {
                let (cockpit, chase, _) = fly(&ac, earth, &listeners, seg, seconds);
                (seg.name, cockpit, chase)
            })
            .collect::<Vec<_>>()
    });
    laps::lap("fly");

    let [outside, inside] = table.gains();
    let jobs: Vec<(String, Vec<sound::Inputs>, f64)> = segments
        .into_iter()
        .flat_map(|(name, cockpit, chase)| [(format!("{name}-cockpit"), cockpit, inside), (format!("{name}-chase"), chase, outside)])
        .collect();
    let timings = laps::parallel::map(&jobs, |_, (name, frames, gain)| {
        // In Pa for the spectrogram, and as output for the WAV.
        let started = std::time::Instant::now();
        let mut synth = sound::Synth::new(RATE);
        let per_frame = (RATE * FRAME).round() as usize;
        let mut pa = vec![0.0f32; frames.len() * per_frame];
        for (inputs, block) in frames.iter().zip(pa.chunks_mut(per_frame)) {
            synth.render(&sound::mixed(&heard, inputs), block);
        }
        let took = started.elapsed().as_secs_f64();
        let half = frames.len() / 2;
        let bpf = frames[half..].iter().map(|i| sound::voices(&heard, i).blade_passing).sum::<f64>() / (frames.len() - half) as f64;
        let output = render(&heard, frames, *gain);
        // Each voice's level at the segment's last frame, dB re 20 uPa.
        let last = sound::mixed(&heard, frames.last().unwrap());
        let db = |pa: f64| 20.0 * (pa.max(1e-12) / 20e-6).log10();
        let tones = (last.harmonics.iter().map(|t| t.amplitude().powi(2) / 2.0).sum::<f64>()).sqrt();
        let voices = format!(
            "tones {:.1}, vortex {:.1} ({:.0}-{:.0} Hz), wing {:.1} ({:.0}-{:.0} Hz), wall {:.1}, core {:.1} ({:.0}-{:.0} Hz), jet {:.1} ({:.0}-{:.0} Hz), whine {:.1}",
            db(tones),
            db(last.bands[sound::model::VORTEX].rms), last.bands[sound::model::VORTEX].low, last.bands[sound::model::VORTEX].high,
            db(last.bands[sound::model::WING].rms), last.bands[sound::model::WING].low, last.bands[sound::model::WING].high,
            db(last.bands[sound::model::WALL].rms),
            db(last.bands[sound::model::CORE].rms), last.bands[sound::model::CORE].low, last.bands[sound::model::CORE].high,
            db(last.bands[sound::model::JET].rms), last.bands[sound::model::JET].low, last.bands[sound::model::JET].high,
            db(last.whines[0].level / 2f64.sqrt()),
        );
        let (wav_path, png_path) = (out.join(format!("{name}.wav")), out.join(format!("{name}.png")));
        wav(&wav_path, RATE as u32, &output.iter().flat_map(|x| ((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()).collect::<Vec<u8>>()).expect("the WAV");
        spectrogram(std::fs::File::create(&png_path).expect("the spectrogram's file"), &pa, 2048, 512, 600).expect("the spectrogram");
        // The level from 20 Hz up, as the output has it.
        let rms = {
            let mut hp = pa.clone();
            let mut v = sound::Volume::new(RATE);
            v.apply(&mut hp, sound::synth::FULL_SCALE * 1e-3); // far below the limiter
            (hp.iter().map(|x| (*x as f64 * 1e3).powi(2)).sum::<f64>() / hp.len() as f64).sqrt()
        };
        let (a_level, tone) = analyse(&pa[pa.len() / 2..], bpf);
        let tone = match tone {
            Some(t) => format!("{t:+.1} dB over the rest of its third octave"),
            None => "with no broadband in its third octave".to_string(),
        };
        println!(
            "{} {}  {:.1} dB, {a_level:.1} dB(A), blade passing {bpf:.0} Hz {tone}\n    {voices}",
            wav_path.display(),
            png_path.display(),
            20.0 * (rms / 20e-6).log10()
        );
        (took, pa.len() as f64 / RATE)
    });
    laps::lap("render");
    let (took, audio): (f64, f64) = timings.iter().fold((0.0, 0.0), |(a, b), (t, s)| (a + t, b + s));
    println!("synthesis: {:.2} ms a second of audio, the model once a frame included", 1000.0 * took / audio);
}

/// The A-weighted level of pressure samples (Pa), dB(A) re 20 uPa, and
/// how far the blade-passing tone stands over the broadband of its
/// third-octave band (the band's power less the tone's, against the
/// tone's), dB: averaged over frames of 8192 samples.
fn analyse(pa: &[f32], bpf: f64) -> (f64, Option<f64>) {
    const N: usize = 8192;
    let frames = pa.len() / N;
    let mut power = vec![0.0f64; N / 2 + 1];
    for k in 0..frames {
        for (sum, p) in power.iter_mut().zip(sound::spectrum::power(&pa[k * N..(k + 1) * N])) {
            *sum += p / frames as f64;
        }
    }
    let bin = |f: f64| f * N as f64 / RATE;
    let weighted: f64 = power.iter().enumerate().skip(1).map(|(k, p)| p * 10f64.powf(a_weight(k as f64 * RATE / N as f64) / 10.0)).sum();
    let centre = bin(bpf).round() as usize;
    let tone: f64 = power[centre - 3..=centre + 3].iter().sum();
    let (low, high) = (bin(bpf * 2f64.powf(-1.0 / 6.0)).floor() as usize, bin(bpf * 2f64.powf(1.0 / 6.0)).ceil() as usize);
    let band: f64 = power[low..=high].iter().sum();
    let broadband = (band - tone) * (high - low + 1) as f64 / (high - low + 1 - 7) as f64;
    // Below -60 dB re 20 uPa in the band there is no broadband to speak of.
    let ratio = (broadband > 4e-16).then(|| 10.0 * (tone / broadband).log10());
    (10.0 * (weighted / 4e-10).log10(), ratio)
}
