//! The native simulator uses wgpu with Vulkan, Metal, or DirectX 12.
//! Use `--bench` to measure the renderer. The program supports windowed and headless operation.
//!
//! The site's files are read from disk, as the server would serve them
//! (`site`): the directory `site/_main` beside the program, as the
//! Steam Deck bundle lays out `//server:opt`'s runfiles, or the working
//! directory, as `bazel run` starts it.

#[cfg(target_os = "linux")]
mod awake;
mod bench;
mod film;
#[cfg(target_os = "linux")]
mod gamescope;
mod heaps;
mod live;
mod log;
mod pads;
mod record;
mod replay;
mod scenes;
// Only Linux has the devices it reads.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod sticks;
mod watchdog;
mod window;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, ValueEnum};

/// The file that lists the tars the site's files are also in, relative
/// to its root, as `//server:opt` has them: see `site`.
const SITE_TARS: &str = "native/site_tars.txt";

#[derive(Parser, Debug)]
#[command(about = "ezfs outside the browser: fly it, or time its renderer (--bench)")]
pub struct Cli {
    /// Time the gallery's scenes, as /bench does, and write the report
    #[arg(long)]
    bench: bool,

    /// With --bench, the scenes to time, by name, separated by commas;
    /// all of the set's by default
    #[arg(long, value_delimiter = ',')]
    scenes: Vec<String>,

    /// With --bench, the set of scenes: the gallery's (`scenes`), or the
    /// scoreboard's views (`scoreboard`)
    #[arg(long, default_value = "scenes")]
    set: String,

    /// With --bench, the frames timed of each scene, after 10 not timed
    #[arg(long, default_value_t = 300)]
    frames: u32,

    /// Fly from a scene of the gallery or the scoreboard, by name
    #[arg(long)]
    scene: Option<String>,

    /// Fly from a page's address's query, as `?paused&lat=...`
    #[arg(long)]
    query: Option<String>,

    /// Fly a recorded flight: a trace file of readsb, as the globe pages
    /// of ADS-B sites serve them (recording/README.md). It stays on this
    /// machine. With --replay, the one that the session flew
    #[arg(long, value_name = "FILE", conflicts_with = "scene")]
    trace: Option<PathBuf>,

    /// Fly the recorded flight that a link to an ADS-B map shows, as
    /// ADS-B Exchange's. Needs --fetch-recordings
    #[arg(long, value_name = "LINK", conflicts_with_all = ["scene", "trace"])]
    adsb: Option<String>,

    /// Fetch recorded flights from adsb.lol and its archives on GitHub,
    /// and their weather from the Iowa Environmental Mesonet. Without it
    /// the program asks nobody for them
    #[arg(long)]
    fetch_recordings: bool,

    /// Draw at this size, pixels, as WIDTHxHEIGHT; the window's or the
    /// screen's by default, 1280x720 with no window
    #[arg(long, value_parser = parse_size)]
    size: Option<(u32, u32)>,

    /// A window, rather than the whole screen
    #[arg(long)]
    windowed: bool,

    /// No window: draw into a texture (for a machine with no display)
    #[arg(long)]
    headless: bool,

    /// How frames are shown: `fifo` waits for the display, the others
    /// do not. --bench uses `immediate` by default, or `mailbox` where
    /// the surface has not it; flying uses `fifo`
    #[arg(long, value_enum)]
    present_mode: Option<Present>,

    /// Where the site is: the directory with web/ and assets/
    #[arg(long)]
    site: Option<PathBuf>,

    /// The index of the site's tars, from the site's root: for a site
    /// that has one, and not the program's own list of them
    #[arg(long, value_name = "INDEX")]
    tars: Option<PathBuf>,

    /// Where the --bench report goes; by default
    /// ~/.local/share/ezfs/benchmarks/ (or $XDG_DATA_HOME's)
    #[arg(long)]
    out: Option<PathBuf>,

