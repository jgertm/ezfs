//! The native program draws as the page does: on the GPU worker's
//! NVIDIA card through its Vulkan driver (`--renderer=gpu`, the
//! default), or on SwiftShader here (`--renderer=software`), with no
//! window. Each scene's picture is held to the gallery's gpu reference,
//! drawn by Chrome's WebGPU on the worker; and `--bench` writes a report
//! that the tools read. README, "Native".
//!
//! Not a timing: the worker's times are indicative only, as the page's
//! are there.
//!
//! What the action carries: the program, the site it reads (the
//! gallery's scene list among it), the references of the scenes drawn,
//! and the libraries the program and the GPU's driver load that a bare
//! container may lack, from Chrome's pinned ones: the Vulkan loader,
//! libudev, and the X libraries NVIDIA's driver loads; each used only
//! where the system has none. Nothing else.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The scenes drawn: the aircraft by day in the chase view, the bay
/// from the cockpit, the city at night, and cumulus. SwiftShader draws
/// the first alone: a scene takes it a minute or two, and cumulus more
/// than four.
const SCENES: [&str; 4] = ["kpao-runway", "bay-north", "downtown-san-francisco-night", "south-bay-cumulus"];

fn scenes() -> &'static [&'static str] {
    if env::var("RENDERER").as_deref() == Ok("software") { &SCENES[..1] } else { &SCENES }
}

/// The most of a picture that may differ from Chrome's by more than 4
/// levels in a channel, and the most the mean of a channel may move,
/// levels of 255, on each renderer.
///
/// On the worker's RTX 3060 the program draws what Chrome draws there:
/// the four scenes 0.000%, 0.010%, 0.000% and 0.017% apart, no mean
/// moved by a thousandth of a level (2026-12-02), though its shaders are
/// translated by naga to SPIR-V where Chrome's are by Tint. It is held
/// as the gallery holds a picture to its reference (`gallery::SAME`,
/// `SHIFT`), with five times the share: naga and Tint may order a
/// floating-point sum differently, which the gallery's one Chrome never
/// does.
///
/// SwiftShader is held to the gpu references too, which it was not
/// drawn for: kpao-runway 0.45% apart, its mean 0.07 levels;
/// bay-north 0.15%, downtown-san-francisco-night 0.63%. The software
/// references are not kept up (CLAUDE.md), so are no better a measure.
fn bounds() -> (f64, f64) {
    if env::var("RENDERER").as_deref() == Ok("software") { (0.02, 0.5) } else { (0.001, 0.1) }
}

fn runfile(var: &str) -> PathBuf {
    let path = env::var(var).unwrap_or_else(|_| panic!("{var} is set by the build"));
    PathBuf::from(path)
}

