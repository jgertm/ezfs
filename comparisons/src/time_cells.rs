//! Times the frames of the simulator over the whole built region: the
//! frame rate of the Steam Deck, place by place (README.md, "The frame
//! rates of the region").
//!
//! A cell is two tiles of the terrain's quadtree, side by side, that have
//! buildings, so it stays where it is when the region grows. From its middle the camera flies
//! straight on to the north, with what it sees loaded: the views of the cells
//! together have all the ground of the region in them. A camera that turned
//! would time how fast the scene comes in, not how fast it is drawn. Each frame is drawn as fast as the machine can: a machine that
//! waits for a display slows its clocks, and its times then say little.
//!
//! A `--spot` is a view that a cell's middle misses, as from low beside the
//! towers of a city. With `--aircraft`, the views are of that aircraft from each of the
//! `--cameras`, where the address puts it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use app::native::{Lap, Options, Sim};
use clap::{Args, Parser};
use serde_json::{Value, json};

mod picture;
mod turns;

/// Frames drawn before those that are timed, with the camera held: the
/// first ones make what the later ones only use. A GPU that waited for a
/// view to load has a slow clock, 1040 MHz on the Deck, and keeps it for 0.3
/// s before it goes to 1600. All timed frames are in that time: a wait for
/// the full clock would take as long as all the rest.
const BEFORE: u32 = 4;

/// How near the frames of two flights are that nothing disturbed, as a part:
/// the times of a view flown again differ by less. Something on the machine
/// can stop it for a moment, which made a frame 30 % longer.
const NEAR: f64 = 0.05;

/// Flights of a view, at most: if no two are near, the nearest two count.
const FLIGHTS: usize = 6;

/// Points along a side of a tile at which the map knows land from water.
const GROUND: usize = 16;

#[derive(Parser, Debug)]
#[command(about = "Times the frames of the simulator at each cell of the built region")]
enum Cli {
    /// Times each view one time, for a heat map or for work on some of them
    Time(Cells),
    /// Flies what each line of stdin asks for (turns.rs)
    Follow(turns::Follow),
}

/// The site, and what is the same for all views.
#[derive(Args, Debug)]
struct Machine {
    /// The directory with the site's data
    #[arg(long)]
    site: PathBuf,

    /// The index of the site's tars, relative to the site
    #[arg(long)]
    tars: PathBuf,

    /// The size, pixels, as WIDTHxHEIGHT
    #[arg(long, value_parser = size)]
    size: (u32, u32),

    /// How long the data of a cell may take to load, s
    #[arg(long, default_value_t = 60)]
    timeout: u64,
}

impl Machine {
    fn args(&self) -> [String; 4] {
        [format!("--site={}", self.site.display()), format!("--tars={}", self.tars.display()), format!("--size={}x{}", self.size.0, self.size.1), format!("--timeout={}", self.timeout)]
    }

    fn index(&self) -> Result<String, String> {
        std::fs::read_to_string(self.site.join(&self.tars)).map_err(|e| format!("{}: {e}", self.tars.display()))
    }

    /// Starts the simulator, with the files in `over` in place of the site's.
    fn start(&self, query: &str, over: Option<&Path>) -> Result<Sim, String> {
        let mut site = site::Site::open_indexed(&self.site, &self.index()?).map_err(|e| format!("the site at {}: {e}", self.site.display()))?;
        site.over = over.map(Path::to_path_buf);
        app::native::load_wide();
        Sim::start(Options { target: render::NativeTarget::Offscreen, present: wgpu::PresentMode::Fifo, size: self.size, live: false, site }, query)
    }

    /// The name of the GPU and of its driver.
    fn gpu(sim: &Sim) -> String {
        let info = sim.renderer().adapter_info().clone();
        format!("{} {}", info.name, info.driver_info)
    }
}

#[derive(Args, Debug)]
struct Cells {
    #[command(flatten)]
    machine: Machine,

    /// What the address of each view has beside its place and heading, or
    /// beside its camera
    #[arg(long)]
    query: String,

