//! Reads the telemetry the server kept from pages opened with
//! `telemetry` (`telemetry::Record` has the file): the last session, or
//! a file named, as its start and a table by second (`--last`), or as
//! medians and worst cases (`--summary`), or a survey's steps
//! (`--survey`, from a page opened with `?telemetry&survey`).
//!
//!     bazelisk run //tools/telemetry -- --last
//!     bazelisk run //tools/telemetry -- --summary
//!     bazelisk run //tools/telemetry -- --summary --file <file>

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::PathBuf;

use clap::Parser;
use telemetry::{Body, Phase, Record, Second};

#[derive(Parser)]
#[command(about = "Reads the telemetry the server kept from a page opened with ?telemetry")]
struct Args {
    /// The session's start, and a line for each second
    #[arg(long)]
    last: bool,
    /// The medians and the worst of the session's seconds
    #[arg(long)]
    summary: bool,
    /// A survey's steps (`?telemetry&survey`): for each, the medians of
    /// its seconds' GPU frame time, delay from submission to work done,
    /// and frames a second
    #[arg(long)]
    survey: bool,
    /// The targets read with `?telemetry&inspect`, each frame's in the
    /// order they are drawn: per channel the least, most and mean finite
    /// values and the NaNs, infinities and zeros; and the exposure, a line
    /// a second. With --thumbnails, each channel's 8 by 8 means too
    #[arg(long)]
    inspect: bool,
    #[arg(long)]
    thumbnails: bool,
    /// A session's file; by default the newest in --dir
    #[arg(long)]
    file: Option<PathBuf>,
    /// Where the server keeps telemetry
    #[arg(long)]
    dir: Option<PathBuf>,
}

/// The newest session's file in `dir`: the names start with when the
/// session started.
fn newest(dir: &PathBuf) -> Result<PathBuf, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    files.sort();
    files.pop().ok_or(format!("{}: no telemetry yet", dir.display()))
}

/// A session's records, in the order they were sent; a line that is not
/// a record is said and skipped.
fn read(file: &PathBuf) -> Result<Vec<Record>, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    // In the order the page sent them, which the server may have taken
    // otherwise.
    let mut records: Vec<Record> = text
        .lines()
        .enumerate()
        .filter_map(|(n, line)| match Record::from_json(line) {
            Ok(record) => Some(record),
            Err(e) => {
                eprintln!("{}:{}: {e}", file.display(), n + 1);
                None
            }
        })
        .collect();
    records.sort_by_key(|r| r.n);
    Ok(records)
}

fn rate(n: u32, s: &Second) -> f64 {
    if s.seconds > 0.0 { n as f64 / s.seconds } else { 0.0 }
}

/// The page's start as it went, stage by stage, nested as they were,
/// and where it got to.
fn timeline(records: &[Record]) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for record in records {
        let t = record.time / 1000.0;
        match &record.body {
            Body::Boot(boot) => {
                let _ = writeln!(
                    out,
                    "{t:>8.2} s  boot: WebGPU {}, {}, window {}x{}, canvas {}x{} at {}; {}",
                    if boot.webgpu { "there" } else { "missing" },
                    if boot.secure_context { "secure context" } else { "not a secure context" },
                    boot.window[0],
                    boot.window[1],
                    boot.canvas[0],
                    boot.canvas[1],
                    boot.device_pixel_ratio,
                    boot.user_agent
                );
            }
            Body::Stage(stage) => {
                if stage.phase != Phase::Began {
                    depth = depth.saturating_sub(1);
                }
                let indent = "  ".repeat(depth);
                let took = stage.ms.map_or(String::new(), |ms| format!(" {ms:.0} ms"));
                let what = match stage.phase {
                    Phase::Began => "",
                    Phase::Ended => " done",
                    Phase::Failed => " FAILED",
                };
                let detail = if stage.detail.is_empty() { String::new() } else { format!(": {}", stage.detail) };
                let _ = writeln!(out, "{t:>8.2} s  {indent}{}{what}{took}{detail}", stage.name);
                if let Some(a) = &stage.adapter {
                    let _ = writeln!(out, "{:>12}{indent}  adapter: {} {} {} {}; {} features", "", a.vendor, a.architecture, a.device, a.description, a.features.len());
                }
                if stage.phase == Phase::Began {
                    depth += 1;
                }
            }
            Body::End(end) => {
                for m in &end.messages {
                    let _ = writeln!(out, "{t:>8.2} s  STOPPED, {} x{}: {}", m.level, m.count, m.text);
                }
            }
            _ => {}
        }
    }
    let _ = writeln!(out, "{}", match telemetry::stopped(records) {
        Ok(None) => "the start settled".to_string(),
        Ok(Some(at)) => format!("the session ends with the start {at}"),
        Err(why) => format!("the start {why}"),
    });
    out
}

