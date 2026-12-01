//! Runs the timings on the user's Mac (README, "The Mac worker") and
//! prints what they found, from this machine:
//!
//!     bazelisk run //gallery:mac -- survey
//!     bazelisk run //gallery:mac -- survey --scene downtown-low
//!     bazelisk run //gallery:mac -- scoreboard
//!     bazelisk run //gallery:mac -- time kpao-runway downtown-low
//!     bazelisk run //gallery:mac -- bench --scenes kpao-runway,pc21-runway
//!
//! Each is a test for the Mac (`browser_test(pool = "mac")`), run with
//! `--config=mac`, which the keeper sends to the Mac's worker, one action
//! at a time. The survey (`//app:survey_mac_test`) leaves the server's
//! telemetry in its outputs, which `//tools/telemetry -- --survey` makes
//! a table of; the bench (`//gallery:bench_mac_test`) leaves /bench's
//! report. Each result comes with the Mac's conditions as its action
//! began and ended: power, Low Power Mode, heat, display, load and the
//! user's last input. A test refuses to time a Mac that is not fit to
//! time unless `--anyway`, and then every table says so.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, io};

use clap::{Parser, Subcommand};

mod scoreboard;

#[derive(Parser)]
#[command(about = "Time the page on the user's Mac, through the keeper's mac pool, and print the results")]
struct Cli {
    #[command(subcommand)]
    what: What,

    /// Time even when the Mac is on battery, in Low Power Mode, with its
    /// display asleep or in use: every result is then marked so.
    #[arg(long, global = true)]
    anyway: bool,

    /// The Bazel to run the tests with.
    #[arg(long, global = true, default_value = "bazelisk")]
    bazel: String,

    /// More flags for Bazel, one each.
    #[arg(long = "bazel-flag", global = true)]
    bazel_flags: Vec<String>,
}

#[derive(Subcommand)]
enum What {
    /// The page's survey (`?telemetry&survey`) in full, at the user's
    /// canvas (3024 by 1724) and at 1512 by 862.
    Survey {
        /// Where: a view of gallery/scoreboard.json, or a gallery scene,
        /// by name. The page's start view by default.
        #[arg(long)]
        scene: Option<String>,
    },
    /// The views of gallery/scoreboard.json, as the user flies them, at
    /// the user's canvas: one table, kept and compared with the last.
    /// Eight actions on the Mac: run when the orchestrator asks, as the
    /// reference after a merge, never to iterate (use `time`).
    Scoreboard {
        /// Settings every view is timed with (`--step samples=1`): the
        /// board as the page would be with them, marked so, compared
        /// with the last plain board and never kept as the reference.
        #[arg(long = "step")]
        steps: Vec<String>,
    },
    /// A few views of the board, quickly, each beside its last figure on
    /// main, with the noise, and where the seconds of the loop went.
    Time {
        /// Views of gallery/scoreboard.json, by name; or scenes of
        /// gallery/BUILD.bazel, timed as the gallery has them (the
        /// aircraft drawn only where the scene says), not both in one call.
        #[arg(required = true)]
        views: Vec<String>,
        /// How many times to time each, for the noise.
        #[arg(long, default_value_t = 2)]
        repeat: u32,
        /// Seconds to time each view once warm. Three: two rounds of a
        /// view differed by 0.1 to 0.4% timed for four (2026-11-30), and
        /// each second is twelve on a call of twelve timings.
        #[arg(long, default_value_t = 3)]
        seconds: u32,
        /// Settings to time each view with as well, one each, as the
        /// survey's steps are (`--step pavement=off --step terrain=off`):
        /// what that part of the frame costs there.
        #[arg(long = "step")]
        steps: Vec<String>,
        /// A switch for the Mac's Chrome, one each, for a diagnostic run
        /// (`--chrome-arg=--enable-dawn-features=emulate_store_and_msaa_resolve`):
        /// what Dawn then runs with is printed, and the timings are
        /// marked and never kept. Nothing touching the sandbox.
        #[arg(long = "chrome-arg", allow_hyphen_values = true)]
        chrome_args: Vec<String>,
    },
    /// Whether the Mac is fit to time now: its conditions read there in a
    /// second, nothing timed, nothing refused.
    Fit,
    /// A contact sheet of two pictures `shot` took, here, nothing sent to
    /// the Mac: both whole, a quarter the size, side by side, and under
    /// them each `--crop` of both at twice the size; and how many pixels
    /// differ. `<out>/<name>.png`.
    Sheet {
        /// The left picture (4×, say) and the right (the hybrid).
        left: PathBuf,
        right: PathBuf,
        /// Where to look closer: x,y,width,height in the pictures' pixels.
        #[arg(long, value_parser = crop_of)]
        crop: Vec<[u32; 4]>,
        /// Also this many crops of `AUTO_CROP`, apart, where most pixels
        /// differ.
        #[arg(long, default_value_t = 0)]
        auto: usize,
        /// The sheet's file.
        #[arg(long)]
        out: PathBuf,
    },
    /// A view's picture as the Mac draws it, at the user's canvas (3024
    /// by 1724), as the gallery's stills are taken; and with each
    /// `--step`, each a page loaded anew: to lay settings side by side as
    /// the user's own GPU draws them.
    Shot {
        /// A view of gallery/scoreboard.json, or a gallery scene, by name.
        view: String,
        /// Settings to take it with as well, one each (`--step samples=1`).
        #[arg(long = "step")]
        steps: Vec<String>,
        /// Where the PNGs go: `<view>.png`, `<view>@<step>.png`.
        #[arg(long)]
        out: PathBuf,
        /// Also each cut to x,y,width,height in pixels of the canvas, as
        /// `...-crop.png`.
        #[arg(long, value_parser = crop_of)]
        crop: Option<[u32; 4]>,
    },
    /// /bench's scenes, at the user's canvas and at 1512 by 862.
    Bench {
        /// The scenes, by name as in gallery/BUILD.bazel, comma separated.
        #[arg(long, default_value = "kpao-runway,pc21-runway")]
        scenes: String,
    },
}

/// The checkout: Bazel's when it runs this, else the nearest directory
/// up from here with a MODULE.bazel.
fn workspace() -> io::Result<PathBuf> {
    if let Some(dir) = env::var_os("BUILD_WORKSPACE_DIRECTORY") {
        return Ok(PathBuf::from(dir));
    }
    let here = env::current_dir()?;
    here.ancestors()
        .find(|dir| dir.join("MODULE.bazel").is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| io::Error::other(format!("{}: in no checkout; run this with `bazel run`", here.display())))
}

/// What the Mac's test said of itself in its log: the lines this
/// program prints beside its tables.
fn said(log: &str) -> Vec<&str> {
    log.lines()
        .filter(|line| {
            ["mac conditions", "measured:", "build:", "gpu:", "browser:", "canvas:", "GPU ms", "the Mac is not fit", "panicked", "Error:"]
                .iter()
                .any(|mark| line.contains(mark))
        })
        .collect()
}

