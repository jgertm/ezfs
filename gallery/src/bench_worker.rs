//! Benchmarks the rented GPU worker as `/bench` benchmarks a device,
//! and puts the report in `perf/`: `bazelisk run //gallery:bench_worker`,
//! or, for round after round, built once (`bazelisk build
//! //gallery:bench_worker`) and run as `bazel-bin/gallery/bench_worker`
//! from the checkout, which queues for no build of itself. Either way it
//! builds what the timing needs, the page among it, before each round,
//! and reads the page's build and the scenes from that build.
//!
//! The benchmark runs as a test on the worker (`bench_worker_test.rs`),
//! where the dev server saves what the page posts, as it saves any
//! device's: the bench worker, which runs one action at a time
//! (`--config=bench`). Every scene three times takes about an hour, so
//! the test is sharded, a scene at a size to an action, and this runs it once
//! for every scene still to time, which holds the machine's queue of
//! builds once. It keeps each run's report, as the
//! server wrote it, in a directory of parts, and times only the scenes
//! that no part there has: a run that stops goes on where it stopped.
//! The parts are of one build of the page, by the id stamped into it
//! (`web/stamp.py`), which every report says: a part of another build is
//! never kept, and is thrown away, saying so, where one is found. Parts
//! timed before this run are said to be reused, with when they were
//! timed, and never shown as new timings. A part is of the run asked
//! for: its build, frames, rounds, window, sizes and the settings added
//! to every scene (`--extra`, which the report says, `perf::Host`), of a
//! scene asked for; after the timing, only what this round's shards
//! wrote is taken from Bazel's test logs, which hold every earlier
//! round's too.
//! Once every scene is timed it joins the parts into one report
//! (`perf::join`), each run as the page measured it and nothing
//! computed again, and writes it to `perf/`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;
use std::{env, fs, io};

use clap::Parser;

/// Benchmark the rented GPU worker with /bench and save the report in
/// perf/. Run with `bazel run`.
#[derive(Parser)]
struct Cli {
    /// Only these scenes, by name as in gallery/BUILD.bazel, comma
    /// separated. All of them by default.
    #[arg(long)]
    scenes: Option<String>,

    /// Frames to time of each scene at each size.
    #[arg(long, default_value_t = 300)]
    frames: u32,

    /// How many times to time every scene: the median is kept. One is
    /// enough on the bench worker, which has the GPU to itself: on
    /// 2026-11-28, 24 runs (12 scenes at two sizes) timed three times
    /// each had their three medians within 0.26% of each other (the
    /// median of the 24) and 2.7% at most, and a run's 95th percentile
    /// within 1.05 times its median. A round is the time of a page load,
    /// about 10 s for a scene at a size; each round more is that again.
    #[arg(long, default_value_t = 1)]
    rounds: u32,

    /// The window: the "screen" size the scenes are drawn at, besides
    /// the gallery's.
    #[arg(long, default_value_t = 1920)]
    width: u32,
    #[arg(long, default_value_t = 1080)]
    height: u32,

    /// The sizes to draw at: `picture`, `screen` or both.
    #[arg(long, default_value = "picture,screen")]
    sizes: String,

    /// Settings added to every scene's own: `clouds=&marine=none` times
    /// the scenes without their clouds, so that what the clouds cost is
    /// the difference.
    #[arg(long, default_value = "")]
    extra: String,

    /// Time the page built with -c opt (`/?opt`) rather than the page as
    /// this build has it.
    #[arg(long)]
    opt: bool,

    /// Where the parts are kept, one report each. By default a
    /// directory of ~/.local/state/flightsim/bench_worker/ for the
    /// settings and the page's build.
    #[arg(long)]
    parts: Option<PathBuf>,

    /// Forget the parts there are, and what Bazel's test logs hold of an
    /// earlier run, and time every scene again.
    #[arg(long)]
    fresh: bool,

    /// Leave perf/ as it is: print where the joined report would go.
    #[arg(long)]
    dry_run: bool,

    /// The Bazel to run the test with.
    #[arg(long, default_value = "bazelisk")]
    bazel: String,
}

/// The gallery's scenes, in their order, from `gallery/scenes.json` as
/// the checkout's last build made it (`bin`, its `bazel-bin`).
fn gallery_scenes(bin: &Path) -> io::Result<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Scene {
        name: String,
    }
    #[derive(serde::Deserialize)]
    struct Scenes {
        scenes: Vec<Scene>,
    }
    let json = fs::read(bin.join("gallery/scenes.json"))?;
    let scenes: Scenes = serde_json::from_slice(&json).map_err(io::Error::other)?;
    Ok(scenes.scenes.into_iter().map(|scene| scene.name).collect())
}

