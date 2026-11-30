//! Runs the timings on the user's Mac (README, "The Mac worker") and
//! prints what they found, from this machine:
//!
//!     bazelisk run //gallery:mac -- survey
//!     bazelisk run //gallery:mac -- survey --scene downtown-low
//!     bazelisk run //gallery:mac -- scoreboard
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
    Scoreboard,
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

/// Each shard's directory of logs under `bazel-testlogs`, in order.
fn shards(logs: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(logs)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("shard_")))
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
        What::Scoreboard => ("gallery", "scoreboard_mac_test"),
    }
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
    ];
    if let What::Bench { scenes } = &cli.what {
        args.push(format!("--test_env=SCENES={scenes}"));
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
fn board(workspace: &Path, package: &str, test: &str, began: u64, checkout: &str, passed: bool) -> io::Result<()> {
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
    let board = scoreboard::Board { measured: browser::mac::utc(began), commit: checkout.to_string(), build, headings, rows };
    let dir = scoreboard::dir();
    let before = scoreboard::previous(&dir);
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
    if !board.rows.is_empty() {
        println!("kept: {}", scoreboard::keep(&dir, &board)?.display());
    }
    if !passed || !missing.is_empty() {
        return Err(io::Error::other("the scoreboard is not whole: see above"));
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let workspace = workspace()?;
    let (package, test) = test(&cli.what);
    let began = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let checkout = commit(&workspace);
    let extra = match &cli.what {
        What::Survey { scene: Some(scene) } => vec![format!("--test_env=SURVEY_QUERY={}", view_query(&workspace, scene)?)],
        _ => vec![],
    };
    let mut command = Command::new(&cli.bazel);
    // Bazelisk tells what it runs not to run tools/bazel again, and this
    // program was run by what it ran: this is a build of its own, which
    // needs tools/bazel for the keeper.
    command.current_dir(&workspace).env_remove("BAZELISK_SKIP_WRAPPER").args(bazel_args(&cli, &extra));
    let status = command.status()?;
    println!("\n{}", queue(began, &format!("//{package}:{test}")));
    if matches!(cli.what, What::Scoreboard) {
        return board(&workspace, package, test, began, &checkout, status.success());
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
        }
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