/// Each shard's directory of logs under `bazel-testlogs`, in order: those
/// this run wrote. The logs of a run before, of another number of shards
/// perhaps, stay there (Bazel leaves them, read-only): on 2026-11-30 a
/// board of 8 shards read 7 old ones beside its own.
fn shards(logs: &Path) -> Vec<PathBuf> {
    let since = RUN_BEGAN.load(std::sync::atomic::Ordering::Relaxed);
    let fresh = |dir: &PathBuf| {
        fs::metadata(dir.join("test.log"))
            .and_then(|m| m.modified())
            .map(|at| at.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) >= since)
            .unwrap_or(false)
    };
    let mut found: Vec<PathBuf> = fs::read_dir(logs)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("shard_")))
        .filter(fresh)
        .collect();
    found.sort();
    if found.is_empty() {
        found.push(logs.to_path_buf());
    }
    found
}

fn telemetry() -> io::Result<PathBuf> {
    let runfiles = runfiles::Runfiles::create().map_err(io::Error::other)?;
    runfiles::rlocation!(runfiles, env!("TELEMETRY")).ok_or_else(|| io::Error::other("the telemetry tool is not in runfiles"))
}

/// The test to run, by package and name.
fn test(what: &What) -> (&'static str, &'static str) {
    match what {
        What::Survey { .. } => ("app", "survey_mac_test"),
        What::Bench { .. } => ("gallery", "bench_mac_test"),
        What::Scoreboard { .. } => ("gallery", "scoreboard_mac_test"),
        What::Time { .. } => ("gallery", "time_mac_test"),
        What::Shot { .. } | What::Sheet { .. } => ("gallery", "shot_mac_test"),
        What::Fit => ("tools/mac_worker", "conditions_test"),
    }
}

/// The Mac's queue's priority for a kind of question: higher sooner.
fn priority(what: &What) -> i32 {
    match what {
        What::Time { .. } | What::Shot { .. } | What::Sheet { .. } | What::Fit => 100,
        What::Survey { .. } | What::Bench { .. } => 0,
        What::Scoreboard { .. } => -100,
    }
}

/// The most seconds one `time` may ask of the Mac: the action's budget
/// (tools/agents/budget.json, `time_mac_test`). A larger question is
/// several calls, and the others' questions run between them.
pub const MOST_SECONDS: f64 = 120.0;

/// A frame of a view whose time no board has: a slow one's.
const UNKNOWN_FRAME_S: f64 = 0.1;

/// How long a `time` will hold the Mac, s: 10 for Chrome and the inputs;
/// for each view, its picture made complete the first time (8 s and 40
/// frames: a night view at four samples took 27 s, a day view's 6 to 9)
/// and again for each further step or round (1 s and 5 frames); and for
/// every timing its warm-up (10 frames, at least 1 s) and its timing
/// (`seconds`, at least 10 frames), a frame more. Each view's frame from
/// `frame_s`, every timing of it at that frame, so that a step that is
/// cheaper is counted long. Measured 2026-12-01: three night views at
/// four samples, each with the hybrid as a step, twice, took 139 s on
/// the Mac and 196 s as an action; this says 166. Three day views of
/// 20 ms the same way: 95. The cap of twelve timings it replaces let the
/// night call through and held day calls to the same twelve.
pub fn estimate(views: &[String], steps: usize, repeat: u32, seconds: u32, frame_s: impl Fn(&str) -> Option<f64>) -> f64 {
    let timings = (1 + steps) * repeat as usize;
    10.0 + views
        .iter()
        .map(|view| {
            let f = frame_s(view).unwrap_or(UNKNOWN_FRAME_S);
            let timing = (10.0 * f).max(1.0) + (10.0 * f).max(seconds as f64) + f;
            8.0 + 40.0 * f + (timings - 1) as f64 * (1.0 + 5.0 * f) + timings as f64 * timing
        })
        .sum::<f64>()
}

