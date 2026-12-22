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

use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use app::native::{Options, Sim};
use serde_json::json;

use crate::Cli;

/// Frames a second, of the video and of the flight.
pub const RATE: u32 = 60;

/// Frames drawn before the flight starts, with the flight held: the
/// exposure settles, and the clouds gather.
const BEFORE: u32 = 60;

/// Frames on the GPU at a time, as the flight in a window has them.
const AT_ONCE: usize = 2;

pub type Reel = video::Video<BufWriter<File>>;

pub fn reel(path: &Path, size: (u32, u32)) -> Result<Reel, String> {
    let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    video::Video::new(BufWriter::new(file), size, RATE)
}

/// The address of the flight, with what makes it the same each time: a
/// steady step, a level that nothing changes, and no sound.
fn address(query: &str) -> String {
    let has = |key: &str| query.trim_start_matches('?').split('&').any(|word| word.split('=').next() == Some(key));
    let query = if query.starts_with('?') { query.to_string() } else { format!("?{query}") };
    [("scale", "1".to_string()), ("stepped", RATE.to_string()), ("sound", "off".into())]
        .into_iter()
        .filter(|(key, _)| !has(key))
        .fold(query, |query, (key, value)| format!("{query}&{key}={value}"))
}

/// Waits until all is there that the last frame asked for.
fn load(sim: &mut Sim, timeout: Duration) -> Result<(), String> {
    let began = Instant::now();
    while !sim.film_ready() {
        sim.film_wait();
        if began.elapsed() > timeout {
            return Err(format!("not loaded after {} s: waits for {:?}", timeout.as_secs(), sim.unfinished()));
        }
        std::thread::sleep(Duration::from_micros(200));
    }
    Ok(())
}

/// How long each frame of a lap took, ms.
#[derive(Default)]
struct Lap {
    /// From the frame before to this one: what a pilot would see.
    interval: Vec<f64>,
    /// The simulator's own work on the frame's thread.
    cpu: Vec<f64>,
    gpu: Vec<f64>,
}

fn lap(sim: &mut Sim, query: &str, frames: u32, timeout: Duration) -> Result<Lap, String> {
    sim.film(query, true)?;
    load(sim, timeout)?;
    let (mut lap, mut numbers, mut times) = (Lap::default(), Vec::new(), BTreeMap::new());
    let mut drawing = VecDeque::new();
    let mut last = Instant::now();
    for n in 0..BEFORE + frames {
        let began = Instant::now();
        // The flight starts with the first frame that counts, and the
        // frames before it draw the same picture again.
        let number = if n < BEFORE { sim.film_still() } else { sim.film_frame() };
        let cpu = began.elapsed();
        drawing.push_back(sim.renderer().when_drawn());
        while drawing.len() >= AT_ONCE && !drawing.front().is_some_and(|d| d.load(Ordering::Acquire)) {
            std::thread::sleep(Duration::from_micros(50));
            sim.renderer().poll(false);
        }
        drawing.retain(|d| !d.load(Ordering::Acquire));
        let now = Instant::now();
        if n >= BEFORE {
            lap.interval.push((now - last).as_secs_f64() * 1000.0);
            lap.cpu.push(cpu.as_secs_f64() * 1000.0);
            numbers.push(number);
        }
        last = now;
        times.extend(sim.film_times());
    }
    sim.renderer().poll(true);
    times.extend(sim.film_times());
    lap.gpu = numbers.iter().map(|n| times.get(n).copied().unwrap_or(f64::NAN)).collect();
    Ok(lap)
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
    let laps = (0..cli.laps).map(|_| lap(sim, query, frames, Duration::from_secs(cli.timeout))).collect::<Result<Vec<_>, _>>()?;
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

fn film_video(sim: &mut Sim, path: &Path, query: &str, frames: u32, timeout: Duration) -> Result<(), String> {
    app::native::hold_clock();
    sim.film(query, false)?;
    load(sim, timeout)?;
    let size = sim.renderer().size();
    let mut reel = reel(path, size)?;
    for n in 0..BEFORE + frames {
        app::native::skip_clock(1000.0 / f64::from(RATE));
        // The meter's reading of the last frame is there for this one.
        sim.renderer().poll(true);
        if n < BEFORE {
            sim.film_still();
        } else {
            sim.film_frame();
            let (width, _, bgra) = sim.renderer().read_picture().ok_or("no picture to read")?;
            reel.frame(width, bgra)?;
        }
        load(sim, timeout)?;
    }
    reel.finish().map(drop)
}

/// Flies for `--frame-times` and then for `--video`, from `query`.
pub fn film(cli: &Cli, root: &Path, query: &str) -> Result<(), String> {
    let query = address(query);
    let frames = (cli.seconds * f64::from(RATE)).round().max(1.0) as u32;
    let size = cli.size.unwrap_or((1280, 800));
    let options = Options { target: render::NativeTarget::Offscreen, present: wgpu::PresentMode::Fifo, size, site: crate::open_with(root, cli.tars.as_deref())? };
    let began = Instant::now();
    app::native::load_wide();
    let mut sim = Sim::start(options, &query)?;
    if let Some(path) = &cli.frame_times {
        let times = times(&mut sim, cli, &query, frames)?;
        std::fs::write(path, times.to_string() + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("ezfs: timed after {:.1} s", began.elapsed().as_secs_f64());
    }
    if let Some(path) = &cli.video {
        film_video(&mut sim, path, &query, frames, Duration::from_secs(cli.timeout))?;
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
        assert_eq!(address("lat=1"), "?lat=1&scale=1&stepped=60&sound=off");
    }

    #[test]
    fn a_frame_takes_the_median_of_its_laps() {
        let lap = |gpu: [f64; 2]| Lap { gpu: gpu.to_vec(), ..Lap::default() };
        assert_eq!(medians(&[lap([1.0, 9.0]), lap([3.0, f64::NAN]), lap([2.0, 7.0])], |l| &l.gpu), [2.0, 8.0]);
    }
}