    /// The level of the quadtree whose tiles are the cells
    #[arg(long, required_unless_present = "aircraft", conflicts_with = "aircraft")]
    level: Option<u32>,

    /// Time only this: a spot by its name, or the cell that has a place, as
    /// 37.79,-122.40
    #[arg(long, requires = "level")]
    only: Vec<String>,

    /// Time only this, and what `--only` names: a view as NAME=ADDRESS. The
    /// address is as that of a `--spot`, or starts with what `--only` takes,
    /// as "no decks=Downtown SF&decks=off"
    #[arg(long, value_parser = named_address, requires = "level")]
    view: Vec<(String, String)>,

    /// The aircraft to time in place of the cells, by its id: the site's own
    #[arg(long, requires = "cameras")]
    aircraft: Option<String>,

    /// The cameras that see the aircraft, separated by commas
    #[arg(long, value_delimiter = ',')]
    cameras: Vec<String>,

    /// Frames timed in each view, half of them in each of two flights
    #[arg(long)]
    frames: u32,

    /// A view to time after the cells, as NAME=lat=1&lon=2&heading=3: what
    /// it has replaces the same in the query
    #[arg(long, value_parser = spot, requires = "level")]
    spot: Vec<(String, String)>,

    /// Fly the views in turn with the program and the shaders in the directory
    /// `--kept`, this many times each, and print the difference (turns.rs)
    #[arg(long, requires = "kept", value_parser = clap::value_parser!(u32).range(4..))]
    turns: Option<u32>,

    /// The directory that //comparisons:keep writes
    #[arg(long, requires = "turns")]
    kept: Option<PathBuf>,

    /// Time the views in turn with main, whose `time_cells` is in this
    /// directory with the files of its site that differ (turns.rs)
    #[arg(long, requires = "level", conflicts_with_all = ["turns", "only", "view", "pictures"])]
    main: Option<PathBuf>,

    /// With `--main`, time one of so many cells, and all spots
    #[arg(long, requires = "main", default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    every: u32,

    /// Write a picture of the start of each view to this directory: of both
    /// versions with `--turns`
    #[arg(long)]
    pictures: Option<PathBuf>,

    /// The JSON file to write
    #[arg(long)]
    out: PathBuf,
}

impl Cells {
    /// Whether it times some views in place of all.
    fn chooses(&self) -> bool {
        !self.only.is_empty() || !self.view.is_empty()
    }
}

fn named_address(text: &str) -> Result<(String, String), String> {
    let (name, address) = text.split_once('=').filter(|(name, _)| !name.is_empty()).ok_or("NAME=ADDRESS")?;
    Ok((name.into(), address.into()))
}

/// A spot's name, and what its address has beside the query.
fn spot(text: &str) -> Result<(String, String), String> {
    let (name, address) = named_address(text)?;
    for key in ["lat=", "lon=", "heading="] {
        if !address.split('&').any(|pair| pair.starts_with(key)) {
            return Err(format!("{name}: no {key}"));
        }
    }
    Ok((name, address))
}

fn size(text: &str) -> Result<(u32, u32), String> {
    let (width, height) = text.split_once('x').ok_or("WIDTHxHEIGHT, as 1280x800")?;
    Ok((width.parse().map_err(|_| "a width in pixels")?, height.parse().map_err(|_| "a height in pixels")?))
}

/// A tile of the terrain's quadtree: x from 180 W, y from 90 S.
type Tile = (u32, u32);

/// The western tile of each cell: the pairs of tiles of `level` that have
/// buildings, from the index of the site's
/// tars: `tar assets/buildings/<region>/<level>_<x>_<y>.<...>.tar`. Row by
/// row from the south, so that one cell's data is near the next one's.
fn cells(index: &str, level: u32) -> Vec<Tile> {
    let tiles: BTreeSet<Tile> = index
        .lines()
        .filter_map(|line| line.split_whitespace().last()?.strip_prefix("assets/buildings/")?.split('/').nth(1)?.split('.').next())
        .filter_map(|name| {
            let mut parts = name.split('_').map(|part| part.parse::<u32>().ok());
            Some((parts.next()??, parts.next()??, parts.next()??))
        })
        .flat_map(|(at, x, y)| {
            // A tile's own children, or the tile that it is in.
            let (finer, coarser) = (level.saturating_sub(at), at.saturating_sub(level));
            let side = 1 << finer;
            (0..side * side).map(move |n| ((y >> coarser << finer) + n / side, ((x >> coarser << finer) + n % side) & !1))
        })
        .collect();
    tiles.into_iter().map(|(y, x)| (x, y)).collect()
}

