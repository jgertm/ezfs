//! Timing the renderer as /bench times it in a browser (web/bench.html):
//! each scene set in the simulator that runs, drawn only when asked for
//! (`driven`) until its picture is complete and settled with its counts
//! published, then 10 frames not timed and `frames` timed, one after
//! another. Each frame is given to the GPU while it still draws the one
//! before, and is followed by a wait only for that one: the GPU always
//! has the next frame, and never more than two are in hand. The same
//! statistics, the same report (`perf::Report`).
//!
//! Step by step (`Bench::step`), so that a window's events are taken
//! between frames; with no window, steps in a loop.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use app::native::{Options, Sim};

use crate::Cli;
use crate::scenes::{self, Scene};

/// Frames drawn before timing starts, and not timed: as /bench's
/// `WARM_UP`.
pub const WARM_UP: u32 = 10;

/// The program's clock, ms.
fn now() -> f64 {
    app::native::now()
}

/// How long to wait between looks at whether the GPU is done. The page
/// looks at the lowest priority it can (`scheduler.postTask`); a
/// native program sleeps, so as not to take the CPU's share of a power
/// budget it shares with the GPU (Steam Deck, Apple silicon).
const LOOK: Duration = Duration::from_micros(200);

/// Waits for the GPU as /bench's `wait` does, and says how: how many
/// looks, and the longest between two, ms.
fn wait(sim: &mut Sim) -> (u32, f64) {
    let (mut count, mut longest) = (0, 0.0f64);
    while sim.busy() {
        let away = now();
        std::thread::sleep(LOOK);
        longest = longest.max(now() - away);
        count += 1;
    }
    (count, longest)
}

/// Rounded as /bench rounds: to the microsecond.
fn rounded(ms: f64) -> f64 {
    (ms * 1000.0).round() / 1000.0
}

/// The step every time is a whole number of, of those a browser might
/// round its timestamps to; None if finer than all, or none: /bench's
/// `quantum`.
pub fn quantum(times: &[f64]) -> Option<f64> {
    if times.is_empty() {
        return None;
    }
    let whole = |t: f64, step: f64| ((t / step).round() * step - t).abs() < 1e-6;
    [1.0, 0.5, 0.1, 0.05, 0.01].into_iter().find(|&step| times.iter().all(|&t| whole(t, step)))
}

/// The median of each name's values, rounded: /bench's `medians`.
fn medians(from: &BTreeMap<String, Vec<f64>>) -> Option<BTreeMap<String, f64>> {
    (!from.is_empty()).then(|| {
        from.iter()
            .map(|(name, all)| {
                let mut sorted = all.clone();
                sorted.sort_by(f64::total_cmp);
                let n = sorted.len();
                (name.clone(), rounded((sorted[(n - 1) / 2] + sorted[n / 2]) / 2.0))
            })
            .collect()
    })
}

fn distribution(samples: &[f64]) -> Option<perf::Distribution> {
    perf::distribution(samples).map(|d| perf::Distribution { median: rounded(d.median), p95: rounded(d.p95), max: rounded(d.max), ..d })
}

/// What a scene's timing gathers, frame by frame.
#[derive(Default)]
struct Timing {
    /// The frame being drawn, from 0, the warm-up's first.
    k: u32,
    /// The frames kept before the timing began: what numbers its GPU
    /// times.
    first: u32,
    cpu: Vec<f64>,
    done: Vec<f64>,
    looks: Vec<(u32, f64)>,
    timed: Vec<f64>,
    by_frame: BTreeMap<u32, f64>,
    passes: BTreeMap<String, Vec<f64>>,
    laps: BTreeMap<String, Vec<f64>>,
    counts: Option<perf::Counts>,
}

enum Phase {
    /// Drawing until the picture is complete and settled, since when ms.
    Settle { since: f64 },
    Time(Box<Timing>),
}

pub struct Bench {
    scenes: Vec<Scene>,
    size: (u32, u32),
    frames: u32,
    timeout: f64,
    /// The scene being timed, and where it is.
    at: usize,
    phase: Phase,
    /// Frames kept since the simulator started, which number its GPU
    /// times.
    kept: u32,
    runs: Vec<perf::Run>,
}

/// What a step did.
pub enum Step {
    Going,
    Done(Vec<perf::Run>),
}

impl Bench {
    /// A bench of `scenes`, the first of which the simulator was started
    /// with (`first_query`).
    pub fn new(scenes: Vec<Scene>, size: (u32, u32), frames: u32, timeout: Duration) -> Bench {
        Bench { scenes, size, frames, timeout: timeout.as_secs_f64() * 1000.0, at: 0, phase: Phase::Settle { since: now() }, kept: 0, runs: Vec::new() }
    }

