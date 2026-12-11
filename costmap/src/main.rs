//! The cost map: what a frame costs over the whole built region
//! (README.md). `sample` writes the data file, `fit` makes the Deck's
//! cost model from timed Deck flights, `render` draws the maps, and
//! `diff` compares two data files.

mod map;
mod model;
mod places;
mod region;
mod sample;

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use clap::{Parser, Subcommand};

use region::{Bounds, Cell};
use sample::{Level, Sample, View};

#[derive(Parser)]
#[command(about = "What a frame costs over the built region: sample it, fit the Deck's cost model, draw the maps, compare two samplings")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Sample the region on a grid and write the data file
    Sample(SampleArgs),
    /// Fit the Deck's cost model to timed Deck flights (deck/flights)
    Fit(model::FitArgs),
    /// Draw the maps of a data file
    Render(map::RenderArgs),
    /// Draw the change between two data files
    Diff(map::DiffArgs),
}

#[derive(clap::Args)]
struct SampleArgs {
    /// The data file to write: JSON Lines, a line a sample (README.md)
    #[arg(long)]
    out: PathBuf,
    /// The box to sample, degrees: south,west,north,east; by default the
    /// box of the site's building tiles
    #[arg(long, value_parser = Bounds::parse)]
    bounds: Option<Bounds>,
    /// The side of a cell of the grid, m
    #[arg(long, default_value_t = 12000.0)]
    spacing: f64,
    /// Heights above the ground, m, separated by commas
    #[arg(long, value_delimiter = ',', default_values_t = [150.0, 229.0, 1500.0, 6000.0])]
    heights: Vec<f64>,
    /// Headings sampled at each place, evenly spaced from north; a cell
    /// shows the worst
    #[arg(long, default_value_t = 4)]
    headings: usize,
    /// The camera's pitch, degrees
    #[arg(long, default_value_t = -3.0)]
    pitch: f64,
    /// The date, YYYY-MM-DD: 2026-06-15 is a new moon, so the night is dark
    #[arg(long, default_value = "2026-06-15")]
    date: String,
    /// Local mean solar times, hours, separated by commas: 12 is noon, 0 midnight
    #[arg(long, value_delimiter = ',', default_values_t = [12.0, 0.0])]
    solar: Vec<f64>,
    /// The picture, WIDTHxHEIGHT: the Steam Deck's by default
    #[arg(long, default_value = "1280x800", value_parser = parse_size)]
    size: (u32, u32),
    /// Fidelity levels sampled, scale:detail:reach, separated by commas
    #[arg(long, value_delimiter = ',', value_parser = Level::parse, default_value = "1:1:1,1:0.7:1,1:0.5:1")]
    levels: Vec<Level>,
    /// A second, finer pass: the data file of a first pass, whose hottest cells are divided
    #[arg(long)]
    refine: Option<PathBuf>,
    /// With --refine: how many of the hottest cells, by the most triangles of a heading
    #[arg(long, default_value_t = 12)]
    top: usize,
    /// With --refine: each hot cell is divided into this many by this many
    #[arg(long, default_value_t = 3)]
    divide: usize,
    /// Points across a cell at which the ground is kept for the map's background
    #[arg(long, default_value_t = 12)]
    ground: usize,
    /// Sample only the first N cells: for a quick test
    #[arg(long)]
    limit: Option<usize>,
    /// The memory one simulator holds, MiB: the threads are as many as
    /// the machine's free memory holds, and at most its cores
    #[arg(long, default_value_t = 1500)]
    sim_mib: u64,
}

fn parse_size(text: &str) -> Result<(u32, u32), String> {
    let (w, h) = text.split_once('x').ok_or("WIDTHxHEIGHT, as 1280x800")?;
    Ok((w.parse().map_err(|_| "a width in pixels")?, h.parse().map_err(|_| "a height in pixels")?))
}

/// A path the user gave, relative to where `bazel run` was started.
pub fn given(path: &Path) -> PathBuf {
    match std::env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) if path.is_relative() => PathBuf::from(dir).join(path),
        _ => path.to_path_buf(),
    }
}

/// The samples of a data file.
pub fn read(path: &Path) -> Result<Vec<Sample>, String> {
    let file = std::fs::File::open(given(path)).map_err(|e| format!("{}: {e}", path.display()))?;
    std::io::BufReader::new(file)
        .lines()
        .enumerate()
        .filter(|(_, line)| line.as_ref().map_or(true, |l| !l.trim().is_empty()))
        .map(|(n, line)| serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| format!("{}:{}: {e}", path.display(), n + 1)))
        .collect()
}

/// The free memory of the machine, MiB.
fn available_mib() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|l| l.starts_with("MemAvailable:"))?;
    Some(line.split_whitespace().nth(1)?.parse::<u64>().ok()? / 1024)
}

/// The site's index of tars: where `headless` reads the site from.
const TARS: &str = "web/terrain_tars.index";