/// Each view's frame, s, from the newest board or timing kept that has
/// it (`scoreboard::dir()` and beside it).
fn frame_times() -> std::collections::BTreeMap<String, f64> {
    let base = scoreboard::dir();
    let mut files: Vec<PathBuf> = [base.clone(), base.with_file_name("scoreboard-steps"), base.with_file_name("time")]
        .iter()
        .flat_map(|dir| fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    // By name, which begins with when: oldest first, the newest last.
    files.sort_by_key(|p| p.file_name().map(|n| n.to_os_string()));
    let mut times = std::collections::BTreeMap::new();
    for file in files {
        let Some(board) = fs::read(&file).ok().and_then(|b| serde_json::from_slice::<scoreboard::Board>(&b).ok()) else { continue };
        for row in board.rows.iter().filter(|r| r.valid() && !r.view.contains(' ')) {
            times.insert(row.view.clone(), row.frame_ms / 1000.0);
        }
    }
    times
}

/// Whether a `time` holds the Mac no longer than `MOST_SECONDS`.
fn within(views: &[String], steps: usize, repeat: u32, seconds: u32, frame_s: impl Fn(&str) -> Option<f64>) -> Result<f64, String> {
    let s = estimate(views, steps, repeat, seconds, &frame_s);
    if s > MOST_SECONDS {
        return Err(format!(
            "{} view(s) × (1 + {steps} step(s)) × {repeat} round(s) would hold the Mac about {s:.0} s by their frames' times, more than the {MOST_SECONDS} s one call may: split it into calls of fewer views or steps, or --repeat 1",
            views.len()
        ));
    }
    Ok(s)
}

/// The gallery's scenes, by name, from gallery/BUILD.bazel, each with
/// whether it has clouds or a marine layer (a picture that takes minutes
/// to complete on the Mac): read as text, so that a name is checked
/// before anything is built.
fn gallery_scenes(build: &str) -> Vec<(String, bool)> {
    build
        .split("scene(")
        .skip(1)
        .filter_map(|chunk| {
            let name = chunk.trim_start().strip_prefix("name = \"")?.split('"').next()?.to_string();
            Some((name, chunk.contains("clouds =") || chunk.contains("marine =")))
        })
        .collect()
}

/// Which set `views` are timed from: the board's (`scoreboard`) or the
/// gallery's (`scenes`), and whether any has clouds. A name in neither,
/// or the two mixed, is refused at once, before anything is built or
/// sent to the Mac. A name in both is the board's.
fn set_of(views: &[String], board: &[String], gallery: &[(String, bool)]) -> Result<(&'static str, bool), String> {
    let in_board = |v: &String| board.contains(v);
    let in_gallery = |v: &String| gallery.iter().any(|(name, _)| name == v);
    let unknown: Vec<&String> = views.iter().filter(|v| !in_board(v) && !in_gallery(v)).collect();
    if !unknown.is_empty() {
        let names: Vec<&str> = gallery.iter().map(|(name, _)| name.as_str()).filter(|name| !board.iter().any(|b| b == name)).collect();
        return Err(format!(
            "not a view of the board nor a gallery scene: {}\nthe board's views (gallery/scoreboard.json): {}\nthe gallery's other scenes (gallery/BUILD.bazel): {}",
            unknown.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "),
            board.join(", "),
            names.join(", ")
        ));
    }
    let (ours, theirs): (Vec<&String>, Vec<&String>) = views.iter().partition(|v| in_board(v));
    match (ours.is_empty(), theirs.is_empty()) {
        (_, true) => Ok(("scoreboard", false)),
        (true, false) => Ok(("scenes", theirs.iter().any(|v| gallery.iter().any(|(name, clouds)| name == *v && *clouds)))),
        (false, false) => Err(format!(
            "the board's views ({}) and the gallery's scenes ({}) in separate calls",
            ours.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "),
            theirs.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// The board's views, by name.
fn board_views(workspace: &Path) -> io::Result<Vec<String>> {
    let board: serde_json::Value = serde_json::from_slice(&fs::read(workspace.join("gallery/scoreboard.json"))?).map_err(io::Error::other)?;
    Ok(board["scenes"].as_array().into_iter().flatten().filter_map(|v| v["name"].as_str().map(String::from)).collect())
}

/// x,y,width,height.
fn crop_of(text: &str) -> Result<[u32; 4], String> {
    let n: Vec<u32> = text.split(',').map(|s| s.trim().parse::<u32>().map_err(|e| format!("{s}: {e}"))).collect::<Result<_, _>>()?;
    n.try_into().map_err(|_| "x,y,width,height".to_string())
}

/// A PNG cut to `[x, y, width, height]`, as RGBA.
fn cropped(png_file: &[u8], [x, y, w, h]: [u32; 4]) -> io::Result<Vec<u8>> {
    let mut reader = png::Decoder::new(io::Cursor::new(png_file)).read_info().map_err(io::Error::other)?;
    let mut buffer = vec![0; reader.output_buffer_size().ok_or_else(|| io::Error::other("a picture too large"))?];
    let info = reader.next_frame(&mut buffer).map_err(io::Error::other)?;
    let channels = info.color_type.samples();
    if info.bit_depth != png::BitDepth::Eight || channels < 3 || x + w > info.width || y + h > info.height || w == 0 || h == 0 {
        return Err(io::Error::other(format!("cannot cut {w}x{h} at {x},{y} from a picture of {}x{}", info.width, info.height)));
    }
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        for col in x..x + w {
            let at = (row as usize * info.width as usize + col as usize) * channels;
            rgba.extend_from_slice(&buffer[at..at + 3]);
            rgba.push(if channels == 4 { buffer[at + 3] } else { 255 });
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().and_then(|mut writer| writer.write_image_data(&rgba)).map_err(io::Error::other)?;
    Ok(out)
}

/// A picture as rows of RGB.
struct Rgb {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Rgb {
    fn read(path: &Path) -> io::Result<Rgb> {
        let file = fs::read(path).map_err(|e| io::Error::other(format!("{}: {e}", path.display())))?;
        let mut reader = png::Decoder::new(io::Cursor::new(file)).read_info().map_err(io::Error::other)?;
        let mut buffer = vec![0; reader.output_buffer_size().ok_or_else(|| io::Error::other("a picture too large"))?];
        let info = reader.next_frame(&mut buffer).map_err(io::Error::other)?;
        let channels = info.color_type.samples();
        if info.bit_depth != png::BitDepth::Eight || channels < 3 {
            return Err(io::Error::other(format!("{}: not 8-bit RGB", path.display())));
        }
        let pixels = buffer[..info.width as usize * info.height as usize * channels].chunks(channels).flat_map(|p| [p[0], p[1], p[2]]).collect();
        Ok(Rgb { width: info.width, height: info.height, pixels })
    }

    fn blank(width: u32, height: u32, shade: u8) -> Rgb {
        Rgb { width, height, pixels: vec![shade; (width * height * 3) as usize] }
    }

    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.width + x) * 3) as usize;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]]
    }

    /// `n` times smaller each way, each pixel the
    /// mean of the n by n it stands for.
    fn smaller(&self, n: u32) -> Rgb {
        let (width, height) = (self.width / n, self.height / n);
        let mut pixels = Vec::with_capacity((width * height * 3) as usize);
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0u32; 3];
                for dy in 0..n {
                    for dx in 0..n {
                        let p = self.at(x * n + dx, y * n + dy);
                        (0..3).for_each(|c| sum[c] += u32::from(p[c]));
                    }
                }
                pixels.extend(sum.map(|s| (s / (n * n)) as u8));
            }
        }
        Rgb { width, height, pixels }
    }

    /// `[x, y, w, h]` of it, each pixel `n` by `n`: no smoothing, so
    /// that the edges are seen as drawn.
    fn cut(&self, [x, y, w, h]: [u32; 4], n: u32) -> io::Result<Rgb> {
        if x + w > self.width || y + h > self.height {
            return Err(io::Error::other(format!("cannot cut {w}x{h} at {x},{y} from a picture of {}x{}", self.width, self.height)));
        }
        let mut pixels = Vec::with_capacity((w * h * n * n * 3) as usize);
        for row in 0..h * n {
            for col in 0..w * n {
                pixels.extend(self.at(x + col / n, y + row / n));
            }
        }
        Ok(Rgb { width: w * n, height: h * n, pixels })
    }

    fn put(&mut self, other: &Rgb, x: u32, y: u32) {
        for row in 0..other.height.min(self.height.saturating_sub(y)) {
            let from = (row * other.width * 3) as usize;
            let to = (((y + row) * self.width + x) * 3) as usize;
            let len = (other.width.min(self.width.saturating_sub(x)) * 3) as usize;
            self.pixels[to..to + len].copy_from_slice(&other.pixels[from..from + len]);
        }
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().and_then(|mut writer| writer.write_image_data(&self.pixels)).map_err(io::Error::other)?;
        fs::write(path, out)
    }
}

/// How many pixels of two pictures differ by more than `levels` in any
/// channel.
fn differing(a: &Rgb, b: &Rgb, levels: u8) -> usize {
    a.pixels.chunks(3).zip(b.pixels.chunks(3)).filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > levels)).count()
}

/// Levels of 255 two pixels may differ by and count the same: the
/// rounding of two ways of drawing the same surface.
const DIFFER_LEVELS: u8 = 8;

/// The size of a crop `sheet --auto` chooses: at twice the size, two
/// side by side fit a wide screen.
const AUTO_CROP: [u32; 2] = [600, 400];

/// `n` windows of `AUTO_CROP`, not overlapping, each where the most
/// pixels of two pictures differ, most first; on a grid of 50 pixels.
fn busiest(a: &Rgb, b: &Rgb, n: usize) -> Vec<[u32; 4]> {
    const CELL: u32 = 50;
    let (cols, rows) = (a.width / CELL, a.height / CELL);
    let mut cells = vec![0u32; (cols * rows) as usize];
    for y in 0..rows * CELL {
        for x in 0..cols * CELL {
            let (p, q) = (a.at(x, y), b.at(x, y));
            if p.iter().zip(q.iter()).any(|(s, t)| s.abs_diff(*t) > DIFFER_LEVELS) {
                cells[((y / CELL) * cols + x / CELL) as usize] += 1;
            }
        }
    }
    let (w, h) = (AUTO_CROP[0] / CELL, AUTO_CROP[1] / CELL);
    let mut chosen: Vec<[u32; 4]> = Vec::new();
    for _ in 0..n {
        let mut best: Option<(u32, [u32; 4])> = None;
        for r in 0..=rows.saturating_sub(h) {
            for c in 0..=cols.saturating_sub(w) {
                let window = [c * CELL, r * CELL, AUTO_CROP[0], AUTO_CROP[1]];
                let apart = chosen.iter().all(|o| window[0] + window[2] <= o[0] || o[0] + o[2] <= window[0] || window[1] + window[3] <= o[1] || o[1] + o[3] <= window[1]);
                if !apart {
                    continue;
                }
                let sum: u32 = (r..r + h).flat_map(|rr| (c..c + w).map(move |cc| (rr, cc))).map(|(rr, cc)| cells[(rr * cols + cc) as usize]).sum();
                if best.is_none_or(|(s, _)| sum > s) {
                    best = Some((sum, window));
                }
            }
        }
        match best {
            Some((sum, window)) if sum > 0 => chosen.push(window),
            _ => break,
        }
    }
    chosen
}