/// The slowest stages of the start, by how long they took.
fn slowest_stages(records: &[Record], n: usize) -> Vec<(String, f64)> {
    let mut took: Vec<(String, f64)> = records
        .iter()
        .filter_map(|r| match &r.body {
            Body::Stage(s) if s.phase != Phase::Began => Some((s.name.clone(), s.ms?)),
            _ => None,
        })
        .filter(|(name, _)| name.starts_with("pipeline "))
        .collect();
    took.sort_by(|a, b| b.1.total_cmp(&a.1));
    took.truncate(n);
    took
}

/// The session's start, as sent, and a line for each second.
fn table(records: &[Record]) -> String {
    let mut out = timeline(records);
    for record in records {
        if let Body::Start(start) = &record.body {
            let _ = writeln!(out, "session {} started {}", record.session, telemetry::file_name(record.started, &record.session).trim_end_matches(".jsonl"));
            let _ = writeln!(out, "{}", serde_json::to_string_pretty(start).unwrap_or_default());
        }
    }
    let _ = writeln!(
        out,
        "{:>5} {:>7} {:>5} {:>5} {:>5} {:>4} {:>3} {:>13} {:>7} {:>7} {:>6} {:>5} {:>5} {:>11} {:>5} {:>8} {:>5}  {}",
        "n", "t s", "fps", "rend", "calls", "held", "fly", "interval ms", "page ms", "gpu ms", "ktris", "draws", "MiB", "tiles", "wait", "height m", "sim", "slowest step"
    );
    for record in records {
        match &record.body {
            Body::Second(s) => {
                let interval = s.interval_ms.map_or("-".into(), |i| format!("{:.0}/{:.0}", i.median, i.worst));
                let gpu = s.gpu.as_ref().and_then(|g| g.get("frame")).map_or("-".into(), |ms| format!("{ms:.1}"));
                let page = s.laps.get("total").map_or("-".into(), |ms| format!("{ms:.1}"));
                let slowest = s.laps.iter().filter(|(name, _)| *name != "total").max_by(|a, b| a.1.total_cmp(b.1)).map_or(String::new(), |(name, ms)| format!("{name} {ms:.1}"));
                let _ = writeln!(
                    out,
                    "{:>5} {:>7.1} {:>5.1} {:>5.1} {:>5} {:>4} {:>3} {:>13} {:>7} {:>7} {:>6.0} {:>5} {:>5.0} {:>11} {:>5} {:>8.0} {:>5.2}  {slowest}",
                    record.n,
                    record.time / 1000.0,
                    rate(s.frames_drawn, s),
                    rate(s.frames_rendered, s),
                    s.calls,
                    s.held_back,
                    s.most_in_flight,
                    interval,
                    page,
                    gpu,
                    s.triangles as f64 / 1000.0,
                    s.draws,
                    s.bytes as f64 / (1 << 20) as f64,
                    format!("{}/{}", s.tiles_loaded, s.tiles_waited_for),
                    s.landmarks_waited_for,
                    s.camera[2],
                    s.sim_rate,
                );
                // The render scale, and how long the frames' work took
                // to be reported done.
                let done = s.submit_to_done_ms.map_or("-".into(), |d| format!("{:.1}/{:.1} ms", d.median, d.worst));
                let _ = writeln!(out, "      scale {:.3}, submitted to done {done}", s.scale);
                // Each kind's fetches started, and those waiting and on
                // the wire at the second's end.
                if !s.fetches.is_empty() {
                    let kinds: Vec<String> = s.fetches.iter().map(|(kind, f)| format!("{kind} {} ({} waiting, {} on the wire)", f.started, f.waiting, f.on_wire)).collect();
                    let _ = writeln!(out, "      fetched: {}", kinds.join(", "));
                }
                for m in &s.messages {
                    let _ = writeln!(out, "      {} x{}: {}", m.level, m.count, m.text);
                }
            }
            Body::End(end) => {
                let _ = writeln!(out, "{:>5} {:>7.1} the page stopped:", record.n, record.time / 1000.0);
                for m in &end.messages {
                    let _ = writeln!(out, "      {} x{}: {}", m.level, m.count, m.text);
                }
            }
            _ => {}
        }
    }
    out
}

/// The median and the worst of some numbers, `worst` saying which end
/// is the worse; "-" for none.
fn median_worst(values: &mut [f64], high_is_worse: bool) -> String {
    if values.is_empty() {
        return "-".into();
    }
    values.sort_by(f64::total_cmp);
    let median = values[values.len() / 2];
    let worst = if high_is_worse { values[values.len() - 1] } else { values[0] };
    format!("median {median:.2}, worst {worst:.2}")
}