    /// The query the simulator starts with: the first scene's.
    pub fn first_query(scenes: &[Scene], size: (u32, u32)) -> String {
        scenes::driven(&scenes[0].query, size)
    }

    /// Draws a frame and moves on.
    pub fn step(&mut self, sim: &mut Sim) -> Result<Step, String> {
        let scene = self.scenes[self.at].name.clone();
        match &mut self.phase {
            Phase::Settle { since } => {
                if now() - *since > self.timeout {
                    return Err(format!("{scene}: not complete and settled after {} s", self.timeout / 1000.0));
                }
                let keep = sim.frame();
                self.kept += u32::from(keep);
                if let (true, Some(stats)) = (keep, sim.body("data-stats")) {
                    let counts = serde_json::from_str(&stats).map_err(|e| format!("{scene}: its counts: {e}"))?;
                    eprintln!("flightsim: {scene}: complete after {:.1} s; timing {} frames", (now() - *since) / 1000.0, self.frames);
                    // From here, the wait is for the next frame given.
                    sim.busy();
                    self.phase = Phase::Time(Box::new(Timing { first: self.kept, counts: Some(counts), ..Timing::default() }));
                } else {
                    wait(sim);
                }
                Ok(Step::Going)
            }
            Phase::Time(timing) => {
                let k = timing.k;
                let begun = now();
                let keep = sim.frame();
                let after = now();
                if !keep {
                    return Err(format!("{scene}: the picture changed after {k} frames: not complete and settled"));
                }
                self.kept += 1;
                if k >= WARM_UP {
                    for (name, ms) in sim.cpu_laps() {
                        timing.laps.entry(name.to_string()).or_default().push(ms);
                    }
                }
                let how = wait(sim);
                // The frame before this one is done.
                if k >= WARM_UP {
                    timing.cpu.push(after - begun);
                    timing.done.push(now());
                    timing.looks.push(how);
                }
                // From here, the wait is for this frame.
                sim.busy();
                gather(sim, timing, self.frames);
                timing.k += 1;
                if timing.k < WARM_UP + self.frames {
                    return Ok(Step::Going);
                }
                let mut timing = match std::mem::replace(&mut self.phase, Phase::Settle { since: now() }) {
                    Phase::Time(timing) => timing,
                    Phase::Settle { .. } => unreachable!(),
                };
                timing.looks.push(wait(sim));
                timing.done.push(now());
                // The last frames' times arrive once the GPU has drawn them.
                for _ in 0..20 {
                    if timing.timed.len() >= self.frames as usize || !sim.renderer().times_passes() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                    gather(sim, &mut timing, self.frames);
                }
                let result = measured(&timing, self.frames, sim.renderer().times_passes());
                let gpu = result.gpu_ms.map_or_else(|| "no GPU times".to_string(), |d| format!("GPU {:.2} ms median, {:.2} p95", d.median, d.p95));
                eprintln!("flightsim: {scene}: {gpu}; {:.1} frames a second", 1000.0 / result.throughput_ms.median);
                let size = if self.size == (1280, 720) { perf::Size::Picture } else { perf::Size::Screen };
                self.runs.push(perf::Run { scene, size, result });
                self.at += 1;
                if self.at == self.scenes.len() {
                    return Ok(Step::Done(std::mem::take(&mut self.runs)));
                }
                let next = &self.scenes[self.at];
                sim.set_scene(&scenes::driven(&next.query, self.size)).map_err(|e| format!("{}: {e}", next.name))?;
                Ok(Step::Going)
            }
        }
    }
}

/// Takes the GPU times that have arrived of the frames timed.
fn gather(sim: &mut Sim, timing: &mut Timing, frames: u32) {
    let Some(times) = sim.gpu_times() else { return };
    let from = timing.first + WARM_UP;
    for (n, ms, passes) in times {
        if n >= from && n < from + frames {
            timing.timed.push(ms);
            timing.by_frame.insert(n - from, ms);
            for (name, pass) in passes {
                timing.passes.entry(name.to_string()).or_default().push(pass);
            }
        }
    }
}