/// The contact sheet `sheet` writes.
fn sheet(left: &Path, right: &Path, crops: &[[u32; 4]], auto: usize, out: &Path) -> io::Result<()> {
    let (a, b) = (Rgb::read(left)?, Rgb::read(right)?);
    if (a.width, a.height) != (b.width, b.height) {
        return Err(io::Error::other(format!("{}x{} beside {}x{}", a.width, a.height, b.width, b.height)));
    }
    let chosen = busiest(&a, &b, auto);
    for c in &chosen {
        println!("crop where they differ most: {},{},{},{}", c[0], c[1], c[2], c[3]);
    }
    let crops: Vec<[u32; 4]> = crops.iter().copied().chain(chosen).collect();
    const GAP: u32 = 16;
    let (sa, sb) = (a.smaller(4), b.smaller(4));
    let cuts: Vec<(Rgb, Rgb)> = crops.iter().map(|&c| Ok((a.cut(c, 2)?, b.cut(c, 2)?))).collect::<io::Result<_>>()?;
    let width = cuts.iter().map(|(l, _)| 2 * l.width + GAP).chain([2 * sa.width + GAP]).max().unwrap_or(0) + 2 * GAP;
    let height = 2 * GAP + sa.height + cuts.iter().map(|(l, _)| l.height + GAP).sum::<u32>();
    let mut page = Rgb::blank(width, height, 24);
    page.put(&sa, GAP, GAP);
    page.put(&sb, 2 * GAP + sa.width, GAP);
    let mut y = 2 * GAP + sa.height;
    for (l, r) in &cuts {
        page.put(l, GAP, y);
        page.put(r, 2 * GAP + l.width, y);
        y += l.height + GAP;
    }
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir)?;
    }
    page.write(out)?;
    let total = a.width as usize * a.height as usize;
    let n = differing(&a, &b, DIFFER_LEVELS);
    println!(
        "{}: {n} of {total} pixels ({:.2}%) differ by more than {DIFFER_LEVELS} levels; left {}, right {}",
        out.display(),
        100.0 * n as f64 / total as f64,
        left.display(),
        right.display()
    );
    Ok(())
}

/// Bazel's arguments for the timing, with `extra` (the survey's view).
fn bazel_args(cli: &Cli, extra: &[String]) -> Vec<String> {
    let (package, name) = test(&cli.what);
    let mut args = vec![
        "test".to_string(),
        format!("//{package}:{name}"),
        "--config=mac".into(),
        // A timing is taken now or not at all: never answered from
        // Bazel's cache of test results, which would print the tables of
        // an earlier run as if they were this one's (2026-11-30). As the
        // bench worker's runner does.
        "--nocache_test_results".into(),
        "--test_output=errors".into(),
        "--nozip_undeclared_test_outputs".into(),
        // As long as the Mac may take; the keeper and the Mac's worker
        // hold an action to 3 hours.
        "--test_timeout=10800".into(),
        // Short questions first: the Mac runs one action at a time, and
        // NativeLink takes a higher priority sooner (`priority`,
        // nativelink-util/src/action_messages.rs, v1.9.0). A `time` goes
        // ahead of surveys and the bench; the board's shards go behind
        // everything, so that other checkouts' questions run between
        // them (2026-11-30: seven shards in a row held four checkouts
        // waiting 20 minutes).
        format!("--remote_execution_priority={}", priority(&cli.what)),
    ];
    if let What::Scoreboard { steps } = &cli.what
        && !steps.is_empty()
    {
        args.push(format!("--test_env=EXTRA={}", steps.join("&")));
    }
    if let What::Shot { steps, .. } = &cli.what
        && !steps.is_empty()
    {
        args.push(format!("--test_env=STEPS={}", steps.join(";")));
    }
    // A passing test keeps what it says to itself without this.
    if matches!(cli.what, What::Fit) {
        args.push("--test_arg=--nocapture".into());
    }
    if let What::Bench { scenes } = &cli.what {
        args.push(format!("--test_env=SCENES={scenes}"));
    }
    if let What::Time { views, repeat, seconds, steps, chrome_args } = &cli.what {
        args.push(format!("--test_env=VIEWS={}", views.join(",")));
        args.push(format!("--test_env=REPEAT={repeat}"));
        args.push(format!("--test_env=SECONDS={seconds}"));
        if !steps.is_empty() {
            args.push(format!("--test_env=STEPS={}", steps.join(";")));
        }
        if !chrome_args.is_empty() {
            args.push(format!("--test_env={}={}", browser::EXTRA_ARGS, serde_json::to_string(chrome_args).expect("JSON")));
        }
    }
    if cli.anyway {
        args.push(format!("--test_env={}=1", browser::mac::ANYWAY));
    }
    args.extend(extra.iter().cloned());
    args.extend(cli.bazel_flags.iter().cloned());
    args
}

/// The checkout's commit, and whether it has changes besides.
fn commit(workspace: &Path) -> String {
    let said = |args: &[&str]| {
        Command::new("git").current_dir(workspace).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
    };
    let head = said(&["rev-parse", "--short=8", "HEAD"]);
    let changed = !said(&["status", "--porcelain", "--untracked-files=no"]).is_empty();
    format!("{}{}", if head.is_empty() { "unknown" } else { &head }, if changed { " with uncommitted changes" } else { "" })
}

/// What heads each shard's tables: when it was measured, of which build,
/// from which checkout, and whether the Mac was fit to time; a shard
/// measured before this run began is called stale.
fn heading(log: &str, began: u64, checkout: &str) -> String {
    let measured = log.lines().find_map(|line| line.strip_prefix("measured: "));
    let unix = measured.and_then(|m| m.split_whitespace().next()?.parse::<u64>().ok());
    let build = log.lines().find_map(|line| line.strip_prefix("build: ")).unwrap_or("unknown");
    let faults: Vec<&str> = log
        .lines()
        .filter(|line| line.starts_with("mac conditions"))
        .filter(|line| !line.contains("\"faults\":[]"))
        .collect();
    let when = match (measured, unix) {
        (Some(m), Some(at)) if at >= began => m.split_whitespace().nth(1).unwrap_or(m).to_string(),
        (Some(m), _) => format!("STALE: measured {}, before this run began", m.split_whitespace().nth(1).unwrap_or(m)),
        (None, _) => "not measured (see the test's log)".into(),
    };
    format!(
        "measured {when}; page build {build}; checkout {checkout}; the Mac {}",
        if faults.is_empty() { "fit to time".to_string() } else { format!("NOT fit to time: {}", faults.join(" | ")) }
    )
}