    /// With --headless and --scene: draw the scene until its picture is
    /// complete and settled, write it to this PNG, and stop
    #[arg(long)]
    picture: Option<PathBuf>,

    /// With --headless and --scenes: draw each scene, set one after
    /// another in the one simulator as the gallery does in one page, and
    /// write each picture to this directory as <scene>.png
    #[arg(long)]
    pictures: Option<PathBuf>,

    /// With --headless, trace this many live frames to CSV on stdout
    #[arg(long)]
    trace_frames: Option<u32>,

    /// Replay landmark request paths (one per line), CPU only, to JSON stdout.
    #[arg(long)]
    profile_stream: Option<PathBuf>,

    /// How long a scene may take to be complete and settled, s
    #[arg(long, default_value_t = 600)]
    timeout: u64,

    /// List the GPUs wgpu finds, with their graphics APIs and drivers,
    /// and stop
    #[arg(long)]
    adapters: bool,

    /// Print the memory heaps of each GPU as its Vulkan driver gives
    /// them, with the budget it gives this process, as they change, for
    /// this many seconds, and stop (`heaps.rs`)
    #[arg(long, value_name = "SECONDS")]
    vulkan_memory: Option<f64>,

    /// While flying, write a CSV line to this file for each frame drawn:
    /// seconds since the first, milliseconds since the frame before, the
    /// fidelity's level and load as it last said them, and where the
    /// aircraft was
    #[arg(long)]
    frame_log: Option<PathBuf>,

    /// While flying, stop after this many seconds from the start: for a
    /// timed flight that runs unattended (deck/flights)
    #[arg(long, value_name = "SECONDS")]
    stop_after: Option<f64>,

    /// Fly without the session record (record/README.md), which a
    /// flight otherwise always keeps
    #[arg(long)]
    no_record: bool,

    /// Take over the flight of the program that starts this one, which tells
    /// it on standard input (native/swap/README.md)
    #[arg(long, hide = true, conflicts_with_all = ["headless", "bench", "replay"])]
    take_over: bool,

    /// Keep the session record on this machine: send it to no server,
    /// whatever record.toml says (a timed flight that records)
    #[arg(long)]
    no_upload: bool,

    /// Where the session records go; by default
    /// ~/.local/share/ezfs/records/ (or $XDG_DATA_HOME's)
    #[arg(long)]
    record_dir: Option<PathBuf>,

    /// Replay a session record: a session's directory, or a directory
    /// of sessions with --from to pick one. Writes frames.csv and
    /// replay.json to --out, and with --headless the --stills and the
    /// clip (native/src/replay.rs)
    #[arg(long)]
    replay: Option<PathBuf>,

    /// With --replay, the window's start and end: ISO 8601 times, as
    /// 2026-12-13T10:15:00Z, or POSIX ms; the whole session by default
    #[arg(long)]
    from: Option<String>,
    #[arg(long)]
    to: Option<String>,

    /// With --replay --headless, the times to write a still at,
    /// separated by commas
    #[arg(long, value_delimiter = ',')]
    stills: Vec<String>,

    /// With --replay --headless, write each Nth frame of the window to
    /// clip/ in --out as a PNG
    #[arg(long, value_name = "N")]
    clip_every: Option<u32>,

    /// With --headless and --query or --scene: fly this many frames at
    /// 60 Hz on a held clock, recording, and stop (the replay's picture
    /// test)
    #[arg(long)]
    fly_frames: Option<u32>,

    /// With --headless, write a video to this file, MP4: of the flight
    /// from --query or --scene, --seconds long, with the same frames each
    /// time (native/src/film.rs); or, with --replay, of the window
    #[arg(long, value_name = "FILE")]
    video: Option<PathBuf>,

    /// With --video of a flight, write its sound to this file, WAV
    #[arg(long, value_name = "FILE", requires = "video", conflicts_with = "replay")]
    sound: Option<PathBuf>,

    /// With --headless, fly the flight from --query or --scene as fast
    /// as the machine draws it, and write how long each frame took to
    /// this file, JSON
    #[arg(long, value_name = "FILE")]
    frame_times: Option<PathBuf>,

