//! A video of a flight, and how long each of its frames takes: the same
//! flight each time, from an address, with no window.
//!
//! The video has the same pixels each time on one machine: each frame
//! waits until all that the last one asked for is loaded, and until the
//! GPU has nothing left to do. The frames are a sixtieth of a second of
//! the flight apart, however long each took.
//!
//! The times are of the same flight as a pilot has it, where files come
//! when they come, but drawn as fast as the machine can: a machine that
//! waits for a display slows its clocks, and its times then say little.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::time::{Duration, Instant};

use app::native::{Lap, Options, Sim};
use serde_json::json;

use crate::Cli;

/// Frames a second, of the video and of the flight, unless the address has
/// its own (`stepped`).
pub const RATE: u32 = 60;

/// Frames drawn before the flight starts, with the flight held: the
/// exposure settles, and the clouds gather.
const BEFORE: u32 = 60;

pub type Reel = video::Video<BufWriter<File>>;

pub fn reel(path: &Path, size: (u32, u32), rate: u32) -> Result<Reel, String> {
    let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    video::Video::new(BufWriter::new(file), size, rate)
}

/// The address of the flight, with what makes it the same each time: a
/// steady step, a level that nothing changes, and no sound played.
fn address(query: &str) -> String {
    let has = |key: &str| query.trim_start_matches('?').split('&').any(|word| word.split('=').next() == Some(key));
    let query = if query.starts_with('?') { query.to_string() } else { format!("?{query}") };
    [("scale", "1".to_string()), ("stepped", RATE.to_string()), ("sound", "off".into())]
        .into_iter()
        .filter(|(key, _)| !has(key))
        .fold(query, |query, (key, value)| format!("{query}&{key}={value}"))
}

/// How many frames a second of the flight an address has.
fn rate(address: &str) -> u32 {
    address.split(['?', '&']).find_map(|word| word.strip_prefix("stepped=")?.parse().ok()).filter(|&rate| rate > 0).unwrap_or(RATE)
}

fn median(mut values: Vec<f64>) -> f64 {
    values.retain(|v| v.is_finite());
    values.sort_by(f64::total_cmp);
    match values.len() {
        0 => f64::NAN,
        n if n % 2 == 1 => values[n / 2],
        n => (values[n / 2 - 1] + values[n / 2]) / 2.0,
    }
}

/// Of each frame, the median over the laps, to a microsecond.
fn medians(laps: &[Lap], of: fn(&Lap) -> &Vec<f64>) -> Vec<f64> {
    (0..of(&laps[0]).len()).map(|n| (median(laps.iter().map(|lap| of(lap)[n]).collect()) * 1000.0).round() / 1000.0).collect()
}