/// A view's query, without its `?`: from gallery/scoreboard.json, or the
/// gallery's scenes as last built (`bazel-bin/gallery/scenes.json`).
fn view_query(workspace: &Path, name: &str) -> io::Result<String> {
    let read = |path: PathBuf| -> Option<serde_json::Value> { serde_json::from_slice(&fs::read(path).ok()?).ok() };
    for file in [workspace.join("gallery/scoreboard.json"), workspace.join("bazel-bin/gallery/scenes.json")] {
        if let Some(found) = read(file)
            .and_then(|set| set["scenes"].as_array()?.iter().find(|scene| scene["name"] == name)?["query"].as_str().map(String::from))
        {
            return Ok(found.trim_start_matches('?').to_string());
        }
    }
    Err(io::Error::other(format!("no view or scene is called {name}: gallery/scoreboard.json, gallery/BUILD.bazel")))
}

/// How long this run's actions waited for the Mac, and what ran there
/// meanwhile, from the keeper's journal: its lines since `began`.
fn queue(began: u64, mine: &str) -> String {
    let journal = PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/state/flightsim/keeper/journal");
    let text = fs::read_to_string(&journal).unwrap_or_default();
    let (mut waits, mut others) = (Vec::new(), std::collections::BTreeMap::<String, usize>::new());
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(at) = words.next().and_then(|w| w.parse::<u64>().ok()) else { continue };
        if at < began || !line.contains(" action mac finished ") {
            continue;
        }
        // `action mac finished <id> exit N queued W s ran R s <target>`
        let target = line.rsplit(' ').next().unwrap_or("?");
        let queued = line.split(" queued ").nth(1).and_then(|rest| rest.split(' ').next()).unwrap_or("?");
        if target == mine {
            waits.push(queued.to_string());
        } else {
            *others.entry(target.to_string()).or_default() += 1;
        }
    }
    format!(
        "the Mac's queue: this run's actions waited {} s for it{}",
        if waits.is_empty() { "?".into() } else { waits.join(", ") },
        if others.is_empty() {
            "; nothing else ran there meanwhile".to_string()
        } else {
            format!("; meanwhile it ran {}", others.iter().map(|(t, n)| format!("{t} ({n})")).collect::<Vec<_>>().join(", "))
        }
    )
}