/// The scene's result from what its timing gathered: /bench's.
fn measured(timing: &Timing, frames: u32, timed: bool) -> perf::Measured {
    let intervals: Vec<f64> = timing.done.windows(2).map(|w| w[1] - w[0]).collect();
    let worst = (0..intervals.len()).fold(0, |w, i| if intervals[i] > intervals[w] { i } else { w });
    let slowest = (!intervals.is_empty()).then(|| perf::Slowest {
        frame: worst as u32,
        at_ms: rounded(timing.done[worst + 1] - timing.done[0]),
        ms: rounded(intervals[worst]),
        looks: timing.looks[worst + 1].0,
        longest_look_ms: rounded(timing.looks[worst + 1].1),
        gpu_ms: timing.by_frame.get(&(worst as u32)).map(|&ms| rounded(ms)),
        long_task_ms: 0.0,
    });
    perf::Measured {
        counts: timing.counts.clone().expect("counted before the timing began"),
        frames,
        gpu_ms: if timed { distribution(&timing.timed) } else { None },
        throughput_ms: distribution(&intervals).unwrap_or(perf::Distribution { count: 0, median: 0.0, p95: 0.0, max: 0.0 }),
        cpu_ms: distribution(&timing.cpu).unwrap_or(perf::Distribution { count: 0, median: 0.0, p95: 0.0, max: 0.0 }),
        rounds: Vec::new(),
        slowest,
        pass_gpu_ms: medians(&timing.passes),
        cpu_laps_ms: medians(&timing.laps),
    }
}

/// The time now as ISO 8601, UTC, to the millisecond: as a browser's
/// `toISOString`.
pub fn iso8601(ms: f64) -> String {
    let ms = ms as i64;
    let (days, rest) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Civil from days: Howard Hinnant, "chrono-Compatible Low-Level Date
    // Algorithms", days_from_civil's inverse.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (h, m, s, milli) = (rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}.{milli:03}Z")
}