/// The medians and the worst of the session's seconds, the steps of a
/// frame and the GPU's passes by their medians, and every message.
fn summary(records: &[Record]) -> String {
    let seconds: Vec<&Second> = records.iter().filter_map(|r| if let Body::Second(s) = &r.body { Some(s) } else { None }).collect();
    let mut out = String::new();
    if let Some(record) = records.first() {
        let _ = writeln!(out, "session {}: {} seconds recorded", record.session, seconds.len());
    }
    if let Some(start) = records.iter().find_map(|r| if let Body::Start(s) = &r.body { Some(s) } else { None }) {
        let adapter = start.adapter.as_ref().map_or("not named".into(), |a| format!("{} {} {} {}", a.vendor, a.architecture, a.device, a.description));
        let _ = writeln!(out, "adapter: {adapter}\nbrowser: {}\ncanvas {}x{} at {} device pixels a CSS pixel; timestamp queries: {}", start.user_agent, start.canvas[0], start.canvas[1], start.device_pixel_ratio, if start.timestamp_query { "yes" } else { "no, so no GPU times" });
    }
    let column = |f: &dyn Fn(&Second) -> Option<f64>| seconds.iter().filter_map(|s| f(s)).collect::<Vec<f64>>();
    let rows: [(&str, Vec<f64>, bool); 8] = [
        ("frames drawn a second", column(&|s| Some(rate(s.frames_drawn, s))), false),
        ("frames rendered a second", column(&|s| Some(rate(s.frames_rendered, s))), false),
        ("calls a second", column(&|s| Some(rate(s.calls, s))), false),
        ("worst interval, ms", column(&|s| s.interval_ms.map(|i| i.worst)), true),
        ("page's time a frame, ms", column(&|s| s.laps.get("total").copied()), true),
        ("GPU's time a frame, ms", column(&|s| s.gpu.as_ref().and_then(|g| g.get("frame").copied())), true),
        ("frames held back a second", column(&|s| Some(rate(s.held_back, s))), true),
        ("simulated over real time", column(&|s| Some(s.sim_rate)), false),
    ];
    for (name, mut values, high_is_worse) in rows {
        let _ = writeln!(out, "{name:>28}: {}", median_worst(&mut values, high_is_worse));
    }
    let medians = |of: &dyn Fn(&Second) -> Option<&BTreeMap<String, f64>>| -> Vec<(String, f64)> {
        let mut by: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for s in &seconds {
            for (name, ms) in of(s).into_iter().flatten() {
                by.entry(name.clone()).or_default().push(*ms);
            }
        }
        let mut out: Vec<(String, f64)> = by
            .into_iter()
            .map(|(name, mut ms)| {
                ms.sort_by(f64::total_cmp);
                (name, ms[ms.len() / 2])
            })
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    };
    let _ = writeln!(out, "start: {}", match telemetry::stopped(records) {
        Ok(None) => "settled".to_string(),
        Ok(Some(at)) => format!("did not finish: the session ends {at}"),
        Err(why) => why,
    });
    let pipelines: Vec<f64> = records.iter().filter_map(|r| match &r.body {
        Body::Stage(s) if s.phase == Phase::Ended && s.name.starts_with("pipeline ") => s.ms,
        _ => None,
    }).collect();
    if !pipelines.is_empty() {
        let _ = writeln!(out, "pipelines: {} made in {:.0} ms; the slowest:", pipelines.len(), pipelines.iter().sum::<f64>());
        for (name, ms) in slowest_stages(records, 5) {
            let _ = writeln!(out, "  {ms:>8.0} ms  {name}");
        }
    }
    let _ = writeln!(out, "the page's steps, median ms a frame:");
    for (name, ms) in medians(&|s| Some(&s.laps)).into_iter().filter(|(name, _)| name != "total").take(12) {
        let _ = writeln!(out, "  {ms:>8.2}  {name}");
    }
    let gpu = medians(&|s| s.gpu.as_ref());
    if !gpu.is_empty() {
        let _ = writeln!(out, "the GPU's passes, median ms a frame:");
        for (name, ms) in gpu.into_iter().filter(|(name, _)| name != "frame").take(12) {
            let _ = writeln!(out, "  {ms:>8.2}  {name}");
        }
    }
    let mut said: BTreeMap<(String, String), u32> = BTreeMap::new();
    for record in records {
        let messages = match &record.body {
            Body::Second(s) => &s.messages,
            Body::End(end) => &end.messages,
            _ => continue,
        };
        for m in messages {
            *said.entry((m.level.clone(), m.text.clone())).or_default() += m.count;
        }
    }
    let _ = writeln!(out, "messages: {}", if said.is_empty() { "none" } else { "" });
    for ((level, text), count) in said {
        let _ = writeln!(out, "  {level} x{count}: {text}");
    }
    out
}