/// Joins the scoreboard's shards into one table, keeps it, and compares
/// it with the one before.
#[allow(clippy::too_many_arguments)]
fn board(workspace: &Path, package: &str, test: &str, began: u64, checkout: &str, steps: &[String], passed: bool) -> io::Result<()> {
    let logs = workspace.join("bazel-testlogs").join(package).join(test);
    let order: Vec<String> = serde_json::from_slice::<serde_json::Value>(&fs::read(workspace.join("gallery/scoreboard.json"))?)
        .map_err(io::Error::other)?["scenes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|scene| scene["name"].as_str().map(String::from))
        .collect();
    let (mut rows, mut headings, mut build) = (Vec::new(), Vec::new(), String::from("unknown"));
    for shard in shards(&logs) {
        let log = fs::read_to_string(shard.join("test.log")).unwrap_or_default();
        headings.push(heading(&log, began, checkout));
        for line in log.lines().filter(|line| line.contains("the Mac is not fit") || line.contains("panicked")) {
            println!("{}: {line}", shard.file_name().unwrap_or_default().to_string_lossy());
        }
        for file in fs::read_dir(shard.join("test.outputs/perf")).into_iter().flatten().flatten() {
            let report = perf::parse(&fs::read(file.path())?).map_err(io::Error::other)?;
            build = report.build.id.clone().unwrap_or(build);
            rows.extend(report.runs.iter().map(scoreboard::Row::of));
        }
    }
    rows.sort_by_key(|row| order.iter().position(|name| *name == row.view).unwrap_or(usize::MAX));
    let step = steps.join("&");
    let board = scoreboard::Board { measured: browser::mac::utc(began), commit: checkout.to_string(), build, headings, rows, step: step.clone() };
    // A board with a setting is kept apart, never the reference; it is
    // compared with the last plain one.
    let dir = scoreboard::dir();
    let before = scoreboard::previous(&dir);
    let dir = if step.is_empty() { dir } else { dir.with_file_name("scoreboard-steps") };
    if !step.is_empty() {
        println!("TAKEN WITH {step} ON EVERY VIEW: not the reference");
    }
    for heading in &board.headings {
        println!("{heading}");
    }
    if let Some(before) = &before {
        println!("compared with the board of {} at {} (build {})", before.measured, before.commit, before.build);
    }
    print!("{}", scoreboard::table(&board, before.as_ref()));
    let missing: Vec<&String> = order.iter().filter(|name| !board.rows.iter().any(|row| &row.view == *name)).collect();
    if !missing.is_empty() {
        println!("not timed: {}", missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "));
    }
    let untimed: Vec<&str> = board.rows.iter().filter(|row| row.gpu_median_ms.is_none()).map(|row| row.view.as_str()).collect();
    if !untimed.is_empty() {
        println!("not kept: without the GPU's time: {}", untimed.join(", "));
        return Err(io::Error::other("the scoreboard is not whole: views without the GPU's time"));
    }
    if board.rows.is_empty() || headings_stale(&logs, began) {
        println!("not kept: some of it was not measured in this run");
    } else {
        println!("kept: {}", scoreboard::keep(&dir, &board)?.display());
    }
    if !passed || !missing.is_empty() {
        return Err(io::Error::other("the scoreboard is not whole: see above"));
    }
    Ok(())
}

/// A protobuf `Duration` as JSON writes it, "1.250s", in seconds.
fn duration(value: &serde_json::Value) -> f64 {
    value.as_str().and_then(|text| text.trim_end_matches('s').parse().ok()).unwrap_or(0.0)
}

/// Where the seconds of the loop went: building here, then for each of
/// the test's actions what Bazel says of it (`SpawnMetrics` in the
/// execution log: uploading its inputs to the Mac's store, waiting for
/// the Mac, the Mac's worker materialising them, running, fetching the
/// outputs), and within the run what the test says (`lap:` lines: Chrome
/// starting; for each view the page loading, its picture made complete,
/// its frames timed).
fn loop_laps(build_s: f64, test_s: f64, log: &Path, target: &str, logs: &Path) -> String {
    let mut out = format!("the loop: build here {build_s:.1} s (queue and compile); test {test_s:.1} s, of which:\n");
    let text = fs::read_to_string(log).unwrap_or_default();
    // One `SpawnExec` after another, each JSON over several lines.
    for spawn in serde_json::Deserializer::from_str(&text).into_iter::<serde_json::Value>().map_while(Result::ok) {
        if spawn["mnemonic"] != "TestRunner" || spawn["targetLabel"] != target {
            continue;
        }
        let m = &spawn["metrics"];
        out += &format!(
            "  action ({} inputs, {:.2} GB): upload {:.1} s, queue {:.1} s, materialise {:.1} s, run {:.1} s, outputs {:.1} s, total {:.1} s{}\n",
            m["inputFiles"].as_str().unwrap_or("?"),
            m["inputBytes"].as_str().and_then(|b| b.parse::<f64>().ok()).unwrap_or(0.0) / 1e9,
            duration(&m["uploadTime"]),
            duration(&m["queueTime"]),
            duration(&m["setupTime"]),
            duration(&m["executionWallTime"]),
            duration(&m["fetchTime"]) + duration(&m["processOutputsTime"]),
            duration(&m["totalTime"]),
            if spawn["remoteCacheHit"] == true { " (cached!)" } else { "" },
        );
    }
    for shard in shards(logs) {
        for line in fs::read_to_string(shard.join("test.log")).unwrap_or_default().lines() {
            if let Some(lap) = line.strip_prefix("lap: ") {
                out += &format!("  on the Mac: {lap}\n");
            }
        }
    }
    out
}

/// Whether any shard's results are from before `began`: not this run's.
fn headings_stale(logs: &Path, began: u64) -> bool {
    shards(logs).iter().any(|shard| heading(&fs::read_to_string(shard.join("test.log")).unwrap_or_default(), began, "").contains("STALE"))
}

/// The views `time` timed, each beside its last figure on main, with the
/// noise: the spread of its repeats.
#[allow(clippy::too_many_arguments)]
fn timed(workspace: &Path, package: &str, test: &str, began: u64, checkout: &str, views: &[String], chrome_args: &[String], passed: bool) -> io::Result<()> {
    let logs = workspace.join("bazel-testlogs").join(package).join(test);
    let mut runs: Vec<scoreboard::Row> = Vec::new();
    let mut build = String::from("unknown");
    for shard in shards(&logs) {
        let log = fs::read_to_string(shard.join("test.log")).unwrap_or_default();
        println!("{}", heading(&log, began, checkout));
        for line in log.lines().filter(|line| line.contains(": failed after") || line.contains("the Mac is not fit") || line.starts_with("chrome args: ") || line.starts_with("dawn: ")) {
            println!("{line}");
        }
        for file in fs::read_dir(shard.join("test.outputs/perf")).into_iter().flatten().flatten() {
            let report = perf::parse(&fs::read(file.path())?).map_err(io::Error::other)?;
            build = report.build.id.clone().unwrap_or(build);
            runs.extend(report.runs.iter().map(scoreboard::Row::of));
        }
    }
    let main = Command::new("git").current_dir(workspace).args(["rev-parse", "--short=8", "main"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    // Kept apart from the boards, and read with them: main's last figure
    // for a view is from either.
    let dir = scoreboard::dir().with_file_name("time");
    let mut mains = scoreboard::on_commit(&scoreboard::dir(), &main);
    mains.extend(scoreboard::on_commit(&dir, &main));
    mains.sort_by(|a, b| a.measured.cmp(&b.measured));
    println!(
        "{:<22} {:>9} {:>9} {:>7}  {:>14} {:>8}  outside the noise?",
        "view", "gpu ms", "± noise", "fps", "main's gpu ms", "change"
    );
    let mut rows = Vec::new();
    // Views or steps that came back without a timing, or without the GPU's
    // time: the call fails for them rather than print a table with holes
    // (2026-12-01: a call passed with three of its six untimed).
    let mut holes = Vec::new();
    for view in views {
        let Some(row) = runs.iter().find(|row| &row.view == view) else {
            println!("{view:<22} not timed");
            holes.push(format!("{view}: not timed"));
            continue;
        };
        let Some(mean) = row.gpu_median_ms else {
            println!("{view:<22} no GPU time");
            holes.push(format!("{view}: no GPU time"));
            continue;
        };
        // Half the spread of the rounds' medians (of the frame time, as
        // /bench keeps them), at least 1%: what repeating it moves.
        let spread = row.rounds.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - row.rounds.iter().cloned().fold(f64::INFINITY, f64::min);
        let noise = if row.rounds.len() > 1 { spread / 2.0 } else { 0.0 };
        let fps = row.fps();
        let was = mains.iter().rev().find_map(|board| board.rows.iter().find(|row| &row.view == view)?.gpu_median_ms);
        let (main_text, change, outside) = match was {
            Some(was) => {
                let change = mean - was;
                (format!("{was:.1}"), format!("{:+.1}%", 100.0 * change / was), if change.abs() > 2.0 * noise.max(0.01 * was) { "yes" } else { "no" })
            }
            None => ("none kept".into(), "-".into(), "-"),
        };
        // A step beside its view's plain picture: what that part costs.
        let part = view.split_once(' ').and_then(|(plain, _)| runs.iter().find(|row| row.view == plain)?.gpu_median_ms);
        let part = part.map_or(String::new(), |plain| format!("   {:+.1} ms against the plain view", mean - plain));
        println!("{view:<22} {mean:>9.1} {:>9} {fps:>7.1}  {main_text:>14} {change:>8}  {outside}{part}", format!("±{noise:.1}"));
        rows.push(row.clone());
    }
    let board = scoreboard::Board { measured: browser::mac::utc(began), commit: checkout.to_string(), build, headings: vec![], rows, step: String::new() };
    if !holes.is_empty() {
        return Err(io::Error::other(format!("not kept, and not a timing: {}", holes.join("; "))));
    }
    if !chrome_args.is_empty() {
        println!("not kept: TAKEN WITH NON-DEFAULT CHROME SWITCHES ({}): a diagnostic, never a reference", chrome_args.join(" "));
    } else if board.rows.is_empty() || headings_stale(&logs, began) {
        println!("not kept: nothing measured in this run");
    } else {
        println!("kept: {}", scoreboard::keep(&dir, &board)?.display());
    }
    if main.is_empty() || !checkout.starts_with(&main) {
        println!("(main is {main}; this checkout is {checkout}: its figures are kept beside main's, which a run on main records)");
    }
    if !passed {
        return Err(io::Error::other("not every view was timed: see above"));
    }
    Ok(())
}

/// The pictures `shot` took, from the test's outputs into `out`.
#[allow(clippy::too_many_arguments)]
fn shots(workspace: &Path, package: &str, test: &str, began: u64, checkout: &str, view: &str, steps: &[String], out: &Path, crop: Option<[u32; 4]>, passed: bool) -> io::Result<()> {
    let logs = workspace.join("bazel-testlogs").join(package).join(test);
    let log = fs::read_to_string(logs.join("test.log")).unwrap_or_default();
    println!("{}", heading(&log, began, checkout));
    for line in log.lines().filter(|l| l.contains(": the page's flags: ")) {
        println!("{line}");
    }
    if !passed {
        return Err(io::Error::other(format!("no pictures: see {}", logs.join("test.log").display())));
    }
    fs::create_dir_all(out)?;
    let safe = |text: &str| text.chars().map(|c| if c.is_ascii_alphanumeric() || "=-_.,".contains(c) { c } else { '_' }).collect::<String>();
    for (n, step) in std::iter::once(None).chain(steps.iter().map(Some)).enumerate() {
        let taken = logs.join("test.outputs/shots").join(format!("{n}.png"));
        let file = fs::read(&taken).map_err(|e| io::Error::other(format!("{}: {e}", taken.display())))?;
        let name = match step {
            None => safe(view),
            Some(step) => format!("{}@{}", safe(view), safe(step)),
        };
        let path = out.join(format!("{name}.png"));
        fs::write(&path, &file)?;
        println!("{}", path.display());
        if let Some(crop) = crop {
            let path = out.join(format!("{name}-crop.png"));
            fs::write(&path, cropped(&file, crop)?)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}

/// When this run began, seconds since 1970: logs older are not its own.
static RUN_BEGAN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn main() -> std::process::ExitCode {
    // Said as text, not as the error's structure.
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<()> {
    let cli = Cli::parse();
    if let What::Sheet { left, right, crop, auto, out } = &cli.what {
        return sheet(left, right, crop, *auto, out);
    }
    let workspace = workspace()?;
    let (package, test) = test(&cli.what);
    let began = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    RUN_BEGAN.store(began, std::sync::atomic::Ordering::Relaxed);
    let checkout = commit(&workspace);
    // A gallery scene's address is in the gallery's list of scenes,
    // built here first.
    if let What::Survey { scene: Some(name) } | What::Shot { view: name, .. } = &cli.what
        && !board_views(&workspace)?.contains(name)
    {
        let built = Command::new(&cli.bazel).current_dir(&workspace).env_remove("BAZELISK_SKIP_WRAPPER").args(["build", "//gallery:gallery_scenes"]).status()?;
        if !built.success() {
            return Err(io::Error::other("the gallery's list of scenes did not build"));
        }
    }
    let mut extra = match &cli.what {
        What::Survey { scene: Some(scene) } => vec![format!("--test_env=SURVEY_QUERY={}", view_query(&workspace, scene)?)],
        What::Shot { view, .. } => vec![format!("--test_env=QUERY={}", view_query(&workspace, view)?)],
        _ => vec![],
    };
    if let What::Time { views, steps, repeat, seconds, .. } = &cli.what {
        let times = frame_times();
        let s = within(views, steps.len(), *repeat, *seconds, |v| times.get(v).copied()).map_err(io::Error::other)?;
        println!("about {s:.0} s of the Mac by the views' last frame times ({})", views.iter().map(|v| times.get(v).map_or(format!("{v} unknown"), |f| format!("{v} {:.0} ms", f * 1000.0))).collect::<Vec<_>>().join(", "));
        let gallery = gallery_scenes(&fs::read_to_string(workspace.join("gallery/BUILD.bazel"))?);
        let (set, clouds) = set_of(views, &board_views(&workspace)?, &gallery).map_err(io::Error::other)?;
        extra.push(format!("--test_env=SET={set}"));
        // A gallery scene with clouds is given as long as the board's
        // cloud views (gallery/scoreboard_mac_test.rs).
        if clouds {
            extra.push("--test_env=VIEW_LIMIT=300".into());
        }
    }
    // Bazelisk tells what it runs not to run tools/bazel again, and this
    // program was run by what it ran: these are builds of their own, which
    // need tools/bazel for the keeper.
    let bazel = || {
        let mut command = Command::new(&cli.bazel);
        command.current_dir(&workspace).env_remove("BAZELISK_SKIP_WRAPPER");
        command
    };
    // What the test needs is built first, in the machine's queue of
    // builds like any build, and timed apart from the Mac's part.
    let clock = std::time::Instant::now();
    let built = bazel().args(["build", &format!("//{package}:{test}")]).args(&cli.bazel_flags).status()?;
    let build_s = clock.elapsed().as_secs_f64();
    if !built.success() {
        return Err(io::Error::other(format!("{} build //{package}:{test}: {built}", cli.bazel)));
    }
    let log = scoreboard::dir().with_file_name("execution.jsonl");
    let _ = fs::create_dir_all(log.parent().expect("a directory"));
    let clock = std::time::Instant::now();
    let status = bazel()
        .args(bazel_args(&cli, &extra))
        .arg(format!("--execution_log_json_file={}", log.display()))
        .arg("--noexecution_log_sort")
        .status()?;
    let test_s = clock.elapsed().as_secs_f64();
    println!("\n{}", loop_laps(build_s, test_s, &log, &format!("//{package}:{test}"), &workspace.join("bazel-testlogs").join(package).join(test)));
    println!("\n{}", queue(began, &format!("//{package}:{test}")));
    if let What::Scoreboard { steps } = &cli.what {
        println!("the scoreboard is the reference after a merge, run on request; to see what a change bought, `-- time <view>... --step ...`");
        return board(&workspace, package, test, began, &checkout, steps, status.success());
    }
    if matches!(cli.what, What::Fit) {
        let log = fs::read_to_string(workspace.join("bazel-testlogs").join(package).join(test).join("test.log")).unwrap_or_default();
        let Some(line) = log.lines().find_map(|l| l.strip_prefix("mac conditions now: ")) else {
            return Err(io::Error::other(format!("the Mac's conditions were not read: {status}")));
        };
        let conditions: serde_json::Value = serde_json::from_str(line).map_err(io::Error::other)?;
        let faults: Vec<&str> = conditions["faults"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).collect();
        println!("{line}");
        println!("{}", if faults.is_empty() { "the Mac is fit to time".to_string() } else { format!("the Mac is not fit to time: {}", faults.join(", ")) });
        return Ok(());
    }
    if let What::Shot { view, steps, out, crop } = &cli.what {
        return shots(&workspace, package, test, began, &checkout, view, steps, out, *crop, status.success());
    }
    if let What::Time { views, steps, chrome_args, .. } = &cli.what {
        // Each view, then each of its steps, as /bench names them.
        let named: Vec<String> = views.iter().flat_map(|view| std::iter::once(view.clone()).chain(steps.iter().map(move |step| format!("{view} {step}")))).collect();
        return timed(&workspace, package, test, began, &checkout, &named, chrome_args, status.success());
    }
    let logs = workspace.join("bazel-testlogs").join(package).join(test);
    let telemetry = telemetry()?;
    for shard in shards(&logs) {
        let log = fs::read_to_string(shard.join("test.log")).unwrap_or_default();
        println!("\n== {}", shard.strip_prefix(&workspace).unwrap_or(&shard).display());
        println!("{}", heading(&log, began, &checkout));
        for line in said(&log) {
            println!("{line}");
        }
        let outputs = shard.join("test.outputs");
        // The survey's telemetry, and the bench's report in perf/.
        let mut files: Vec<PathBuf> = [outputs.clone(), outputs.join("perf")]
            .iter()
            .flat_map(|dir| fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()))
            .filter(|path| path.is_file())
            .collect();
        files.sort();
        for file in files {
            let name = file.file_name().unwrap_or_default().to_string_lossy().to_string();
            if name.starts_with("survey-") && name.ends_with(".jsonl") {
                println!("\n{name}{}", if cli.anyway { " (taken with --anyway: see the conditions above)" } else { "" });
                let table = Command::new(&telemetry).arg("--survey").arg("--file").arg(&file).output()?;
                print!("{}", String::from_utf8_lossy(&table.stdout));
                eprint!("{}", String::from_utf8_lossy(&table.stderr));
            } else if name.ends_with(".json") {
                println!("\nreport: {}", file.display());
            }
        }
    }
    if !status.success() {
        return Err(io::Error::other(format!("{} test //{package}:{test}: {status}", cli.bazel)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timing_is_never_answered_from_the_cache() {
        for what in [vec!["mac", "survey"], vec!["mac", "bench", "--scenes", "kpao-runway"], vec!["mac", "survey", "--anyway"], vec!["mac", "scoreboard"]] {
            let args = bazel_args(&Cli::parse_from(what.clone()), &[]);
            assert!(args.contains(&"--nocache_test_results".to_string()), "{what:?}: {args:?}");
            assert!(args.contains(&"--config=mac".to_string()), "{what:?}: {args:?}");
            assert!(args.iter().any(|a| a.starts_with("--remote_execution_priority=")), "{what:?}: {args:?}");
        }
    }

    #[test]
    fn a_name_neither_the_boards_nor_the_gallerys_is_refused_at_once() {
        let gallery = gallery_scenes("scene(\n    name = \"kpao-runway\",\n)\n        scene(\n            name = \"pacific-noon-windy\",\n            wind = \"300,25\",\n        ),\n        scene(\n            name = \"kpao-overcast\",\n            clouds = \"OVC009\",\n        ),");
        assert_eq!(gallery, vec![("kpao-runway".into(), false), ("pacific-noon-windy".into(), false), ("kpao-overcast".into(), true)]);
        let board = vec!["kpao-runway".to_string(), "user-1".to_string()];
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(set_of(&names(&["kpao-runway", "user-1"]), &board, &gallery), Ok(("scoreboard", false)));
        assert_eq!(set_of(&names(&["pacific-noon-windy"]), &board, &gallery), Ok(("scenes", false)));
        assert_eq!(set_of(&names(&["kpao-overcast"]), &board, &gallery), Ok(("scenes", true)));
        let unknown = set_of(&names(&["bay-glitter"]), &board, &gallery).unwrap_err();
        assert!(unknown.contains("bay-glitter") && unknown.contains("user-1") && unknown.contains("pacific-noon-windy"), "{unknown}");
        assert!(set_of(&names(&["user-1", "pacific-noon-windy"]), &board, &gallery).unwrap_err().contains("separate calls"));
    }

    #[test]
    fn a_diagnostic_runs_switches_reach_the_test() {
        let args = bazel_args(&Cli::parse_from(["mac", "time", "kpao-runway", "--chrome-arg=--enable-dawn-features=emulate_store_and_msaa_resolve"]), &[]);
        assert!(args.contains(&format!("--test_env={}=[\"--enable-dawn-features=emulate_store_and_msaa_resolve\"]", browser::EXTRA_ARGS)), "{args:?}");
    }

    #[test]
    fn a_board_with_a_setting_applies_it_to_every_view() {
        let args = bazel_args(&Cli::parse_from(["mac", "scoreboard", "--step", "samples=1"]), &[]);
        assert!(args.contains(&"--test_env=EXTRA=samples=1".to_string()), "{args:?}");
        assert!(!bazel_args(&Cli::parse_from(["mac", "scoreboard"]), &[]).iter().any(|a| a.contains("EXTRA")));
    }

    #[test]
    fn a_shot_is_cut_where_asked() {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, 4, 2);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let pixels: Vec<u8> = (0..8u8).flat_map(|n| [n, n, n]).collect();
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
        let cut = cropped(&file, [1, 1, 2, 1]).unwrap();
        let mut reader = png::Decoder::new(io::Cursor::new(cut)).read_info().unwrap();
        let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buffer).unwrap();
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(&buffer[..8], &[5, 5, 5, 255, 6, 6, 6, 255]);
        assert!(cropped(&file, [3, 0, 2, 1]).is_err());
        assert_eq!(crop_of("10,20,300,200"), Ok([10, 20, 300, 200]));
    }

    #[test]
    fn a_sheet_halves_whole_and_doubles_its_cuts() {
        let picture = Rgb { width: 8, height: 4, pixels: (0..32u8).flat_map(|n| [n * 8, 0, 0]).collect() };
        let small = picture.smaller(4);
        assert_eq!((small.width, small.height), (2, 1));
        // The mean of the first four by four: rows 0..4, columns 0..4.
        let mean = (0..4u32).flat_map(|y| (0..4u32).map(move |x| (y * 8 + x) * 8)).sum::<u32>() / 16;
        assert_eq!(small.at(0, 0), [mean as u8, 0, 0]);
        let cut = picture.cut([1, 1, 2, 1], 2).unwrap();
        assert_eq!((cut.width, cut.height), (4, 2));
        assert_eq!(cut.at(0, 1), picture.at(1, 1));
        assert_eq!(cut.at(3, 0), picture.at(2, 1));
        let mut other = Rgb { width: 8, height: 4, pixels: picture.pixels.clone() };
        other.pixels[0] = other.pixels[0].wrapping_add(20);
        assert_eq!(differing(&picture, &other, DIFFER_LEVELS), 1);
    }

    #[test]
    fn a_time_asks_no_more_than_the_budget_holds() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Day views of 20 ms: twelve timings fit.
        assert!(within(&names(&["a", "b", "c"]), 1, 2, 3, |_| Some(0.02)).is_ok());
        // The night call of 2026-12-01: three views a step twice, 139 s.
        let night = estimate(&names(&["a", "b", "c"]), 1, 2, 3, |v| Some(match v { "a" => 0.37, "b" => 0.21, _ => 0.27 }));
        assert!((139.0..200.0).contains(&night), "{night}");
        let refused = within(&names(&["a", "b", "c"]), 1, 2, 3, |_| Some(0.3)).unwrap_err();
        assert!(refused.contains("split"), "{refused}");
    }

    #[test]
    fn short_questions_go_first_and_the_board_last() {
        let of = |args: &[&str]| priority(&Cli::parse_from(args).what);
        assert!(of(&["mac", "time", "kpao-runway"]) > of(&["mac", "survey"]));
        assert!(of(&["mac", "survey"]) > of(&["mac", "scoreboard"]));
        assert_eq!(of(&["mac", "bench"]), of(&["mac", "survey"]));
    }

    #[test]
    fn a_table_says_when_and_of_what_and_calls_an_old_one_stale() {
        let log = "mac conditions at start: {\"faults\":[]}\nmeasured: 1796040996 2026-11-30T12:16:36Z\nbuild: 3ba2bf28\n";
        let fresh = heading(log, 1_796_040_000, "8193c848");
        assert_eq!(fresh, "measured 2026-11-30T12:16:36Z; page build 3ba2bf28; checkout 8193c848; the Mac fit to time");
        let stale = heading(log, 1_796_041_000, "8193c848");
        assert!(stale.starts_with("measured STALE: measured 2026-11-30T12:16:36Z, before this run began"), "{stale}");
        let unfit = heading("mac conditions at start: {\"faults\":[\"in Low Power Mode\"]}\n", 0, "x");
        assert!(unfit.contains("NOT fit to time") && unfit.contains("not measured"), "{unfit}");
    }
}