/// Where the test writes what it leaves behind.
fn outputs() -> PathBuf {
    let dir = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map_or_else(env::temp_dir, PathBuf::from);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Whether the system has a library of that name where the dynamic
/// loader looks.
fn system_has(soname: &str) -> bool {
    ["/lib/x86_64-linux-gnu", "/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib"].iter().any(|dir| Path::new(dir).join(soname).exists())
}

/// The program, with what it needs to find the GPU: on SwiftShader,
/// SwiftShader's ICD and Chrome's loader; on the worker, the loader
/// and libudev only where the system lacks them.
fn program() -> Command {
    let mut command = Command::new(runfile("NATIVE"));
    command.current_dir(runfile("SITE"));
    let mut libraries = Vec::new();
    let renderer = env::var("RENDERER").unwrap_or_default();
    if renderer == "software" {
        // Chrome's files, where the loader is: SwiftShader and its ICD.
        let chrome = runfile("VULKAN_LOADER").parent().unwrap().to_path_buf();
        command.env("VK_ICD_FILENAMES", fs::canonicalize(chrome.join("vk_swiftshader_icd.json")).unwrap());
        libraries.push(fs::canonicalize(&chrome).unwrap());
    } else {
        assert!(env::var_os("FLIGHTSIM_GPU_WORKER").is_some(), "the gpu renderer draws only on the GPU worker: build through bazelisk, or add --renderer=software");
        assert_eq!(env::var("FLIGHTSIM_POOL").as_deref().unwrap_or("shared"), "shared", "the native program's test runs on the shared worker only");
        // Each by its soname, which its file may not be called.
        let dir = env::var_os("TEST_TMPDIR").map_or_else(env::temp_dir, PathBuf::from).join("lib");
        fs::create_dir_all(&dir).unwrap();
        for shipped in env::var("LIBRARIES").unwrap().split_whitespace() {
            let bytes = fs::read(shipped).unwrap();
            let elf = goblin::elf::Elf::parse(&bytes).unwrap();
            let soname = elf.soname.unwrap_or_else(|| panic!("{shipped}: no soname")).to_string();
            if !system_has(&soname) {
                // Not among the outputs, which are sent back: a link is
                // not a file.
                let _ = fs::remove_file(dir.join(&soname));
                std::os::unix::fs::symlink(fs::canonicalize(shipped).unwrap(), dir.join(&soname)).unwrap();
                eprintln!("{soname}: the system has none; the shipped one");
            }
        }
        libraries.push(dir);
    }
    if !libraries.is_empty() {
        let paths: Vec<String> = libraries.iter().map(|p| p.display().to_string()).collect();
        command.env("LD_LIBRARY_PATH", paths.join(":"));
    }
    command
}

/// Runs the program, and its standard error if it fails.
fn run(args: &[&str]) -> String {
    let output = program().args(args).output().expect("the program starts");
    let said = String::from_utf8_lossy(&output.stderr).lines().filter(|l| !l.contains("compiling shaders")).collect::<Vec<_>>().join("\n");
    assert!(output.status.success(), "{args:?} failed: {}\n{said}", output.status);
    eprintln!("{said}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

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
    for soname in ["libvulkan.so.1", "libudev.so.1", "libEGL.so.1", "libGLX_nvidia.so.0", "libnvidia-glcore.so.0"] {
        eprintln!("{soname}: {}", if system_has(soname) { "the system's" } else { "none" });
    }
    eprintln!("DISPLAY={:?} WAYLAND_DISPLAY={:?}", env::var_os("DISPLAY"), env::var_os("WAYLAND_DISPLAY"));
    // What the program finds, and what the Vulkan loader says of it.
    let found = program().arg("--adapters").env("VK_LOADER_DEBUG", "error,warn,info,driver").output().unwrap();
    eprintln!("--adapters: {}\n{}{}", found.status, String::from_utf8_lossy(&found.stdout), String::from_utf8_lossy(&found.stderr));
}

#[test]
fn draws_the_gallery_s_scenes_as_chrome_does() {
    describe_machine();
    let references = runfile("REFERENCES");
    let mut failures = Vec::new();
    // Set one after another in one program, as the gallery sets them in
    // one page.
    let out = outputs();
    run(&["--headless", "--scenes", &scenes().join(","), "--pictures", out.to_str().unwrap(), "--timeout", "240"]);
    for &scene in scenes() {
        let drawn = fs::read(out.join(format!("{scene}.png"))).unwrap();
        let reference = fs::read(references.join(format!("{scene}.png"))).unwrap();
        let (share, shift) = difference(&reference, &drawn);
        let said = format!("{scene}: {:.3}% of pixels differ, the mean moved {:+.3} {:+.3} {:+.3} levels", share * 100.0, shift[0], shift[1], shift[2]);
        eprintln!("{said}");
        let (most_differing, most_shift) = bounds();
        if share > most_differing || shift.iter().any(|s| s.abs() > most_shift) {
            failures.push(said);
        }
    }
    assert!(failures.is_empty(), "not drawn as Chrome draws them:\n{}", failures.join("\n"));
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
    // A GPU with timestamp queries times each frame and each pass.
    if env::var("RENDERER").as_deref() == Ok("gpu") {
        let gpu = run.result.gpu_ms.expect("the GPU's times");
        assert_eq!(gpu.count, 30);
        assert!(run.result.pass_gpu_ms.as_ref().is_some_and(|p| !p.is_empty()));
    }
}

/// Live, stationary night traces: the CSV is kept with the test log.
#[test]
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