fn sample(args: SampleArgs) -> Result<(), String> {
    // As many simulators as the free memory holds, with a quarter kept back.
    if std::env::var_os(laps::parallel::VARIABLE).is_none() {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let fits = available_mib().map_or(cores, |mib| ((mib * 3 / 4) / args.sim_mib.max(1)) as usize);
        let threads = cores.min(fits).max(1);
        eprintln!("costmap: {threads} threads ({cores} cores, {} MiB free)", available_mib().unwrap_or(0));
        // SAFETY: no other thread runs yet.
        unsafe { std::env::set_var(laps::parallel::VARIABLE, threads.to_string()) };
    }
    let index = std::fs::read_to_string(TARS).map_err(|e| format!("{TARS}: {e}"))?;
    let bounds = match args.bounds {
        Some(b) => b,
        None => region::built(&index).ok_or("the site's index names no building tiles: give --bounds")?,
    };
    let (cells, pass): (Vec<Cell>, &str) = match &args.refine {
        None => (region::grid(bounds, args.spacing), "coarse"),
        Some(first) => {
            let samples = read(first)?;
            let mut hot: Vec<(f64, Cell)> = Vec::new();
            for s in samples.iter().filter(|s| s.pass == "coarse") {
                let worst = s.worst("triangles").map_or(0.0, |(v, _)| v);
                match hot.iter_mut().find(|(_, c)| c.cell == s.cell.cell) {
                    Some(entry) => entry.0 = entry.0.max(worst),
                    None => hot.push((worst, s.cell)),
                }
            }
            hot.sort_by(|a, b| b.0.total_cmp(&a.0));
            (hot.iter().take(args.top).flat_map(|(_, c)| region::divide(c, args.divide)).collect(), "fine")
        }
    };
    let cells: Vec<Cell> = cells.into_iter().take(args.limit.unwrap_or(usize::MAX)).collect();
    laps::lap("costmap: the grid");
    eprintln!(
        "costmap: {} cells of {} m over {:.3},{:.3} to {:.3},{:.3}; {} heights, {} headings, {} times, {} levels",
        cells.len(),
        args.spacing,
        bounds.south,
        bounds.west,
        bounds.north,
        bounds.east,
        args.heights.len(),
        args.headings,
        args.solar.len(),
        args.levels.len()
    );
    // A job is a cell at one height, time and level; its headings are
    // drawn one after another in the thread's simulator, whose tiles
    // they share. The cells go round the threads so that neighbours,
    // which share tiles, tend to fall in one thread's turn.
    let mut jobs = Vec::new();
    for cell in &cells {
        for &agl in &args.heights {
            for &solar in &args.solar {
                for &level in &args.levels {
                    jobs.push((*cell, agl, solar, level));
                }
            }
        }
    }
    let out = given(&args.out);
    let file = std::fs::File::create(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let writer = Mutex::new(std::io::BufWriter::new(file));
    let done = AtomicUsize::new(0);
    let began = std::time::Instant::now();
    let failures = Mutex::new(Vec::new());
    laps::parallel::map_singly(&jobs, |_, &(cell, agl, solar, level)| {
        let result = (|| -> Result<Sample, String> {
            let (date, utc) = region::utc(&args.date, solar, cell.lon)?;
            let mut views = Vec::with_capacity(args.headings);
            for k in 0..args.headings {
                let heading = 360.0 * k as f64 / args.headings as f64;
                let view = View { lat: cell.lat, lon: cell.lon, agl, heading, pitch: args.pitch, date: date.clone(), utc: utc.clone(), level };
                views.push(sample::cost(&view, args.size)?);
            }
            // The ground once a cell: at the lowest height, the first time and level.
            let first = agl == args.heights[0] && solar == args.solar[0] && level == args.levels[0];
            let ground = if first { sample::ground(&cell, args.ground) } else { None };
            let time = if solar == 12.0 {
                "noon".to_string()
            } else if solar == 0.0 {
                "night".to_string()
            } else {
                format!("{solar}h")
            };
            Ok(Sample { cell, agl, time, date, utc, level, pass: pass.into(), views, ground })
        })();
        match result {
            Ok(s) => {
                let line = serde_json::to_string(&s).expect("a sample is JSON");
                let mut w = writer.lock().expect("no writer panics");
                let _ = writeln!(w, "{line}");
            }
            Err(e) => failures.lock().expect("no failure panics").push(format!("{:.4},{:.4} at {agl} m: {e}", cell.lat, cell.lon)),
        }
        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
        if n % 50 == 0 || n == jobs.len() {
            let t = began.elapsed().as_secs_f64();
            eprintln!("costmap: {n} of {} samples in {t:.0} s, {:.0} s to go", jobs.len(), t / n as f64 * (jobs.len() - n) as f64);
        }
    });
    writer.into_inner().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())?;
    laps::lap("costmap: sampled");
    let failures = failures.into_inner().map_err(|e| e.to_string())?;
    for f in &failures {
        eprintln!("costmap: failed: {f}");
    }
    eprintln!("costmap: {} samples in {:.0} s to {}", jobs.len() - failures.len(), began.elapsed().as_secs_f64(), out.display());
    if failures.is_empty() { Ok(()) } else { Err(format!("{} samples failed", failures.len())) }
}

fn main() -> std::process::ExitCode {
    laps::lap("costmap: start");
    let result = match Cli::parse().command {
        Command::Sample(args) => sample(args),
        Command::Fit(args) => model::fit(args),
        Command::Render(args) => map::render(args),
        Command::Diff(args) => map::diff(args),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("costmap: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

/// Now, UTC, as ISO 8601 to the second.
pub fn now() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (y, m, d) = region::civil(s.div_euclid(86_400));
    let t = s.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", t / 3600, t / 60 % 60, t % 60)
}