    /// With --frame-times, how many times to fly. Of each frame's times,
    /// the median is written
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..))]
    laps: u32,

    /// With --video or --frame-times, how long the flight is, s
    #[arg(long, default_value_t = 10.0)]
    seconds: f64,

    /// With --replay, fly the recorded inputs as a flight of now: at this
    /// machine's own pace, with the levels its own controller chooses
    /// (native/src/live.rs). --frame-log writes the frames
    #[arg(long, conflicts_with_all = ["headless", "stills", "clip_every", "video", "replay_level"])]
    live: bool,

    /// With --replay, hold this level in place of the recorded ones:
    /// render scale, detail rung, frame rate and reach, as 0.75,2,60,3
    #[arg(long, value_name = "SCALE,RUNG,RATE,REACH")]
    replay_level: Option<String>,

    /// With --replay, add these words to the recorded address, as
    /// `&clouds=off` for a debug view
    #[arg(long, value_name = "QUERY")]
    replay_query: Option<String>,

    /// With --fly-frames, the frames to write a picture of to --out, by
    /// number from 0, separated by commas
    #[arg(long, value_delimiter = ',')]
    pictures_at: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Present {
    Fifo,
    Mailbox,
    Immediate,
}

impl Present {
    pub fn mode(self) -> wgpu::PresentMode {
        match self {
            Present::Fifo => wgpu::PresentMode::Fifo,
            Present::Mailbox => wgpu::PresentMode::Mailbox,
            Present::Immediate => wgpu::PresentMode::Immediate,
        }
    }
}

fn parse_size(text: &str) -> Result<(u32, u32), String> {
    let (w, h) = text.split_once('x').ok_or("WIDTHxHEIGHT, as 3024x1724")?;
    let (w, h): (u32, u32) = (w.parse().map_err(|_| "a width in pixels")?, h.parse().map_err(|_| "a height in pixels")?);
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return Err("each side from 1 to 16384 pixels".into());
    }
    Ok((w, h))
}

/// The site's root: `--site`, or `site/_main` beside the program, or the
/// working directory.
fn site_root(cli: &Cli) -> PathBuf {
    if let Some(site) = &cli.site {
        return site.clone();
    }
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("site/_main")));
    match beside {
        Some(dir) if dir.join("web").is_dir() => dir,
        _ => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    }
}

/// The program's own data: `ezfs` in `$XDG_DATA_HOME`, or in `~/.local/share`.
/// The Deck's launcher keeps its log there too.
pub fn data_dir() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
    data.join("ezfs")
}

/// Where a benchmark's report is kept by default.
fn benchmarks_dir() -> PathBuf {
    data_dir().join("benchmarks")
}

/// The program for the log: the release it is in, its build, and the session it runs in.
/// The release is the directory the Deck's download puts it in (`versions/<release>`); no home path is given.
pub fn describe() -> String {
    let exe = std::env::current_exe().ok().and_then(|exe| exe.canonicalize().ok());
    let release = exe.as_ref().and_then(|exe| exe.parent()?.file_name()?.to_str().map(str::to_owned)).unwrap_or_default();
    let session = ["XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "SteamAppId", "SteamGameId"]
        .iter()
        .filter_map(|name| Some(format!("{name}={}", std::env::var(name).ok()?)))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "release {release}, {} opt-level {}, wayland {}, {session}",
        app::native::COMPILATION_MODE,
        app::native::OPT_LEVEL,
        std::env::var_os("WAYLAND_DISPLAY").is_some()
    )
}

pub fn open_site(root: &Path) -> Result<site::Site, String> {
    open_with(root, None)
}