/// The middle of a cell, degrees.
fn middle((x, y): Tile, level: u32) -> (f64, f64) {
    let side = 180.0 / f64::from(1u32 << level);
    ((f64::from(y) + 0.5) * side - 90.0, (f64::from(x) + 1.0) * side - 180.0)
}

/// The address of a flight from a cell, a sixtieth of a second a frame.
fn address(query: &str, cell: Tile, level: u32) -> String {
    let (lat, lon) = middle(cell, level);
    format!("{query}&lat={lat:.6}&lon={lon:.6}&heading=0&carried&stepped=60")
}

/// If `only` names the view: a spot, or the cell with the place in it.
fn named(view: &View, only: &str) -> bool {
    if let Some(name) = view.about["spot"].as_str() {
        return name.eq_ignore_ascii_case(only);
    }
    let place = only.split_once(',').and_then(|(lat, lon)| Some((lat.trim().parse::<f64>().ok()?, lon.trim().parse::<f64>().ok()?)));
    let (Some((lat, lon)), Some((cell, level))) = (place, view.cell) else { return false };
    let (side, middle) = (180.0 / f64::from(1u32 << level), middle(cell, level));
    (lat - middle.0).abs() <= side / 2.0 && (lon - middle.1).abs() <= side
}

/// The view that `only` names.
fn find<'a>(all: &'a [View], only: &str) -> Result<&'a View, String> {
    all.iter().find(|view| named(view, only)).ok_or_else(|| {
        let spots: Vec<&str> = all.iter().filter_map(|view| view.about["spot"].as_str()).collect();
        format!("{only}: not a place in a cell, as 37.79,-122.40, or a spot: {}", spots.join(", "))
    })
}

/// The view of a `--view`. What its address has last replaces the same
/// before it, as in the page's address.
fn any(all: &[View], query: &str, (name, address): &(String, String)) -> Result<View, String> {
    let (first, more) = address.split_once('&').unwrap_or((address, ""));
    let query = if first.contains('=') { format!("{query}&{}", spot(&format!("{name}={address}"))?.1) } else { format!("{}&{more}", find(all, first)?.query) };
    Ok(View { query: format!("{}&carried&stepped=60", query.trim_end_matches('&')), about: json!({"spot": name}), cell: None })
}

/// If the cell is one of the cells that are timed, `every` apart in a row. The
/// next row starts one cell further, so the cells are all over the map.
fn sampled((x, y): Tile, every: u32) -> bool {
    (x / 2 + y).is_multiple_of(every)
}

/// The views that `only` and `view` name, or all.
fn chosen(all: Vec<View>, cli: &Cells) -> Result<Vec<View>, String> {
    let more = cli.view.iter().map(|view| any(&all, &cli.query, view)).collect::<Result<Vec<_>, _>>()?;
    cli.only.iter().try_for_each(|only| find(&all, only).map(|_| ()))?;
    if !cli.chooses() {
        return Ok(all);
    }
    Ok(all.into_iter().filter(|view| cli.only.iter().any(|only| named(view, only))).chain(more).collect())
}

/// What is timed: its address, and what the file says of it.
struct View {
    query: String,
    about: Value,
    cell: Option<(Tile, u32)>,
}