/// The id of this build of the page, from `web/build.txt` as the
/// checkout's last build made it: what every report of it says.
fn this_build(bin: &Path) -> io::Result<String> {
    Ok(fs::read_to_string(bin.join("web/build.txt"))?.trim().to_string())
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
        .ok_or_else(|| io::Error::other(format!("{}: in no checkout; run this from one, or with `bazel run`", here.display())))
}

/// The tests of each build, each of 50 shards: room for 250 pairs of a
/// scene and a size, a pair to a shard (gallery/BUILD.bazel).
const PARTS: usize = 5;

/// What a run times, a scene at a size: `<scene>:<size>`.
fn pair(run: &perf::Run) -> String {
    let size = match run.size {
        perf::Size::Picture => "picture",
        perf::Size::Screen => "screen",
    };
    format!("{}:{size}", run.scene)
}

fn read_report(file: &Path) -> io::Result<perf::Report> {
    perf::parse(&fs::read(file)?).map_err(|e| io::Error::other(format!("{}: {e}", file.display())))
}

/// The parts kept so far, in the order of their names.
fn kept_parts(dir: &Path) -> io::Result<Vec<(PathBuf, perf::Report)>> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<io::Result<Vec<_>>>()?
        .into_iter()
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    files.into_iter().map(|file| Ok((file.clone(), read_report(&file)?))).collect()
}

/// Whether a report is of the run asked for: the page's build, the
/// frames, the rounds, the window's size, the sizes, the settings added
/// to every scene, and scenes among `scenes`.
fn of_this_run(report: &perf::Report, cli: &Cli, build: &str, scenes: &[&str]) -> bool {
    let opt = report.build.compilation_mode == "opt";
    let sizes: Vec<&str> = cli.sizes.split(',').collect();
    report.host.as_ref().is_some_and(|host| host.extra == cli.extra)
        && report.build.id.as_deref() == Some(build)
        && opt == cli.opt
        && !report.runs.is_empty()
        && report.runs.iter().all(|run| {
            let r = &run.result;
            let size = match run.size {
                perf::Size::Picture => "picture",
                perf::Size::Screen => "screen",
            };
            let screen = run.size != perf::Size::Screen || (r.counts.width, r.counts.height) == (cli.width, cli.height);
            r.frames == cli.frames && r.rounds.len() == cli.rounds as usize && screen && sizes.contains(&size) && scenes.contains(&run.scene.as_str())
        })
}