/// The site at `root`, with its tars as `--tars` gives them.
pub fn open_with(root: &Path, tars: Option<&Path>) -> Result<site::Site, String> {
    if let Some(index) = tars {
        let text = std::fs::read_to_string(root.join(index)).map_err(|e| format!("the site at {}: {}: {e}", root.display(), index.display()))?;
        return site::Site::open_indexed(root, &text).map_err(|e| format!("the site at {}: {e}", root.display()));
    }
    let tars = std::fs::read_to_string(root.join(SITE_TARS)).map_err(|e| format!("the site at {}: {SITE_TARS}: {e}", root.display()))?;
    site::Site::open(root, &tars).map_err(|e| format!("the site at {}: {e}", root.display()))
}

/// The adapters wgpu finds, a line each.
fn adapters() -> Result<(), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::PRIMARY, ..wgpu::InstanceDescriptor::new_without_display_handle_from_env() });
    let found = app::native::block_on(instance.enumerate_adapters(wgpu::Backends::PRIMARY));
    if found.is_empty() {
        return Err("no GPU: wgpu found no adapter on Vulkan, Metal or DirectX 12".into());
    }
    for adapter in found {
        let info = adapter.get_info();
        println!("{} ({:?}, {:?}): {} {}; timestamp queries {}", info.name, info.backend, info.device_type, info.driver, info.driver_info, adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY));
    }
    Ok(())
}

/// Who has recorded flights and their weather: adsb/README.md. Nothing is
/// asked until a flight needs it.
fn recordings() -> app::native::Source {
    use app::native::Asked;
    let start = || -> Result<_, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().map_err(|e| e.to_string())?;
        Ok((runtime, std::sync::Arc::new(adsb::Keeper::new(recording::fetch::Hosts::default(), data_dir().join("traces"), 256 << 20))))
    };
    let keeper = std::sync::OnceLock::new();
    std::sync::Arc::new(move |asked| {
        let (runtime, keeper) = keeper.get_or_init(start).as_ref().map_err(Clone::clone)?;
        let here = std::net::Ipv4Addr::LOCALHOST.into();
        let answer = runtime.block_on(async {
            match asked {
                Asked::Trace { icao, day } => keeper.trace(&icao, day, here).await,
                Asked::Reports { stations, hour } => keeper.reports(&stations, hour, here).await,
            }
        });
        answer.map_err(|failure| failure.to_string())
    })
}

/// Who fetches recordings: nobody, unless the program is told to.
fn fetches(cli: &Cli) -> Result<Option<app::native::Source>, String> {
    match (cli.fetch_recordings, &cli.adsb) {
        (false, Some(_)) => Err("--adsb needs --fetch-recordings: the recording comes from adsb.lol".into()),
        (on, _) => Ok(on.then(recordings)),
    }
}

