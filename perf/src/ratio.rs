//! Compares two benchmarks of `perf/` scene by scene: see
//! `perf::compare` and README, "Performance".

use std::path::{Path, PathBuf};
use std::{env, fs, io};

use clap::{Parser, ValueEnum};
use perf::compare::{self, Measure};

/// Print how many times longer the second device took than the first
/// over each scene both drew at the same size, and the geometric mean of
/// those ratios.
#[derive(Parser)]
struct Cli {
    /// The first benchmark, a file of perf/: what the ratios are of.
    first: PathBuf,
    /// The second.
    second: PathBuf,
    /// What to compare: the GPU's time from timestamp queries; the
    /// throughput, which a browser without them has as well; or the
    /// page's own time for a frame, which two builds of the page differ in.
    #[arg(long, value_enum, default_value = "gpu")]
    measure: Measured,
}

#[derive(Clone, Copy, ValueEnum)]
enum Measured {
    Gpu,
    Throughput,
    Cpu,
}

/// A path as typed where `bazel run` was run from.
fn typed(path: &Path) -> PathBuf {
    match env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) if path.is_relative() => PathBuf::from(dir).join(path),
        _ => path.to_path_buf(),
    }
}

fn read(path: &Path) -> io::Result<perf::Report> {
    let path = typed(path);
    perf::parse(&fs::read(&path).map_err(|e| io::Error::other(format!("{}: {e}", path.display())))?)
        .map_err(|e| io::Error::other(format!("{}: {e}", path.display())))
}

/// What a report is of, in a line.
fn device(report: &perf::Report) -> String {
    match (&report.host, &report.adapter) {
        (Some(host), _) => format!("{}: {}, driver {}, {}", host.name, host.gpu, host.driver, host.browser),
        (None, Some(a)) => {
            let names: Vec<&str> = [&a.vendor, &a.architecture, &a.device, &a.description]
                .into_iter()
                .map(String::as_str)
                .filter(|s| !s.is_empty())
                .collect();
            format!("{}, {}", names.join(" "), report.browser)
        }
        (None, None) => report.browser.clone(),
    }
}

fn timestamps(report: &perf::Report) -> String {
    let b = &report.build;
    let build = format!(
        "page built {}, opt-level {}, {}, {}",
        b.compilation_mode,
        b.opt_level,
        b.wasm_opt.as_ref().map_or("no wasm-opt".to_string(), |level| format!("wasm-opt {level}")),
        if b.hot_reload { "with hot reload" } else { "as shipped" }
    );
    match report.timestamp_quantum_ms {
        Some(step) => format!("{build}, timestamps rounded to {step} ms"),
        None => format!("{build}, timestamps exact"),
    }
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let (first, second) = (read(&cli.first)?, read(&cli.second)?);
    let measure = match cli.measure {
        Measured::Gpu => Measure::Gpu,
        Measured::Throughput => Measure::Throughput,
        Measured::Cpu => Measure::Cpu,
    };
    println!("first:  {} ({}, {})", cli.first.display(), device(&first), timestamps(&first));
    println!("second: {} ({}, {})", cli.second.display(), device(&second), timestamps(&second));
    let what = match measure {
        Measure::Gpu => "GPU ms (timestamp queries)",
        Measure::Throughput => "throughput ms",
        Measure::Cpu => "page ms (the page's own code for a frame)",
    };
    println!("{what}: median, 95th percentile and longest, and second / first of the medians\n");
    let rows = compare::rows(&first, &second, measure);
    println!(
        "{:<26} {:>10}  {:>20}  {:>20}  {:>7}",
        "scene", "pixels", "first", "second", "ratio"
    );
    let spread = |d: &perf::Distribution| format!("{:.2} {:.2} {:.2}", d.median, d.p95, d.max);
    for row in &rows {
        println!(
            "{:<26} {:>10}  {:>20}  {:>20}  {:>7.2}",
            row.scene,
            format!("{}x{}", row.width, row.height),
            spread(&row.first),
            spread(&row.second),
            row.ratio()
        );
    }
    let mut sizes: Vec<(u32, u32)> = rows.iter().map(|row| (row.width, row.height)).collect();
    sizes.sort();
    sizes.dedup();
    println!();
    for size in &sizes {
        let some: Vec<_> = rows.iter().filter(|row| (row.width, row.height) == *size).cloned().collect();
        if let Some(mean) = compare::geometric_mean(&some) {
            println!("geometric mean at {}x{}: {mean:.2} over {} scenes", size.0, size.1, some.len());
        }
    }
    match compare::geometric_mean(&rows) {
        Some(mean) => println!("geometric mean, all: {mean:.2} over {} runs", rows.len()),
        None => return Err(io::Error::other("no scene was drawn at the same size in both, with the measure in both")),
    }
    Ok(())
}