/// Copies into `parts` every report a shard of `test` left in Bazel's
/// test logs that is of this run, of `scenes` and of scenes no part has
/// yet, and, with `since`, written then or later: by this round's
/// shards, not an earlier round's, of the same build, that the logs
/// hold as well. Says how many it kept.
fn collect(workspace: &Path, test: &str, parts: &Path, cli: &Cli, build: &str, scenes: &[&str], since: Option<SystemTime>) -> io::Result<usize> {
    let logs = workspace.join(format!("bazel-testlogs/gallery/{test}"));
    let Ok(entries) = fs::read_dir(&logs) else { return Ok(0) };
    // A sharded test's outputs are in a directory for each shard; one
    // run as a single shard, as a part given one pair is, has them in
    // the test's own.
    let mut dirs = vec![logs.clone()];
    for entry in entries {
        dirs.push(entry?.path());
    }
    let mut kept = 0;
    for dir in dirs {
        let outputs = dir.join("test.outputs/perf");
        let Ok(files) = fs::read_dir(&outputs) else { continue };
        for file in files {
            let file = file?.path();
            if let Some(since) = since
                && fs::metadata(&file)?.modified()? < since
            {
                continue;
            }
            // Logs of runs before this format, or of other settings.
            let report = match read_report(&file) {
                Ok(report) => report,
                Err(e) => {
                    println!("passed over, not a report of this format: {e}");
                    continue;
                }
            };
            if file.file_name().is_none_or(|n| n.to_string_lossy() != format!("{}.json", perf::slug(&report))) {
                return Err(io::Error::other(format!("{}: not named as the server names a report", file.display())));
            }
            if report.build.id.as_deref() != Some(build) {
                println!("passed over {}: of build {}, not this one, {build}", file.display(), report.build.id.as_deref().unwrap_or("unknown"));
                continue;
            }
            if !of_this_run(&report, cli, build, scenes) {
                continue;
            }
            let timed: BTreeSet<String> = kept_parts(parts)?
                .iter()
                .flat_map(|(_, part)| part.runs.iter().map(pair))
                .collect();
            if report.runs.iter().any(|run| timed.contains(&pair(run))) {
                continue;
            }
            let Some(first) = report.runs.first() else { continue };
            fs::copy(&file, parts.join(format!("{}.json", pair(first).replace(':', "."))))?;
            kept += 1;
        }
    }
    Ok(kept)
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let workspace = workspace()?;
    let (test, build) = if cli.opt { ("bench_worker_opt", "opt") } else { ("bench_worker", "own") };
    // The tests of the build, each a part of the pairs: BUILD.bazel.
    let tests: Vec<String> = (0..PARTS).map(|part| format!("{test}_{part}_test")).collect();
    let targets: Vec<String> = tests.iter().map(|test| format!("//gallery:{test}")).collect();
    let flags = ["--//gallery:renderer=gpu", "--config=bench"];
    // Bazelisk tells what it runs not to run tools/bazel again, and
    // this program may have been run by what it ran. These are builds of
    // their own, which need tools/bazel for the GPU worker.
    let bazel = || {
        let mut command = Command::new(&cli.bazel);
        command.current_dir(&workspace).env_remove("BAZELISK_SKIP_WRAPPER");
        command
    };
    // Everything the test needs, built here first, in the machine's
    // queue of builds like any build, with the page's build and the
    // scenes, which are read from it: this program, built once, serves
    // for round after round of a page that changes between them.
    let built = bazel()
        .arg("build")
        .args(flags)
        .args(&targets)
        .args(["//web:build.txt", "//gallery:gallery_scenes"])
        .status()?;
    if !built.success() {
        return Err(io::Error::other(format!("{} build {}: {built}", cli.bazel, targets.join(" "))));
    }
    let bin = workspace.join("bazel-bin");
    let all = gallery_scenes(&bin)?;
    let wanted: Vec<String> = match &cli.scenes {
        Some(scenes) => {
            let wanted: Vec<String> = scenes.split(',').map(String::from).collect();
            if let Some(unknown) = wanted.iter().find(|scene| !all.contains(scene)) {
                return Err(io::Error::other(format!("no scene is called {unknown}")));
            }
            wanted
        }
        None => all,
    };
    let build_id = this_build(&bin)?;
    let parts = match &cli.parts {
        Some(dir) => env::var_os("BUILD_WORKING_DIRECTORY").map_or(dir.clone(), |cwd| PathBuf::from(cwd).join(dir)),
        None => {
            let home = env::var_os("HOME").map(PathBuf::from).ok_or_else(|| io::Error::other("no HOME"))?;
            let extra: String = cli.extra.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
            let settings = format!("{build}-f{}-r{}-{}x{}-{}-{extra}", cli.frames, cli.rounds, cli.width, cli.height, cli.sizes.replace(',', "+"));
            home.join(".local/state/flightsim/bench_worker").join(settings).join(&build_id)
        }
    };
    if cli.fresh && parts.exists() {
        fs::remove_dir_all(&parts)?;
    }
    fs::create_dir_all(&parts)?;
    // Parts of another build, found in the directory of this one: put
    // there by hand, or by a tool from before parts were keyed by it.
    for (file, report) in kept_parts(&parts)? {
        if report.build.id.as_deref() != Some(build_id.as_str()) {
            println!(
                "discarded {}: of build {}, not this one, {build_id}",
                file.display(),
                report.build.id.as_deref().unwrap_or("unknown")
            );
            fs::remove_file(&file)?;
        }
    }

    // What an earlier run's shards timed before it stopped, unless the
    // run is to start afresh.
    let asked: Vec<&str> = wanted.iter().map(String::as_str).collect();
    let mut found = 0;
    for test in tests.iter().filter(|_| !cli.fresh) {
        found += collect(&workspace, test, &parts, &cli, &build_id, &asked, None)?;
    }
    if found > 0 {
        println!("{found} parts kept from the test logs of a run of this build that stopped");
    }
    // Every part there is now was timed before this run, by this build.
    let reused: BTreeSet<PathBuf> = kept_parts(&parts)?.into_iter().map(|(file, _)| file).collect();
    let timed: BTreeSet<String> = kept_parts(&parts)?
        .iter()
        .flat_map(|(_, report)| report.runs.iter().map(pair))
        .collect();
    let sizes: Vec<&str> = cli.sizes.split(',').collect();
    let pairs: Vec<String> = wanted.iter().flat_map(|scene| sizes.iter().map(move |size| format!("{scene}:{size}"))).collect();
    let already: Vec<&str> = pairs.iter().map(String::as_str).filter(|pair| timed.contains(*pair)).collect();
    if !already.is_empty() {
        println!(
            "{} scenes at a size already timed by this build ({build_id}) in an earlier run, reused, not timed again: {}",
            already.len(),
            already.join(", ")
        );
    }
    let left: Vec<&str> = pairs.iter().map(String::as_str).filter(|pair| !timed.contains(*pair)).collect();
    if !left.is_empty() {
        let target = targets.join(" ");
        // What the shards write from now on is this round's: the test
        // logs keep every earlier round's beside it. The clock is this
        // machine's, which stamps the files Bazel brings back.
        let started = SystemTime::now();
        println!("{} scenes at a size left; timing them on the bench worker, one to a shard", left.len());
        // Then the timing: one Bazel run for all of them, out of the
        // queue (FLIGHTSIM_NO_QUEUE), which a --config=bench test whose
        // targets are built and whose every action goes to the bench
        // worker may be: it would hold the queue for an hour with
        // nothing to do on this machine. Its shards run one at a time
        // on the bench worker, each its part of SCENES.
        let tested = bazel()
            .env("FLIGHTSIM_NO_QUEUE", "1")
            .arg("test")
            .args(flags)
            .args(["--nocache_test_results", "--test_output=all"])
            // Every shard, whatever another did.
            .arg("--keep_going")
            // As many shards as the larger part has pairs, not the
            // fifty the tests have room for: a shard with no pair still
            // took its turn on the bench worker, and a round of four
            // scenes was a hundred actions and a quarter of an hour.
            .arg(format!("--test_sharding_strategy=forced={}", left.len().div_ceil(targets.len().max(1)).clamp(1, 50)))
            // The outputs as files, not a zip: the reports are of them.
            .arg("--nozip_undeclared_test_outputs")
            .arg(format!("--test_env=PAIRS={}", left.join(",")))
            .arg(format!("--test_env=FRAMES={}", cli.frames))
            .arg(format!("--test_env=ROUNDS={}", cli.rounds))
            .arg(format!("--test_env=WIDTH={}", cli.width))
            .arg(format!("--test_env=HEIGHT={}", cli.height))
            .arg(format!("--test_env=SIZES={}", cli.sizes))
            .arg(format!("--test_env=EXTRA={}", cli.extra))
            .arg("--test_arg=--nocapture")
            .args(&targets)
            .status()?;
        // What every shard that finished saved, whatever the rest did.
        let mut kept = 0;
        for test in &tests {
            kept += collect(&workspace, test, &parts, &cli, &build_id, &asked, Some(started))?;
        }
        println!("{kept} parts kept in {}", parts.display());
        if !tested.success() {
            return Err(io::Error::other(format!(
                "{} test {target}: {tested}. The parts timed are kept in {}: run this again to go on.",
                cli.bazel,
                parts.display()
            )));
        }
    }
    let timed: BTreeSet<String> = kept_parts(&parts)?
        .iter()
        .flat_map(|(_, report)| report.runs.iter().map(pair))
        .collect();
    if let Some(missing) = pairs.iter().find(|pair| !timed.contains(*pair)) {
        return Err(io::Error::other(format!("{missing} was not timed, though every shard passed")));
    }

    // The parts of the scenes asked for: the directory may hold others,
    // timed by an earlier run with the same settings.
    let kept: Vec<(PathBuf, perf::Report)> = kept_parts(&parts)?
        .into_iter()
        .filter(|(_, report)| report.runs.iter().all(|run| asked.contains(&run.scene.as_str())))
        .collect();
    for (file, report) in &kept {
        let when = if reused.contains(file) { format!("reused, timed earlier at {}", report.time) } else { "timed now".to_string() };
        println!("{}: {} runs, {when}", file.display(), report.runs.len());
    }
    let report = perf::join(kept.into_iter().map(|(_, report)| report).collect()).map_err(io::Error::other)?;
    let name = format!("{}.json", perf::slug(&report));
    let target = workspace.join("perf").join(&name);
    if cli.dry_run {
        println!("{} runs, not written: {}", report.runs.len(), target.display());
        return Ok(());
    }
    fs::write(&target, format!("{}\n", serde_json::to_string(&report).map_err(io::Error::other)?))?;
    println!("{} runs: {}", report.runs.len(), target.display());
    Ok(())
}
