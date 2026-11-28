//! Benchmarks the rented GPU worker as `/bench` benchmarks a device,
//! and puts the report in `perf/`: `bazelisk run //gallery:bench_worker`.
//!
//! The benchmark runs as a test on the worker (`bench_worker_test.rs`),
//! where the dev server saves what the page posts, as it saves any
//! device's: the bench worker, which runs one action at a time
//! (`--config=bench`). Every scene three times takes about an hour, so
//! this runs the test for a few scenes at a time, one run after
//! another, each a short action. It keeps each run's report, as the
//! server wrote it, in a directory of parts, and times only the scenes
//! that no part there has: a run that stops goes on where it stopped.
//! Once every scene is timed it joins the parts into one report
//! (`perf::join`), each run as the page measured it and nothing
//! computed again, and writes it to `perf/`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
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

    /// How many times to time every scene: the median is kept.
    #[arg(long, default_value_t = 3)]
    rounds: u32,

    /// The window: the "screen" size the scenes are drawn at, besides
    /// the gallery's.
    #[arg(long, default_value_t = 1920)]
    width: u32,
    #[arg(long, default_value_t = 1080)]
    height: u32,

    /// Time the page built with -c opt (`/?opt`) rather than the page as
    /// this build has it.
    #[arg(long)]
    opt: bool,

    /// Scenes to time in one action on the worker: three, each at both
    /// sizes three times, take about 5 minutes, within the 15 a large
    /// test may take.
    #[arg(long, default_value_t = 3)]
    per_action: usize,

    /// Where the parts are kept, one report each. By default a
    /// directory of ~/.local/state/flightsim/bench_worker/ for the build
    /// and the settings.
    #[arg(long)]
    parts: Option<PathBuf>,

    /// Forget the parts there are and time every scene again.
    #[arg(long)]
    fresh: bool,

    /// Leave perf/ as it is: print where the joined report would go.
    #[arg(long)]
    dry_run: bool,

    /// The Bazel to run the test with.
    #[arg(long, default_value = "bazelisk")]
    bazel: String,
}

/// The gallery's scenes, in their order, from `gallery/scenes.json` in
/// this program's runfiles.
fn gallery_scenes() -> io::Result<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Scene {
        name: String,
    }
    #[derive(serde::Deserialize)]
    struct Scenes {
        scenes: Vec<Scene>,
    }
    let json = fs::read("gallery/scenes.json")?;
    let scenes: Scenes = serde_json::from_slice(&json).map_err(io::Error::other)?;
    Ok(scenes.scenes.into_iter().map(|scene| scene.name).collect())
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

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let workspace = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("run this with `bazel run`"))?;
    let all = gallery_scenes()?;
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
    let (test, build) = if cli.opt { ("bench_worker_opt_test", "opt") } else { ("bench_worker_test", "own") };
    let parts = match &cli.parts {
        Some(dir) => env::var_os("BUILD_WORKING_DIRECTORY").map_or(dir.clone(), |cwd| PathBuf::from(cwd).join(dir)),
        None => {
            let home = env::var_os("HOME").map(PathBuf::from).ok_or_else(|| io::Error::other("no HOME"))?;
            let settings = format!("{build}-f{}-r{}-{}x{}", cli.frames, cli.rounds, cli.width, cli.height);
            home.join(".local/state/flightsim/bench_worker").join(settings)
        }
    };
    if cli.fresh && parts.exists() {
        fs::remove_dir_all(&parts)?;
    }
    fs::create_dir_all(&parts)?;

    loop {
        let timed: BTreeSet<String> = kept_parts(&parts)?
            .iter()
            .flat_map(|(_, report)| report.runs.iter().map(|run| run.scene.clone()))
            .collect();
        let left: Vec<&String> = wanted.iter().filter(|scene| !timed.contains(*scene)).collect();
        if left.is_empty() {
            break;
        }
        let group: Vec<&str> = left.iter().take(cli.per_action.max(1)).map(|s| s.as_str()).collect();
        println!("{} scenes left; timing {} on the worker", left.len(), group.join(", "));
        let tested = Command::new(&cli.bazel)
            .current_dir(&workspace)
            // Bazelisk tells what it runs not to run tools/bazel again,
            // and this program was run by what it ran. This is a test of
            // its own, which needs tools/bazel for the GPU worker.
            .env_remove("BAZELISK_SKIP_WRAPPER")
            .args(["test", "--//gallery:renderer=gpu", "--nocache_test_results", "--test_output=all"])
            // The bench worker, which runs one action at a time: the GPU
            // to itself (README, "The GPU worker", Timing runs).
            .arg("--config=bench")
            // The outputs as files, not a zip: the report is one of them.
            .arg("--nozip_undeclared_test_outputs")
            .arg(format!("--test_env=SCENES={}", group.join(",")))
            .arg(format!("--test_env=FRAMES={}", cli.frames))
            .arg(format!("--test_env=ROUNDS={}", cli.rounds))
            .arg(format!("--test_env=WIDTH={}", cli.width))
            .arg(format!("--test_env=HEIGHT={}", cli.height))
            .arg("--test_arg=--nocapture")
            .arg(format!("//gallery:{test}"))
            .status()?;
        if !tested.success() {
            return Err(io::Error::other(format!(
                "{} test //gallery:{test}: {tested}. The parts timed so far are kept in {}: run this again to go on.",
                cli.bazel,
                parts.display()
            )));
        }
        let outputs = workspace.join(format!("bazel-testlogs/gallery/{test}/test.outputs/perf")).canonicalize()?;
        let files: Vec<PathBuf> = fs::read_dir(&outputs)?.map(|entry| entry.map(|e| e.path())).collect::<io::Result<_>>()?;
        let [file] = files.as_slice() else {
            return Err(io::Error::other(format!("{}: one report expected, found {files:?}", outputs.display())));
        };
        let report = read_report(file)?;
        if report.host.is_none() || file.file_name().is_none_or(|n| n.to_string_lossy() != format!("{}.json", perf::slug(&report))) {
            return Err(io::Error::other(format!("{}: not the worker's report", file.display())));
        }
        fs::copy(file, parts.join(format!("{}.json", group[0])))?;
    }

    let kept = kept_parts(&parts)?;
    for (file, report) in &kept {
        println!("{}: {} runs", file.display(), report.runs.len());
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
