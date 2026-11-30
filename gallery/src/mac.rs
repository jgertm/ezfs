//! Runs the timings on the user's Mac (README, "The Mac worker") and
//! prints what they found, from this machine:
//!
//!     bazelisk run //gallery:mac -- survey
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
    Survey,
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
            ["mac conditions", "gpu:", "browser:", "canvas:", "GPU ms", "the Mac is not fit", "panicked", "Error:"]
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

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let workspace = workspace()?;
    let (package, test, extra): (&str, &str, Vec<String>) = match &cli.what {
        What::Survey => ("app", "survey_mac_test", vec![]),
        What::Bench { scenes } => ("gallery", "bench_mac_test", vec![format!("--test_env=SCENES={scenes}")]),
    };
    let mut command = Command::new(&cli.bazel);
    // Bazelisk tells what it runs not to run tools/bazel again, and this
    // program was run by what it ran: this is a build of its own, which
    // needs tools/bazel for the keeper.
    command.current_dir(&workspace).env_remove("BAZELISK_SKIP_WRAPPER");
    command
        .arg("test")
        .arg(format!("//{package}:{test}"))
        .args(["--config=mac", "--test_output=errors", "--nozip_undeclared_test_outputs", "--test_arg=--nocapture"])
        // As long as the Mac may take; the keeper and the Mac's worker
        // hold an action to 3 hours.
        .arg("--test_timeout=10800")
        .args(&extra)
        .args(&cli.bazel_flags);
    if cli.anyway {
        command.arg(format!("--test_env={}=1", browser::mac::ANYWAY));
    }
    let status = command.status()?;
    let logs = workspace.join("bazel-testlogs").join(package).join(test);
    let telemetry = telemetry()?;
    for shard in shards(&logs) {
        let log = fs::read_to_string(shard.join("test.log")).unwrap_or_default();
        println!("\n== {}", shard.strip_prefix(&workspace).unwrap_or(&shard).display());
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