/// The report of a run, as the page's: what the adapter, the graphics
/// API, the driver and the way frames are shown are, in the fields a
/// browser fills with what it says of itself.
pub fn report(sim: &Sim, runs: Vec<perf::Run>, windowed: bool) -> perf::Report {
    let renderer = sim.renderer();
    let info = renderer.adapter_info();
    let (present, format, surface) = renderer.output();
    let backend = renderer.backend();
    let program = format!("flightsim-native {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    let times: Vec<f64> = runs.iter().filter_map(|r| r.result.gpu_ms.map(|d| d.median)).collect();
    let all_times: Vec<f64> = runs.iter().flat_map(|r| r.result.pass_gpu_ms.iter().flat_map(|p| p.values().copied())).chain(times).collect();
    perf::Report {
        time: iso8601(app::native::utc_ms()),
        user_agent: program.clone(),
        browser: format!("none: native, wgpu {} on {backend}", app::native::WGPU_VERSION),
        adapter: Some(perf::Adapter {
            vendor: format!("0x{:04x}", info.vendor),
            architecture: format!("{:?}", info.device_type),
            device: format!("0x{:04x}", info.device),
            description: info.name.clone(),
        }),
        device_pixel_ratio: 1.0,
        host: Some(perf::Host {
            name: program,
            gpu: info.name.clone(),
            driver: format!("{} {}", info.driver, info.driver_info).trim().to_string(),
            browser: format!("wgpu {} on {backend}", app::native::WGPU_VERSION),
            extra: format!(
                "{}; present {present:?}; format {format:?}",
                match (surface, windowed) {
                    (true, true) => "window",
                    (true, false) => "full screen",
                    (false, _) => "no window",
                }
            ),
        }),
        build: perf::Build {
            compilation_mode: app::native::COMPILATION_MODE.into(),
            opt_level: app::native::OPT_LEVEL.into(),
            wasm_opt: None,
            hot_reload: false,
            id: None,
        },
        // Timestamps here are as fine as the GPU's clock, unless every
        // time says otherwise.
        timestamp_quantum_ms: quantum(&all_times),
        runs,
    }
}

/// Writes a report where `out` says: that file if it ends in .json,
/// otherwise a file of its own in that directory. Says where.
pub fn save(report: &perf::Report, out: &Path) -> Result<PathBuf, String> {
    let path = if out.extension().is_some_and(|e| e == "json") {
        out.to_path_buf()
    } else {
        let stamp: String = report.time.chars().filter(char::is_ascii_alphanumeric).collect();
        out.join(format!("native-{}-{stamp}.json", perf::slug(report)))
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(report).map_err(|e| e.to_string())?;
    std::fs::write(&path, json + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// A table of a report's runs, for the terminal.
pub fn table(report: &perf::Report) -> String {
    let mut out = format!(
        "{}\n{}, {}\n{:<28} {:>10} {:>9} {:>9} {:>11} {:>7} {:>8}\n",
        report.user_agent,
        report.adapter.as_ref().map_or("", |a| a.description.as_str()),
        report.host.as_ref().map_or(String::new(), |h| format!("{}; {}", h.driver, h.extra)),
        "scene",
        "GPU ms",
        "p95",
        "max",
        "frame ms",
        "fps",
        "CPU ms"
    );
    for run in &report.runs {
        let r = &run.result;
        let (median, p95, max) = r.gpu_ms.map_or((String::new(), String::new(), String::new()), |d| (format!("{:.2}", d.median), format!("{:.2}", d.p95), format!("{:.2}", d.max)));
        out += &format!(
            "{:<28} {median:>10} {p95:>9} {max:>9} {:>11.2} {:>7.1} {:>8.2}\n",
            run.scene,
            r.throughput_ms.median,
            1000.0 / r.throughput_ms.median,
            r.cpu_ms.median
        );
    }
    out
}

/// The site for a run: opened from the program's.
fn options(root: &Path, size: (u32, u32), target: render::NativeTarget, present: wgpu::PresentMode) -> Result<Options, String> {
    Ok(Options { target, present, size, site: crate::open_site(root)? })
}

/// Times `scenes` with no window.
pub fn headless(cli: &Cli, root: &Path, scenes: &[Scene], out: &Path) -> Result<(), String> {
    let size = cli.size.unwrap_or((1280, 720));
    let options = options(root, size, render::NativeTarget::Offscreen, wgpu::PresentMode::Fifo)?;
    let mut sim = Sim::start(options, &Bench::first_query(scenes, size))?;
    let mut bench = Bench::new(scenes.to_vec(), size, cli.frames, Duration::from_secs(cli.timeout));
    let runs = loop {
        if let Step::Done(runs) = bench.step(&mut sim)? {
            break runs;
        }
    };
    finish(&sim, runs, false, out)
}

/// Writes a run's report and says where, with its table.
pub fn finish(sim: &Sim, runs: Vec<perf::Run>, windowed: bool, out: &Path) -> Result<(), String> {
    let report = report(sim, runs, windowed);
    let path = save(&report, out)?;
    print!("{}", table(&report));
    println!("report: {}", path.display());
    Ok(())
}

/// Draws live frames, reading the actual output after each one. Readback
/// waits for the GPU and affects cadence; the timestamps show that cadence.
pub fn trace(cli: &Cli, root: &Path, query: &str, frames: u32) -> Result<(), String> {
    let size = cli.size.unwrap_or((1280, 720));
    let options = options(root, size, render::NativeTarget::Offscreen, wgpu::PresentMode::Fifo)?;
    let query = if query.starts_with('?') { query.to_string() } else { format!("?{query}") };
    let mut sim = Sim::start(options, &format!("{query}&pixels={}x{}", size.0, size.1))?;
    let info = sim.renderer().adapter_info().clone();
    eprintln!("flightsim: trace {:?}; {} {}; query {query}", info.backend, info.name, info.driver);
    println!("frame,elapsed_ms,ev100,mean_srgb_luma,black_fraction,settled,held,exposure_reading");
    let start = Instant::now();
    for frame in 0..frames {
        let ev = sim.exposure_ev100();
        sim.fly();
        let (_, _, pixels) = sim.renderer().read_picture().ok_or("no picture to read")?;
        let n = pixels.len() as f64 / 4.0;
        let mean = pixels.chunks_exact(4).map(|p| 0.0722 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.2126 * p[2] as f64).sum::<f64>() / (255.0 * n);
        let black = pixels.chunks_exact(4).filter(|p| p[0] <= 1 && p[1] <= 1 && p[2] <= 1).count() as f64 / n;
        let reading = sim.body("data-exposure").unwrap_or_default();
        println!("{frame},{:.3},{ev:.6},{mean:.6},{black:.6},{},{},{}", start.elapsed().as_secs_f64() * 1000.0, sim.body("data-settled").is_some(), sim.exposure_held(), reading);
    }
    Ok(())
}

/// Draws until the picture is complete and settled, and writes it as a
/// PNG.
fn settle_and_write(sim: &mut Sim, timeout: u64, out: &Path) -> Result<(), String> {
    let began = Instant::now();
    while !sim.frame() {
        if began.elapsed() > Duration::from_secs(timeout) {
            return Err(format!("not complete and settled after {timeout} s"));
        }
        wait(sim);
    }
    sim.renderer().poll(true);
    let (width, height, bgra) = sim.renderer().read_picture().ok_or("no picture to read")?;
    let rgba: Vec<u8> = bgra.chunks(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let file = std::fs::File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().and_then(|mut w| w.write_image_data(&rgba)).map_err(|e| format!("{}: {e}", out.display()))?;
    eprintln!("flightsim: {width}x{height} after {:.1} s: {}", began.elapsed().as_secs_f64(), out.display());
    Ok(())
}

/// Draws a scene with no window until its picture is complete and
/// settled, and writes it as a PNG.
pub fn picture(cli: &Cli, root: &Path, query: &str, out: &Path) -> Result<(), String> {
    let size = cli.size.unwrap_or((1280, 720));
    let options = options(root, size, render::NativeTarget::Offscreen, wgpu::PresentMode::Fifo)?;
    let mut sim = Sim::start(options, &scenes::driven(query, size))?;
    settle_and_write(&mut sim, cli.timeout, out)
}

/// Draws scenes one after another in one simulator, as the gallery sets
/// them in one page, each picture to `dir` as <scene>.png.
pub fn pictures(cli: &Cli, root: &Path, scenes: &[Scene], dir: &Path) -> Result<(), String> {
    let size = cli.size.unwrap_or((1280, 720));
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let options = options(root, size, render::NativeTarget::Offscreen, wgpu::PresentMode::Fifo)?;
    let mut sim = Sim::start(options, &scenes::driven(&scenes[0].query, size))?;
    for (n, scene) in scenes.iter().enumerate() {
        if n > 0 {
            sim.set_scene(&scenes::driven(&scene.query, size)).map_err(|e| format!("{}: {e}", scene.name))?;
        }
        settle_and_write(&mut sim, cli.timeout, &dir.join(format!("{}.png", scene.name))).map_err(|e| format!("{}: {e}", scene.name))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_as_fine_as_they_come() {
        assert_eq!(quantum(&[1.2, 3.4]), Some(0.1));
        assert_eq!(quantum(&[1.0, 3.0]), Some(1.0));
        assert_eq!(quantum(&[1.234567]), None);
        assert_eq!(quantum(&[]), None);
    }

    #[test]
    fn the_time_is_as_a_browser_writes_it() {
        assert_eq!(iso8601(0.0), "1970-01-01T00:00:00.000Z");
        // 2026-12-02T10:11:12.345Z
        assert_eq!(iso8601(1_796_206_272_345.0), "2026-12-02T10:11:12.345Z");
        assert_eq!(iso8601(951_782_400_000.0), "2000-02-29T00:00:00.000Z");
    }

    /// A scene timed: what the page's report would hold for frames done
    /// 10 ms apart, each 8 ms on the GPU.
    #[test]
    fn a_timing_reads_as_the_page_s() {
        let timing = Timing {
            done: (0..5).map(|i| 100.0 + 10.0 * i as f64).collect(),
            looks: vec![(1, 0.2); 5],
            cpu: vec![1.0; 4],
            timed: vec![8.0; 4],
            by_frame: (0..4).map(|i| (i, 8.0)).collect(),
            passes: BTreeMap::from([("scene".to_string(), vec![5.0, 6.0, 7.0, 8.0])]),
            counts: Some(serde_json::from_str(COUNTS).unwrap()),
            ..Timing::default()
        };
        let m = measured(&timing, 4, true);
        assert_eq!(m.throughput_ms.median, 10.0);
        assert_eq!(m.gpu_ms.unwrap().p95, 8.0);
        assert_eq!(m.pass_gpu_ms.unwrap()["scene"], 6.5);
        assert_eq!(m.slowest.unwrap().ms, 10.0);
        // And it is a report the server and the tools take.
        let report = perf::Report {
            time: iso8601(0.0),
            user_agent: "x".into(),
            browser: "x".into(),
            adapter: None,
            device_pixel_ratio: 1.0,
            host: None,
            build: perf::Build { compilation_mode: "opt".into(), opt_level: "3".into(), wasm_opt: None, hot_reload: false, id: None },
            timestamp_quantum_ms: None,
            runs: vec![perf::Run { scene: "kpao-runway".into(), size: perf::Size::Screen, result: measured(&timing, 4, true) }],
        };
        let json = serde_json::to_vec(&report).unwrap();
        assert_eq!(perf::parse(&json).unwrap(), report);
        assert!(table(&report).contains("kpao-runway"));
    }

    const COUNTS: &str = r#"{"backend":"Vulkan","width":1280,"height":720,"memory_mib":1,"passes":[],"draws":[],"buildings":{},"terrain":{},"pavement":{},"refused_tiles":0}"#;
}