fn views(cli: &Cells, index: &str) -> Vec<View> {
    if let Some(level) = cli.level {
        let all = cells(index, level).into_iter().map(|cell| View { query: address(&cli.query, cell, level), about: json!({"tile": [level, cell.0, cell.1]}), cell: Some((cell, level)) });
        let spots = cli.spot.iter().map(|(name, at)| View { query: format!("{}&{at}&carried&stepped=60", cli.query), about: json!({"spot": name}), cell: None });
        return all.chain(spots).collect();
    }
    cli.cameras.iter().map(|camera| View { query: format!("{}&camera={camera}&carried&stepped=60", cli.query), about: json!({"aircraft": cli.aircraft, "camera": camera}), cell: None }).collect()
}

/// Where a cell is water, for the map: `GROUND` rows from the north of twice
/// as many points, `1` for water.
fn water(sim: &Sim, (x, y): Tile, level: u32) -> String {
    let side = 180.0 / f64::from(1u32 << level);
    let at = |n: usize| (n as f64 + 0.5) / GROUND as f64;
    let wet = |row: usize, column: usize| sim.ground((f64::from(y + 1) - at(row)) * side - 90.0, (f64::from(x) + at(column)) * side - 180.0).is_some_and(|(_, water)| water >= 0.5);
    (0..2 * GROUND * GROUND).map(|n| if wet(n / (2 * GROUND), n % (2 * GROUND)) { '1' } else { '0' }).collect()
}

/// The mean of the times that are known, to a microsecond.
fn mean(times: &[f64]) -> f64 {
    let known: Vec<f64> = times.iter().copied().filter(|t| t.is_finite()).collect();
    round(known.iter().sum::<f64>() / known.len() as f64)
}

/// A number to a microsecond of a time in ms.
fn round(ms: f64) -> f64 {
    (ms * 1000.0).round() / 1000.0
}

