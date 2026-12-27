//! The native program draws as the page does, on SwiftShader, with no
//! window. The aircraft in the chase view is held to the picture Chrome's
//! WebGPU draws of it in the same build (`//gallery:kpao-runway`); and
//! `--bench` writes a report that the tools read. README, "Native".
//!
//! Not a timing.

#[path = "launch.rs"]
mod launch;

use std::env;
use std::fs;

use launch::{outputs, program, run, runfile, system_has};

/// The scene drawn: the aircraft by day in the chase view. It takes
/// SwiftShader a minute or two.
const SCENE: &str = "kpao-runway";

/// Limits for the fraction of pixels with a channel difference above four levels and for the change in mean channel value.
/// Channel values range from 0 to 255.
/// Allow a larger pixel fraction than `gallery::SAME` because naga and Tint can evaluate sums in different orders.
const MOST_DIFFERING: f64 = 0.02;
const MOST_SHIFT: f64 = 0.5;

/// Decodes a PNG to RGB.
fn rgb(file: &[u8]) -> (u32, Vec<[u8; 3]>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(file)).read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    let samples = info.color_type.samples();
    (info.width, buffer[..info.buffer_size()].chunks_exact(samples).map(|p| [p[0], p[1], p[2]]).collect())
}

/// The share of pixels with a channel more than 4 levels apart, and how
/// far each channel's mean moved: as `gallery::difference`.
fn difference(a: &[u8], b: &[u8]) -> (f64, [f64; 3]) {
    let ((wa, a), (wb, b)) = (rgb(a), rgb(b));
    assert_eq!((wa, a.len()), (wb, b.len()), "the pictures differ in size");
    let n = a.len() as f64;
    let differing = a.iter().zip(&b).filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 4)).count();
    let shift = [0, 1, 2].map(|c| a.iter().zip(&b).map(|(p, q)| q[c] as f64 - p[c] as f64).sum::<f64>() / n);
    (differing as f64 / n, shift)
}

/// What the machine offers to draw with, for whoever reads the log.
fn describe_machine() {
    for dir in ["/etc/vulkan/icd.d", "/usr/share/vulkan/icd.d", "/usr/local/share/vulkan/icd.d"] {
        let found: Vec<String> = fs::read_dir(dir).map(|d| d.filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned())).collect()).unwrap_or_default();
        eprintln!("{dir}: {found:?}");
    }
    for soname in ["libvulkan.so.1", "libudev.so.1", "libEGL.so.1"] {
        eprintln!("{soname}: {}", if system_has(soname) { "the system's" } else { "none" });
    }
    eprintln!("DISPLAY={:?} WAYLAND_DISPLAY={:?}", env::var_os("DISPLAY"), env::var_os("WAYLAND_DISPLAY"));
    // What the program finds, and what the Vulkan loader says of it.
    let found = program().arg("--adapters").env("VK_LOADER_DEBUG", "error,warn,info,driver").output().unwrap();
    eprintln!("--adapters: {}\n{}{}", found.status, String::from_utf8_lossy(&found.stdout), String::from_utf8_lossy(&found.stderr));
}

#[test]
fn draws_the_scene_as_chrome_does() {
    describe_machine();
    let out = outputs();
    run(&["--headless", "--scenes", SCENE, "--pictures", out.to_str().unwrap(), "--timeout", "240"]);
    let drawn = fs::read(out.join(format!("{SCENE}.png"))).unwrap();
    let (share, shift) = difference(&fs::read(runfile("REFERENCE")).unwrap(), &drawn);
    let said = format!("{SCENE}: {:.3}% of pixels differ, the mean moved {:+.3} {:+.3} {:+.3} levels", share * 100.0, shift[0], shift[1], shift[2]);
    eprintln!("{said}");
    assert!(share <= MOST_DIFFERING && shift.iter().all(|s| s.abs() <= MOST_SHIFT), "not drawn as Chrome draws it: {said}");
}

#[test]
fn the_bench_reports() {
    let out = outputs().join("bench.json");
    let table = run(&["--headless", "--bench", "--scenes", "kpao-runway", "--frames", "30", "--out", out.to_str().unwrap(), "--timeout", "240"]);
    println!("{table}");
    let report = perf::parse(&fs::read(&out).unwrap()).unwrap();
    assert_eq!(report.runs.len(), 1);
    let run = &report.runs[0];
    assert_eq!((run.scene.as_str(), run.result.frames), ("kpao-runway", 30));
    assert!(run.result.counts.triangles() > 0);
    assert!(report.adapter.as_ref().is_some_and(|a| !a.description.is_empty()));
}

/// The highest exposure, EV, of the first frames of a round of Air Combat at
/// night from the cockpit, after the few that start from the day's.
fn highest_exposure(fires: bool) -> f64 {
    let fight = if fires { "&fight=4" } else { "" };
    let query = format!("?mode=combat&enemy-fire=off&bare&camera=cockpit&aircraft=bf109&airport=KPAO&runway=31&lat=37.49107&lon=-122.13387&agl=441&heading=278&speed=130&gear=up&date=2026-06-15&time=07:00&buildings=none&roads=off&landmarks=off&detail=0.05&scale=off{fight}");
    let csv = run(&["--headless", "--query", &query, "--size", "320x180", "--trace-frames", "60"]);
    let ev: Vec<f64> = csv.lines().skip(1).map(|line| line.split(',').nth(2).unwrap().parse().unwrap()).collect();
    println!("{}: {ev:.2?}", if fires { "fires" } else { "holds fire" });
    ev[5..].iter().copied().fold(f64::MIN, f64::max)
}

/// A flash and a tracer are drawn brighter as the picture gets darker. The
/// meter must not follow them, or each darkens the picture for the next.
#[test]
fn guns_at_night_do_not_darken_the_picture() {
    let [holds, fires] = [false, true].map(highest_exposure);
    assert!(fires < holds + 1.0, "EV {fires:.2} as it fires, {holds:.2} as it does not");
}

/// Live, stationary night traces: the CSV is kept with the test log.
/// Opt-in: 360 frames, which take SwiftShader over ten minutes.
#[test]
#[ignore]
fn live_night_trace() {
    for (name, extra) in [("baseline", ""), ("held", "&hold-exposure"), ("lights-off", "&lights=off")] {
        let query = format!("?paused&bare&camera=chase&aircraft=pc21&lat=37.7974&lon=-122.3609&agl=225&heading=285&date=2026-06-15&time=07:00&scale=off{extra}");
        let csv = run(&["--headless", "--query", &query, "--size", "640x360", "--trace-frames", "120"]);
        let rows: Vec<_> = csv.lines().collect();
        assert_eq!(rows.len(), 121, "{name}: {csv}");
        println!("{name}:\n{csv}");
    }
}

/// Opt-in diagnostics, kept separate so a repeated timing does not redraw
/// stills or put several cold program starts in one test action. Repeat the
/// timing invocation sequentially, saving each report before the next run.
const VEGETATION_SCENES: &str = "kpao-runway,bay-north,santa-cruz-mountains";

#[test]
#[ignore]
fn profile_regional_vegetation() {
    let report = outputs().join("vegetation.json");
    println!("{}", run(&["--headless", "--bench", "--scenes", VEGETATION_SCENES, "--size", "1280x720", "--frames", "120", "--out", report.to_str().unwrap(), "--timeout", "240"]));
    println!("{}", fs::read_to_string(report).unwrap());
}

#[test]
#[ignore]
fn picture_regional_vegetation() {
    run(&["--headless", "--scenes", VEGETATION_SCENES, "--pictures", outputs().to_str().unwrap(), "--timeout", "240"]);
}