/// The median of some numbers; None for none.
fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    (n > 0).then(|| if n % 2 == 1 { values[n / 2] } else { (values[n / 2 - 1] + values[n / 2]) / 2.0 })
}

/// A survey's steps in the order they were timed, with the medians of
/// their seconds, and each step's GPU time less the plain picture's.
fn survey(records: &[Record]) -> String {
    let mut steps: Vec<(String, Vec<&Second>)> = Vec::new();
    for record in records {
        let Body::Second(s) = &record.body else { continue };
        let Some(label) = &s.survey else { continue };
        match steps.iter_mut().find(|(name, _)| name == label) {
            Some((_, seconds)) => seconds.push(s),
            None => steps.push((label.clone(), vec![s])),
        }
    }
    if steps.is_empty() {
        return "no survey in this session: open the page with ?telemetry&survey\n".into();
    }
    let gpu = |seconds: &[&Second]| median(seconds.iter().filter_map(|s| s.gpu.as_ref()?.get("frame").copied()).collect());
    let done = |seconds: &[&Second]| median(seconds.iter().filter_map(|s| Some(s.submit_to_done_ms?.median)).collect());
    let fps = |seconds: &[&Second]| median(seconds.iter().map(|s| rate(s.frames_drawn, s)).collect());
    let plain = steps.iter().find(|(name, _)| name == "plain").and_then(|(_, s)| gpu(s));
    let show = |v: Option<f64>| v.map_or("-".into(), |v| format!("{v:.1}"));
    let mut out = format!("{:<22} {:>4} {:>9} {:>10} {:>12} {:>6}\n", "step", "s", "gpu ms", "vs plain", "submit-done", "fps");
    for (name, seconds) in &steps {
        let g = gpu(seconds);
        let less = g.zip(plain).map(|(g, p)| format!("{:+.1}", g - p)).unwrap_or("-".into());
        let _ = writeln!(out, "{name:<22} {:>4} {:>9} {less:>10} {:>12} {:>6}", seconds.len(), show(g), show(done(seconds)), show(fps(seconds)));
    }
    out
}

fn inspect(records: &[Record], thumbnails: bool) -> String {
    let mut out = String::new();
    let g = |v: Option<f64>| v.map_or("-".to_string(), |v| format!("{v:.4e}"));
    for r in records {
        let Body::Second(s) = &r.body else { continue };
        if let Some(e) = &s.exposure {
            let reading = e.reading.map_or("no reading".to_string(), |r| {
                format!("picture {:.2} incident {:.2} highlight {:.2} lights {:.2} (log2) at EV {:.2} asks {:.2}", r[0], r[1], r[2], r[3], r[4], r[5])
            });
            let _ = writeln!(
                out,
                "{:>8.1} s  EV {:.3} factor {:.4e}{}{}{} readings {} failed {}  {reading}",
                r.time / 1000.0,
                e.ev100,
                e.factor,
                if e.metered { " metered" } else { "" },
                if e.settled { " settled" } else { "" },
                if e.held { " held" } else { "" },
                e.readings,
                e.failed
            );
        }
        for t in &s.inspected {
            let _ = writeln!(out, "  frame {} exposure {:.4e}  {} ({}, {}x{}x{}){}", t.frame, t.exposure, t.label, t.format, t.size[0], t.size[1], t.size[2], t.failed.as_ref().map_or(String::new(), |f| format!(": {f}")));
            for (i, c) in t.channels.iter().enumerate() {
                let _ = writeln!(out, "      {i}: min {} max {} mean {}  nan {} inf {} zero {}", g(c.min), g(c.max), g(c.mean), c.nan, c.inf, c.zero);
                if thumbnails {
                    for row in c.thumbnail.chunks(8) {
                        let cells: Vec<String> = row.iter().map(|v| v.map_or("    -    ".to_string(), |v| format!("{v:9.2e}"))).collect();
                        let _ = writeln!(out, "         {}", cells.join(" "));
                    }
                }
            }
        }
    }
    out
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let dir = args.dir.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state/ezfs/telemetry"));
    let file = match args.file {
        // `bazel run` starts in the runfiles: a relative path is the
        // caller's.
        Some(file) => std::env::var_os("BUILD_WORKING_DIRECTORY").map_or(file.clone(), |cwd| PathBuf::from(cwd).join(&file)),
        None => newest(&dir)?,
    };
    let records = read(&file)?;
    println!("{}", file.display());
    if args.survey {
        print!("{}", survey(&records));
        return Ok(());
    }
    if args.inspect {
        print!("{}", inspect(&records, args.thumbnails));
        return Ok(());
    }
    if args.last || !args.summary {
        print!("{}", table(&records));
    }
    if args.summary {
        print!("{}", summary(&records));
    }
    Ok(())
}
