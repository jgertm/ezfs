//! An aircraft in a low pass as the simulator plays it, from the ground
//! observer and from the chase camera, with the ground's return of its sound
//! and without: a WAV file of each, and its spectrogram as a PNG beside it.
//! sound/README.md says how to run it.

use clap::{Parser, ValueEnum};
use flights::{FRAME, Listeners, RATE, spectrogram, wav};
use session::flight::{Camera, Flight, tick};
use std::path::PathBuf;

mod flights;

#[derive(Parser)]
struct Args {
    /// The aircraft's flight model and its glTF model.
    #[arg(long)]
    flight: PathBuf,
    #[arg(long)]
    model: PathBuf,
    /// m/s.
    #[arg(long)]
    speed: f64,
    /// Above the ground, m.
    #[arg(long, default_value_t = 30.0)]
    height: f64,
    /// At full power, faster from there on.
    #[arg(long)]
    full: bool,
    #[arg(long, value_enum, default_value_t = Ground::Grass)]
    ground: Ground,
    /// Where to write the files.
    #[arg(long)]
    out: PathBuf,
}

#[derive(Clone, Copy, ValueEnum)]
enum Ground {
    Grass,
    Paved,
    Water,
}

fn main() {
    let args = Args::parse();
    let absolute = |p: &PathBuf| match std::env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) if p.is_relative() => PathBuf::from(dir).join(p),
        _ => p.clone(),
    };
    let out = absolute(&args.out);
    std::fs::create_dir_all(&out).expect("the output directory");
    let text = std::fs::read_to_string(absolute(&args.flight)).expect("the flight model");
    let ac = sim::Aircraft::from_json(&text).unwrap();
    let table = session::sound::table(&text).unwrap().expect("its [sound]");
    let heard = session::sound::aircraft(&ac, &table);
    let listeners = Listeners::new(&ac, &std::fs::read(absolute(&args.model)).expect("the model"));
    let resistivity = match args.ground {
        Ground::Grass => sound::ground::GRASS,
        Ground::Paved => sound::ground::PAVED,
        Ground::Water => sound::ground::WATER,
    };

    let cameras = flightlab::Day::STANDARD.earth(|earth| {
        let mut trimmed = flightlab::trim::trim(&ac, earth, &flightlab::trim::Problem::level(args.height, args.speed));
        assert!(trimmed.converged, "no level flight at that speed");
        if args.full {
            // The engines as they are after a while at it.
            let full = flightlab::trim::trim(&ac, earth, &flightlab::trim::Problem::at_throttle(args.height, args.speed, 1.0));
            assert!(full.converged, "no steady climb at that speed");
            (trimmed.state.jets, trimmed.state.engine_speed, trimmed.state.core) = (full.state.jets, full.state.engine_speed, full.state.core);
            trimmed.controls.throttle = 1.0;
        }
        let at = sim::geodesy::from_ecef(trimmed.state.pos);
        let start = Flight { state: trimmed.state, controls: trimmed.controls, carried: true, ..Flight::parked(&ac, earth, at.lat, at.lon, 0.0) };
        [("observer", Camera::Observer), ("chase", Camera::Chase)].map(|(name, camera)| {
            let (keys, pads) = (input::Keys::new(), input::Tracking::default());
            let hands = input::Inputs::new(&keys, &pads);
            let mut flight = tick(&ac, earth, &Flight { camera, ..start }, &hands, FRAME);
            let shot = flight.observer.map(|o| o.shot);
            let mut frames = Vec::new();
            // The observer's first shot, or as long.
            while flight.observer.map(|o| o.shot) == shot && frames.len() < 420 {
                let eye = match flight.observer.filter(|_| camera == Camera::Observer) {
                    Some(o) => o.view(earth, flight.state.pos).0,
                    None => listeners.chase(&flight.state, sim::telemetry(&ac, earth, &flight.state).heading),
                };
                frames.push(session::sound::at_camera(&ac, earth, &flight, eye, &|_, _| resistivity));
                flight = tick(&ac, earth, &flight, &hands, FRAME);
            }
            (name, frames)
        })
    });
    let per_frame = (RATE * FRAME).round() as usize;
    for (camera, frames) in cameras {
        for (name, returned) in [("without", false), ("with", true)] {
            let (mut synth, mut volume) = (sound::Synth::new(RATE), sound::Volume::new(RATE));
            let mut pa = vec![0.0f32; frames.len() * per_frame];
            let mut played = pa.clone();
            for (((inputs, gain), pa), played) in frames.iter().zip(pa.chunks_mut(per_frame)).zip(played.chunks_mut(per_frame)) {
                let ground = if returned { inputs.ground } else { Default::default() };
                synth.render(&sound::mixed(&heard, &sound::Inputs { ground, ..*inputs }), pa);
                played.copy_from_slice(pa);
                volume.apply(played, gain * table.gains()[0]);
                // The picture has the shot's gain as well.
                pa.iter_mut().for_each(|x| *x *= (gain * table.gains()[0]) as f32);
            }
            let file = |kind: &str| out.join(format!("{camera}-{name}.{kind}"));
            let most = played.iter().fold(0.0f32, |a, x| a.max(x.abs()));
            wav(&file("wav"), RATE as u32, &played.iter().flat_map(|x| ((x * 32767.0).round() as i16).to_le_bytes()).collect::<Vec<u8>>()).expect("the WAV");
            spectrogram(std::fs::File::create(file("png")).expect("the picture"), &pa, 2048, 256, 480).expect("the picture");
            println!("{} ({:.1} s, peak {most:.2} of full scale)", file("wav").display(), played.len() as f64 / RATE);
        }
    }
}