fn times(sim: &mut Sim, cli: &Cli, query: &str, frames: u32) -> Result<serde_json::Value, String> {
    let laps = (0..cli.laps)
        .map(|_| {
            sim.film(query, true)?;
            sim.film_load(Duration::from_secs(cli.timeout))?;
            Ok(sim.film_lap(BEFORE, frames))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let info = sim.renderer().adapter_info().clone();
    let (width, height) = sim.renderer().size();
    let each: Vec<f64> = laps.iter().map(|lap| (frames as f64 / lap.interval.iter().sum::<f64>() * 1e6).round() / 1000.0).collect();
    Ok(json!({
        "gpu": format!("{} {}", info.name, info.driver_info),
        "size": [width, height],
        "query": query,
        "lap_fps": each,
        "interval_ms": medians(&laps, |lap| &lap.interval),
        "cpu_ms": medians(&laps, |lap| &lap.cpu),
        "gpu_ms": medians(&laps, |lap| &lap.gpu),
    }))
}

/// One channel of samples, 1 at full scale, as a WAV file: a RIFF header of
/// 44 bytes, then 16-bit PCM (IBM and Microsoft, "Multimedia Programming
/// Interface and Data Specifications 1.0", 1991).
fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let bytes = 2 * samples.len() as u32;
    let words = |all: &[u32]| all.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>();
    // PCM and one channel; two bytes a sample, of 16 bits.
    let format = words(&[16, 1 | 1 << 16, rate, 2 * rate, 2 | 16 << 16]);
    let data = samples.iter().flat_map(|x| ((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    [b"RIFF", words(&[36 + bytes]).as_slice(), b"WAVEfmt ", &format, b"data", &words(&[bytes])].concat().into_iter().chain(data).collect()
}

/// `sound`: where that goes, if it is asked for.
fn film_video(sim: &mut Sim, path: &Path, sound: Option<&Path>, query: &str, frames: u32, timeout: Duration) -> Result<(), String> {
    app::native::hold_clock();
    sim.film(query, false)?;
    sim.film_load(timeout)?;
    let size = sim.renderer().size();
    let mut reel = reel(path, size, rate(query))?;
    let mut heard = sound.map(|_| Vec::new());
    for n in 0..BEFORE + frames {
        app::native::skip_clock(1000.0 / f64::from(rate(query)));
        // The meter's reading of the last frame is there for this one.
        sim.renderer().poll(true);
        if n < BEFORE {
            sim.film_still();
        } else {
            sim.film_frame();
            let (width, _, bgra) = sim.renderer().read_picture().ok_or("no picture to read")?;
            reel.frame(width, bgra)?;
        }
        if let Some(heard) = &mut heard {
            let now = sim.film_sound(1.0 / f64::from(rate(query)));
            heard.extend(now.into_iter().filter(|_| n >= BEFORE));
        }
        sim.film_load(timeout)?;
    }
    if let (Some(path), Some(heard)) = (sound, heard) {
        std::fs::write(path, wav(&heard, app::native::FILM_RATE)).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    reel.finish().map(drop)
}

/// Flies for `--frame-times` and then for `--video`, from `query`.
pub fn film(cli: &Cli, root: &Path, query: &str) -> Result<(), String> {
    let query = address(query);
    let frames = (cli.seconds * f64::from(rate(&query))).round().max(1.0) as u32;
    let size = cli.size.unwrap_or((1280, 800));
    let options = Options { target: render::NativeTarget::Offscreen, present: wgpu::PresentMode::Fifo, size, live: false, site: crate::open_with(root, cli.tars.as_deref())? };
    let began = Instant::now();
    app::native::load_wide();
    let mut sim = Sim::start(options, &query)?;
    if let Some(path) = &cli.frame_times {
        let times = times(&mut sim, cli, &query, frames)?;
        std::fs::write(path, times.to_string() + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("ezfs: timed after {:.1} s", began.elapsed().as_secs_f64());
    }
    if let Some(path) = &cli.video {
        film_video(&mut sim, path, cli.sound.as_deref(), &query, frames, Duration::from_secs(cli.timeout))?;
        eprintln!("ezfs: filmed after {:.1} s", began.elapsed().as_secs_f64());
    }
    match app::native::failures() {
        failures if failures.is_empty() => Ok(()),
        failures => Err(format!("could not read {} files: {}", failures.len(), failures.join("; "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flight_that_repeats_has_a_step_and_a_level() {
        assert_eq!(address("?lat=1&scale=0.75"), "?lat=1&scale=0.75&stepped=60&sound=off");
        assert_eq!([rate("?lat=1&stepped=20&sound=off"), rate("?stepped&lat=1")], [20, 60]);
        assert_eq!(address("lat=1"), "?lat=1&scale=1&stepped=60&sound=off");
    }

    #[test]
    fn a_frame_takes_the_median_of_its_laps() {
        let lap = |gpu: [f64; 2]| Lap { gpu: gpu.to_vec(), ..Lap::default() };
        assert_eq!(medians(&[lap([1.0, 9.0]), lap([3.0, f64::NAN]), lap([2.0, 7.0])], |l| &l.gpu), [2.0, 8.0]);
    }
}