/// The mean time of each pass over the frames that have times. In a frame
/// without the pass it is 0.
fn by_pass(frames: &[Vec<(&'static str, f64)>]) -> Vec<(&'static str, f64)> {
    let known = frames.iter().filter(|passes| !passes.is_empty()).count() as f64;
    let mut passes: Vec<(&'static str, f64)> = Vec::new();
    for &(name, ms) in frames.iter().flatten() {
        match passes.iter_mut().find(|(other, _)| *other == name) {
            Some((_, sum)) => *sum += ms / known,
            None => passes.push((name, ms / known)),
        }
    }
    passes
}

/// What the GPU did in a view, for the file: the time of each pass, and the
/// triangles of each draw with its pass. A draw of one triangle fills the
/// target, and is left out.
fn work(lap: &Lap) -> (Value, Value) {
    let passes = by_pass(&lap.passes).into_iter().map(|(name, ms)| json!([name, round(ms)])).collect();
    let draws = lap.draws.iter().filter(|d| d.triangles > 1).map(|d| json!([d.pass, d.name, d.triangles])).collect();
    (passes, draws)
}

/// The same to read, the largest first.
fn says(passes: &Value, draws: &Value) -> String {
    let sorted = |of: &Value, at: usize| {
        let mut all = of.as_array().cloned().unwrap_or_default();
        all.sort_by(|a, b| b[at].as_f64().partial_cmp(&a[at].as_f64()).expect("a number"));
        all
    };
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut lines = String::from("  GPU ms, pass\n");
    for pass in sorted(passes, 1) {
        lines += &format!("  {:6.2}  {}\n", pass[1].as_f64().unwrap_or(0.0), text(&pass[0]));
    }
    lines += "  Triangles, draw, pass\n";
    for draw in sorted(draws, 2) {
        lines += &format!("  {:>8}  {} ({})\n", draw[2], text(&draw[1]), text(&draw[0]));
    }
    lines
}

/// Flies a view that starts with all its data, and times it.
fn fly(sim: &mut Sim, query: &str, timeout: Duration, frames: u32) -> Result<Lap, String> {
    sim.film(query, true)?;
    sim.film_load(timeout)?;
    Ok(sim.film_lap(BEFORE, frames))
}

/// The two of these times that are the nearest, and how near, as a part.
fn nearest(times: &[f64]) -> Option<(usize, usize, f64)> {
    let pairs = (0..times.len()).flat_map(|b| (0..b).map(move |a| (a, b)));
    pairs.map(|(a, b)| (a, b, (times[a] / times[b]).ln().abs())).min_by(|x, y| x.2.total_cmp(&y.2))
}

/// Flies until two flights take the same time: both as one, and how many it
/// flew. A flight that something disturbed is not among them.
fn undisturbed(mut fly: impl FnMut() -> Result<Lap, String>) -> Result<(Lap, usize), String> {
    let mut laps = vec![fly()?];
    loop {
        laps.push(fly()?);
        let times: Vec<f64> = laps.iter().map(|lap| mean(&lap.interval)).collect();
        let (a, b, apart) = nearest(&times).ok_or("no two flights")?;
        if apart <= NEAR || laps.len() == FLIGHTS {
            let flights = laps.len();
            let (last, mut lap) = (laps.swap_remove(b), laps.swap_remove(a));
            lap.interval.extend(last.interval);
            lap.cpu.extend(last.cpu);
            lap.gpu.extend(last.gpu);
            lap.passes.extend(last.passes);
            return Ok((lap, flights));
        }
    }
}

/// Draws the first frame that `fly` times, with all its data: the same
/// pixels each time. The clock of the simulator does not go on after it, so
/// it is for after the flights.
fn draw(sim: &mut Sim, query: &str, timeout: Duration, out: &Path) -> Result<(), String> {
    app::native::hold_clock();
    sim.film(query, false)?;
    sim.film_load(timeout)?;
    for n in 0..=BEFORE {
        app::native::skip_clock(1000.0 / 60.0);
        // The meter's reading of the last frame is there for this one.
        sim.renderer().poll(true);
        if n == BEFORE && !sim.exposure_metered() {
            return Err(format!("{query}: the meter read none of the {BEFORE} frames before the picture, which would have the exposure of daylight"));
        }
        if n < BEFORE { sim.film_still() } else { sim.film_frame() };
        if n < BEFORE {
            sim.film_load(timeout)?;
        }
    }
    picture::write(out, picture::last(sim)?)
}

/// The name of the picture of each view: its own, in the letters of a file.
fn names(views: &[View]) -> Result<Vec<String>, String> {
    let letters = |text: String| text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-").to_lowercase();
    let name = |view: &View| match (view.about["spot"].as_str(), view.cell) {
        (Some(name), _) => letters(name.into()),
        (None, Some(((x, y), level))) => format!("{level}-{x}-{y}"),
        _ => letters(view.about.as_object().into_iter().flat_map(|about| about.values()).filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
    };
    let names: Vec<String> = views.iter().map(name).collect();
    match names.iter().enumerate().find(|(n, name)| name.is_empty() || names[..*n].contains(name)) {
        Some((_, name)) => Err(format!("two pictures have the name {name:?}: give the views other names")),
        None => Ok(names),
    }
}

/// The times of a flight, for the file.
fn summary(lap: &Lap) -> Value {
    let (passes, draws) = work(lap);
    json!({"frame_ms": mean(&lap.interval), "cpu_ms": mean(&lap.cpu), "gpu_ms": mean(&lap.gpu), "passes": passes, "draws": draws})
}

/// What could not be read: a view without it is not the view.
fn unread() -> Result<(), String> {
    match app::native::failures() {
        failures if failures.is_empty() => Ok(()),
        failures => Err(format!("could not read {} files: {}", failures.len(), failures.join("; "))),
    }
}

fn run(cli: &Cells) -> Result<(), String> {
    let index = cli.machine.index()?;
    let views = views(cli, &index);
    if cli.level.is_some() && views.len() == cli.spot.len() {
        return Err("nothing to time: the index names no buildings".into());
    }
    let views = chosen(views, cli)?;
    if let (Some(turns), Some(kept)) = (cli.turns, &cli.kept) {
        return write(&cli.out, &turns::run(&cli.machine, kept, turns, &views, cli.pictures.as_deref())?);
    }
    let began = Instant::now();
    if let Some(main) = &cli.main {
        let views: Vec<View> = views.into_iter().filter(|view| view.cell.is_none_or(|(cell, _)| sampled(cell, cli.every))).collect();
        let (gpu, timed) = turns::map(&cli.machine, main, &views)?;
        eprintln!("time_cells: {} views with main in turn in {:.1} s", views.len(), began.elapsed().as_secs_f64());
        let mut report = report(&cli.machine, &gpu, &timed);
        report["every"] = json!(cli.every);
        return write(&cli.out, &report);
    }
    let first = views.first().ok_or("nothing to time")?;
    let mut sim = cli.machine.start(&first.query, None)?;
    eprintln!("time_cells: started in {:.1} s", began.elapsed().as_secs_f64());
    let mut timed: Vec<Value> = Vec::new();
    for View { query, about, cell } in &views {
        let at = Instant::now();
        let mut fly = || fly(&mut sim, query, Duration::from_secs(cli.machine.timeout), cli.frames.div_ceil(2)).map_err(|e| format!("{query}: {e}"));
        // The first flight of all also makes what the simulator keeps.
        if timed.is_empty() {
            fly()?;
        }
        let (lap, flights) = undisturbed(fly)?;
        let mut view = summary(&lap);
        if flights > 2 {
            eprintln!("time_cells: {about} was disturbed: {flights} flights");
        }
        for (key, value) in about.as_object().into_iter().flatten() {
            view[key] = value.clone();
        }
        view["query"] = json!(query);
        if let Some((cell, level)) = cell {
            view["water"] = json!(water(&sim, *cell, *level));
        }
        eprintln!("time_cells: {about} {} ms (GPU {} ms), in {:.2} s", view["frame_ms"], view["gpu_ms"], at.elapsed().as_secs_f64());
        if cli.chooses() {
            eprint!("{}", says(&view["passes"], &view["draws"]));
        }
        timed.push(view);
    }
    if let Some(dir) = &cli.pictures {
        for (view, name) in views.iter().zip(names(&views)?) {
            draw(&mut sim, &view.query, Duration::from_secs(cli.machine.timeout), &dir.join(format!("{name}.png")))?;
        }
    }
    unread()?;
    eprintln!("time_cells: {} views in {:.1} s", views.len(), began.elapsed().as_secs_f64());
    write(&cli.out, &report(&cli.machine, &json!(Machine::gpu(&sim)), &timed))
}

/// The file of a map.
fn report(machine: &Machine, gpu: &Value, timed: &[Value]) -> Value {
    let of = |key: &str| timed.iter().filter(|view| view.get(key).is_some()).collect::<Vec<_>>();
    json!({"gpu": gpu, "size": [machine.size.0, machine.size.1], "cells": of("tile"), "spots": of("spot"), "aircraft": of("aircraft")})
}

fn write(path: &Path, report: &Value) -> Result<(), String> {
    std::fs::write(path, report.to_string() + "\n").map_err(|e| format!("{}: {e}", path.display()))
}

fn main() -> ExitCode {
    let done = match Cli::parse() {
        Cli::Time(cli) => run(&cli),
        Cli::Follow(cli) => turns::follow(&cli),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("time_cells: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = "0 1 assets/buildings/bay/10_324_720.11_648_1440.tar\n0 1 assets/buildings/bay/10_324_720.11_649_1441.tar\n0 1 web/other.tar\n";

    /// The arguments of `time`.
    fn parse<'a>(more: impl IntoIterator<Item = &'a &'a str>) -> Result<Cells, String> {
        const BASE: [&str; 7] = ["time_cells", "time", "--site=a", "--tars=b", "--frames=1", "--size=2x1", "--out=d"];
        match Cli::try_parse_from(BASE.iter().chain(more)).map_err(|e| e.to_string())? {
            Cli::Time(cells) => Ok(cells),
            Cli::Follow(_) => unreachable!(),
        }
    }

    #[test]
    fn a_sample_has_cells_of_each_row() {
        let timed = |every| (0..6).map(|y| (0..6).map(|n| if sampled((2 * n, y), every) { '#' } else { '.' }).collect::<String>()).collect::<Vec<_>>();
        assert_eq!(timed(3), ["#..#..", "..#..#", ".#..#.", "#..#..", "..#..#", ".#..#."]);
        assert!(timed(1).iter().all(|row| row == "######"));
        assert!(parse(&["--query=a", "--level=11", "--every=3"]).is_err() && parse(&["--query=a", "--level=11", "--every=3", "--main=m"]).is_ok());
    }

    #[test]
    fn a_disturbed_flight_does_not_count() {
        let flown = |frames: &[f64]| {
            let mut left = frames.iter();
            let fly = || Ok(Lap { interval: vec![*left.next().ok_or("flown too often")?], ..Lap::default() });
            undisturbed(fly).map(|(lap, flights)| (lap.interval, flights))
        };
        assert_eq!(flown(&[10.0, 10.2]), Ok((vec![10.0, 10.2], 2)));
        assert_eq!(flown(&[14.0, 10.0, 10.2]), Ok((vec![10.0, 10.2], 3)));
        assert_eq!(flown(&[10.0, 14.0, 10.2]), Ok((vec![10.0, 10.2], 3)));
        // Disturbed all the time.
        assert_eq!(flown(&[10.0, 20.0, 40.0, 80.0, 100.0, 200.0]), Ok((vec![80.0, 100.0], 6)));
    }

    #[test]
    fn cells_are_the_tiles_with_buildings() {
        assert_eq!(cells(INDEX, 10), [(324, 720)]);
        assert_eq!(cells(INDEX, 11), [(648, 1440), (648, 1441)]);
        assert_eq!(cells(INDEX, 12).len(), 8);
        assert_eq!(cells(INDEX, 9), [(162, 360)]);
        let (lat, lon) = middle((324, 720), 10);
        assert!((lat - 36.650390625).abs() < 1e-9 && (lon + 122.87109375).abs() < 1e-9, "{lat} {lon}");
    }

    #[test]
    fn an_aircraft_has_a_view_from_each_camera() {
        let cli = |more: &[&str]| parse(["--query=?c"].iter().chain(more));
        let queries = |cli: Cells| views(&cli, INDEX).into_iter().map(|v| v.query).collect::<Vec<_>>();
        assert_eq!(queries(cli(&["--aircraft=pc21", "--cameras=chase,cockpit"]).unwrap()), ["?c&camera=chase&carried&stepped=60", "?c&camera=cockpit&carried&stepped=60"]);
        assert_eq!(queries(cli(&["--level=11"]).unwrap()).len(), 2);
        assert!(cli(&[]).is_err() && cli(&["--aircraft=pc21"]).is_err() && cli(&["--level=11", "--aircraft=pc21", "--cameras=chase"]).is_err());
    }

    #[test]
    fn a_spot_is_a_view_after_the_cells() {
        let cli = |spot: &str| parse(&["--query=?agl=229", "--level=11", "--spot", spot]);
        let views = views(&cli("The Bay=lat=1&lon=2&heading=3&agl=4").unwrap(), INDEX);
        assert_eq!(views.len(), 3);
        assert_eq!((views[2].query.as_str(), &views[2].about), ("?agl=229&lat=1&lon=2&heading=3&agl=4&carried&stepped=60", &json!({"spot": "The Bay"})));
        let only = |only: &str| chosen(super::views(&cli("The Bay=lat=1&lon=2&heading=3").unwrap(), INDEX), &Cells { only: vec![only.into()], ..cli("The Bay=lat=1&lon=2&heading=3").unwrap() }).map(|views| views.into_iter().map(|v| v.about).collect::<Vec<_>>());
        assert_eq!(only("the bay").unwrap(), [json!({"spot": "The Bay"})]);
        // The place of the second of the two cells.
        assert_eq!(only("36.70, -122.95").unwrap(), [json!({"tile": [11, 648, 1441]})]);
        assert!(only("0,0").unwrap_err().contains("The Bay") && only("Oakland").is_err());
        assert!(cli("The Bay").is_err() && cli("The Bay=lat=1&lon=2").is_err());
    }

    #[test]
    fn a_view_has_any_address() {
        let views = |more: &[&str]| {
            let cli = parse(["--query=?agl=229", "--level=11", "--spot=The Bay=lat=1&lon=2&heading=3"].iter().chain(more))?;
            Ok::<Vec<String>, String>(chosen(super::views(&cli, INDEX), &cli)?.into_iter().map(|v| format!("{} {}", v.about, v.query)).collect())
        };
        assert_eq!(views(&["--view=a=lat=4&lon=5&heading=6&decks=off"]).unwrap(), [r#"{"spot":"a"} ?agl=229&lat=4&lon=5&heading=6&decks=off&carried&stepped=60"#]);
        // From a spot, beside that spot.
        let bay = "?agl=229&lat=1&lon=2&heading=3&carried&stepped=60";
        assert_eq!(views(&["--view=no decks=the bay&decks=off", "--only=The Bay"]).unwrap(), [format!(r#"{{"spot":"The Bay"}} {bay}"#), format!(r#"{{"spot":"no decks"}} {bay}&decks=off&carried&stepped=60"#)]);
        // And from the place of a cell.
        assert!(views(&["--view=b=36.70,-122.95&decks=off"]).unwrap()[0].ends_with("&heading=0&carried&stepped=60&decks=off&carried&stepped=60"));
        assert_eq!(views(&[]).unwrap().len(), 3);
        assert!(views(&["--view=lat=4"]).is_err() && views(&["--view=a=Oakland"]).is_err() && views(&["--view=The Bay"]).is_err());
    }

    #[test]
    fn a_program_that_follows_gets_the_same_machine() {
        let all = ["--query=?c", "--level=11", "--turns=8", "--kept=k"];
        let cells = parse(&all).unwrap();
        let words = cells.machine.args();
        let Cli::Follow(follow) = Cli::try_parse_from(["time_cells", "follow"].into_iter().chain(words.iter().map(String::as_str))).unwrap() else { panic!("it follows") };
        assert!(format!("{follow:?}").contains(&format!("{:?}", cells.machine)));
        // Turns have two versions, and more turns than two.
        assert!(parse(&all[..3]).is_err() && parse(&["--query=?c", "--level=11", "--turns=2", "--kept=k"]).is_err());
    }

    #[test]
    fn a_picture_has_the_name_of_its_view() {
        let names = |more: &[&str]| names(&views(&parse(["--query=?c"].iter().chain(more)).unwrap(), INDEX));
        assert_eq!(names(&["--level=11", "--spot=SFO final 28R=lat=1&lon=2&heading=3"]).unwrap(), ["11-648-1440", "11-648-1441", "sfo-final-28r"]);
        assert_eq!(names(&["--aircraft=pc21", "--cameras=chase,cockpit"]).unwrap(), ["pc21-chase", "pc21-cockpit"]);
        assert!(names(&["--level=11", "--spot=a b=lat=1&lon=2&heading=3", "--spot=A-B=lat=1&lon=2&heading=3"]).is_err());
    }

    #[test]
    fn a_view_has_its_passes_and_draws() {
        let draw = |name, pass, triangles| render::DrawStats { name, pass, cost: Default::default(), coverage: None, march: None, work: None, triangles };
        let lap = Lap { passes: vec![vec![("sky", 0.12345), ("scene", 4.0)], vec![], vec![("sky", 0.12345), ("scene", 5.0), ("shadow", 1.0)]], draws: vec![draw("tonemap", "tonemap", 1), draw("trees", "scene", 20), draw("terrain", "scene", 300)], ..Lap::default() };
        let (passes, draws) = work(&lap);
        assert_eq!(passes, json!([["sky", 0.123], ["scene", 4.5], ["shadow", 0.5]]));
        assert_eq!(draws, json!([["scene", "trees", 20], ["scene", "terrain", 300]]));
        let lines: Vec<String> = says(&passes, &draws).lines().map(|l| l.trim().to_string()).collect();
        assert_eq!(lines, ["GPU ms, pass", "4.50  scene", "0.50  shadow", "0.12  sky", "Triangles, draw, pass", "300  terrain (scene)", "20  trees (scene)"]);
    }
}