fn run(cli: Cli) -> Result<(), String> {
    if cli.adapters {
        return adapters();
    }
    if let Some(seconds) = cli.vulkan_memory {
        return heaps::watch(seconds);
    }
    let root = site_root(&cli);
    if let Some(source) = fetches(&cli)? {
        app::native::set_recordings(source);
    }
    // A replay of a flight with a recording needs it too.
    let trace = match &cli.trace {
        None => None,
        Some(path) => {
            let file = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            Some(app::native::hold_recording(file).map_err(|e| format!("{}: {e}", path.display()))?)
        }
    };
    if let Some(path) = &cli.profile_stream {
        let paths: Vec<String> = std::fs::read_to_string(path).map_err(|e| e.to_string())?
            .lines().filter(|line| !line.is_empty()).map(str::to_owned).collect();
        let (elapsed_ms, longest_turn_ms, counts) = app::native::profile_stream(open_site(&root)?, &paths)?;
        println!("{}", serde_json::json!({"elapsed_ms": elapsed_ms, "longest_turn_ms": longest_turn_ms, "counts": counts}));
        return Ok(());
    }
    if let Some(path) = cli.replay.clone() {
        if cli.bench || cli.picture.is_some() {
            return Err("--replay draws the record's frames: no --bench or --picture".into());
        }
        return match cli.headless {
            true => replay::headless(&cli, &root, &path),
            false => window::replay(cli, root, path),
        };
    }
    // Only what takes a scene by its name reads the scenes.
    let set = || scenes::read(&root, &cli.set);
    if let Some(dir) = &cli.pictures {
        if !cli.headless || cli.bench {
            return Err("--pictures is for --headless --scenes".into());
        }
        return bench::pictures(&cli, &root, &scenes::pick(&set()?, &cli.scenes)?, dir);
    }
    if cli.bench {
        if cli.picture.is_some() {
            return Err("--picture is for a scene, not --bench".into());
        }
        let wanted = scenes::pick(&set()?, &cli.scenes)?;
        let out = cli.out.clone().unwrap_or_else(benchmarks_dir);
        return match cli.headless {
            true => bench::headless(&cli, &root, &wanted, &out),
            false => window::bench(cli, root, wanted, out),
        };
    }
    let query = match (&cli.scene, &cli.query) {
        (Some(_), Some(_)) => return Err("--scene or --query, not both".into()),
        (Some(name), None) => scenes::pick(&set()?, std::slice::from_ref(name))?.remove(0).query,
        (None, Some(query)) => query.clone(),
        (None, None) => "?".into(),
    };
    let query = trace.map_or(query.clone(), |name| format!("{query}&trace={name}"));
    let query = cli.adsb.as_ref().map_or(query.clone(), |link| format!("{query}&adsb={}", recording::link::encoded(link)));
    if cli.video.is_some() || cli.frame_times.is_some() {
        if !cli.headless {
            return Err("--video and --frame-times need --headless".into());
        }
        return film::film(&cli, &root, &query);
    }
    if let Some(frames) = cli.fly_frames {
        if !cli.headless {
            return Err("--fly-frames needs --headless".into());
        }
        return replay::fly(&cli, &root, &query, frames);
    }
    if let Some(frames) = cli.trace_frames {
        if !cli.headless || cli.picture.is_some() || frames == 0 {
            return Err("--trace-frames needs --headless, a positive count, and no --picture".into());
        }
        return bench::trace(&cli, &root, &query, frames);
    }
    match (cli.headless, &cli.picture) {
        (true, Some(out)) => bench::picture(&cli, &root, &query, out),
        (true, None) => Err("--headless draws a --picture or runs a --bench".into()),
        (false, Some(_)) => Err("--picture needs --headless".into()),
        (false, None) => window::fly(cli, root, query),
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ezfs: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_width_by_height() {
        assert_eq!(parse_size("3024x1724"), Ok((3024, 1724)));
        assert!(parse_size("3024").is_err());
        assert!(parse_size("0x10").is_err());
        assert!(parse_size("axb").is_err());
    }

    #[test]
    fn by_default_no_recording_is_fetched() {
        let fetches = |args: &[&str]| fetches(&Cli::parse_from([&["ezfs"], args].concat())).map(|source| source.is_some());
        assert_eq!(fetches(&[]), Ok(false));
        assert_eq!(fetches(&["--trace", "flight.json"]), Ok(false));
        assert!(fetches(&["--adsb", "?icao=71be20"]).unwrap_err().contains("--fetch-recordings"));
        assert_eq!(fetches(&["--adsb", "?icao=71be20", "--fetch-recordings"]), Ok(true));
    }

    #[test]
    fn every_flag_parses() {
        let cli = Cli::try_parse_from(["ezfs", "--bench", "--scenes", "a,b", "--size", "3024x1724", "--frames", "40", "--present-mode", "immediate", "--headless"]).unwrap();
        assert!(cli.bench && cli.headless);
        assert_eq!(cli.scenes, ["a", "b"]);
        assert_eq!(cli.size, Some((3024, 1724)));
        assert_eq!(cli.present_mode, Some(Present::Immediate));
        assert!(Cli::try_parse_from(["ezfs", "--present-mode", "vsync"]).is_err());
        let timed = Cli::try_parse_from(["ezfs", "--no-upload", "--record-dir", "records"]).unwrap();
        assert!(timed.no_upload && !timed.no_record);
    }
}
