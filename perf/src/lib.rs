//! What drawing costs.
//!
//! Two kinds of numbers, and a model between them:
//!
//! - **Counts** (`Counts`): what a frame asked of the GPU. Triangles,
//!   draw calls, the bytes written to render targets, how many times
//!   over each target was shaded and by how large a shader. They are the
//!   same on every machine, so the build can hold them to a budget where
//!   there is no GPU to time anything.
//! - **Timings** (`Report`): what a real GPU took to draw the gallery's
//!   scenes, measured by the page at `/bench` and sent to the dev server,
//!   which keeps one file per graphics adapter in this directory.
//! - **The model** (`model`): fitted to a report, it predicts a device's
//!   GPU time from counts alone, so a scene that would be too slow on the
//!   laptop is caught on a server that draws on the CPU.
//!
//! # The file format
//!
//! `perf/<adapter>.json` is a `Report` as JSON, and so is the body the
//! page posts to `/perf`. Every field is required unless it is an
//! `Option`, and a field that is not listed here is an error: the dev
//! server writes nothing else to disk.
//!
//! ```text
//! { "time": "2026-11-24T10:00:00.000Z",        when the browser finished
//!   "user_agent": "...",
//!   "browser": "Google Chrome 143.0.7499.40",  name and full version
//!   "adapter": { "vendor", "architecture", "device", "description" } | null,
//!   "device_pixel_ratio": 2,
//!   "host": { "name", "gpu", "driver", "browser" } | null,
//!   "build": { "compilation_mode": "opt", "opt_level": "3", "wasm_opt": null, "hot_reload": false },
//!   "timestamp_quantum_ms": 0.1 | null,
//!   "runs": [ {
//!     "scene": "kpao-runway",                  a scene of gallery/BUILD.bazel
//!     "size": "picture" | "screen",            the gallery's size, or the window's
//!     "result": {
//!       "counts": { "backend", "width", "height", "memory_mib",
//!                   "passes": [ { "name", "draw_calls", "triangles",
//!                                 "pixels", "samples", "bytes_written" } ],
//!                   "draws":  [ { "name", "pass", "operations",
//!                                 "texture_reads", "coverage" | null,
//!                                 "march_steps"?, "light_steps"?, "work"? } ] },
//!       "frames": 300,
//!       "gpu_ms":        { "count", "median", "p95", "max" } | null,
//!       "throughput_ms": { ... },
//!       "cpu_ms":        { ... },
//!       "rounds": [ 4.1, 4.0, 4.2 ]
//!     } } ] }
//! ```
//!
//! The fields are described on the types below.

pub mod compare;
pub mod model;

use serde::{Deserialize, Serialize};

/// One pass of a frame: what it drew and what it wrote.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pass {
    /// The pass's name in `render/src/gpu.rs`.
    pub name: String,
    pub draw_calls: u32,
    pub triangles: u64,
    /// Pixels of the pass's colour target.
    pub pixels: u64,
    /// Samples in each of those pixels.
    pub samples: u32,
    /// Bytes of render target the pass writes when every sample of every
    /// target is written once: colour, depth, and the target the colour
    /// is resolved into. What the pass costs in memory traffic before
    /// anything is drawn over anything else.
    pub bytes_written: u64,
}

/// One kind of thing a pass draws, with the fragment shader it runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draw {
    pub name: String,
    /// The name of the pass it is drawn in.
    pub pass: String,
    /// The size of its fragment shader: see `render::shader::fragment_cost`.
    /// A loop's body is in it once.
    pub operations: u32,
    pub texture_reads: u32,
    /// How many times over its pass's target the draw was shaded: 0.4
    /// when it shaded 40% of the samples once, 2 when it shaded all of
    /// them twice. Absent where it was not measured.
    pub coverage: Option<f64>,
    /// For a draw that marches rays, the clouds': how many samples a
    /// pixel of its target took along its ray, and towards the light, on
    /// average. Absent for any other draw and where not measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub march_steps: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_steps: Option<f64>,
    /// What one of its fragments ran on average, in the same operations,
    /// with every trip of every loop counted (`render::DrawStats::work`).
    /// Absent where it was not measured: draws outside the scene's pass,
    /// and records older than the count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<f64>,
    /// The triangles it drew. Absent from counts older than it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub triangles: u64,
}

/// What a frame asked of the GPU and what the renderer holds there. The
/// same on every machine for the same scene at the same size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counts {
    /// The graphics API, as the page names it: "WebGPU".
    pub backend: String,
    /// The canvas, in device pixels.
    pub width: u32,
    pub height: u32,
    /// Render targets and meshes held on the GPU, MiB.
    pub memory_mib: u64,
    /// In the order they run.
    pub passes: Vec<Pass>,
    /// In the order they are drawn.
    pub draws: Vec<Draw>,
    /// The triangles of the ordinary buildings drawn, by the level of
    /// their tiles (`building::lod`). Absent where none are drawn, and
    /// from counts older than it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub buildings: std::collections::BTreeMap<u8, u64>,
    /// Where the terrain's triangles are: by level and stride, by
    /// distance, and on shores (`app::terrain_view::tally`). Absent from
    /// counts older than it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub terrain: std::collections::BTreeMap<String, u64>,
    /// The airports' pavement drawn: chunks and triangles of each
    /// airport's levels, `<airport> <level> chunks` and `<airport>
    /// <level> triangles` (`app::landmarks::Landmarks::pavement_tally`).
    /// Absent where none is drawn, and from counts older than it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub pavement: std::collections::BTreeMap<String, u64>,
    /// Tiles of bridges, buildings and landmarks wanted but left undrawn,
    /// their arenas full (`render::Stats::tiles_refused`). Absent when
    /// none are.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub refused_tiles: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// The name of the pass that draws the world, with four samples a pixel
/// (`samples=4`).
pub const SCENE_PASS: &str = "scene";
/// In the hybrid scene, the default, the passes that draw the world:
/// the solid surfaces with one sample a pixel, what is thin with four
/// over them, and the lights after the composition. All are counted,
/// into one record.
pub const HYBRID_SCENE_PASSES: [&str; 3] = ["scene solid", "scene thin", "scene lights"];

/// Draws of the scene's passes that fill their target, each sample once,
/// whatever is in view (`render::Draw::fills_its_target`): the hybrid's
/// depth prime, which makes the thin pass's depth the solid surfaces'.
/// A cost of a frame like the tone map's, not surfaces drawn over each
/// other: left out of `overdraw`, kept in `fragment_operations`.
pub const FILLING_DRAWS: [&str; 1] = ["depth prime"];

/// Whether a pass is one whose shading is counted: the scene's.
pub fn is_counted_scene(pass: &str) -> bool {
    pass == SCENE_PASS || HYBRID_SCENE_PASSES.contains(&pass)
}

/// What the names of the passes that draw the landmarks' shadow maps
/// begin with, one pass for each cascade: `render::shadow`.
pub const SHADOW_CASCADE: &str = "shadow cascade";

impl Counts {
    pub fn triangles(&self) -> u64 {
        self.passes.iter().map(|pass| pass.triangles).sum()
    }

    pub fn draw_calls(&self) -> u32 {
        self.passes.iter().map(|pass| pass.draw_calls).sum()
    }

    pub fn bytes_written(&self) -> u64 {
        self.passes.iter().map(|pass| pass.bytes_written).sum()
    }

    /// The passes that draw the landmarks' shadow maps.
    fn cascades(&self) -> impl Iterator<Item = &Pass> {
        self.passes.iter().filter(|pass| pass.name.starts_with(SHADOW_CASCADE))
    }

    /// Triangles and draw calls of the landmarks' shadow maps, which are
    /// among `triangles` and `draw_calls` too.
    pub fn shadow_triangles(&self) -> u64 {
        self.cascades().map(|pass| pass.triangles).sum()
    }

    pub fn shadow_draw_calls(&self) -> u32 {
        self.cascades().map(|pass| pass.draw_calls).sum()
    }

    /// How many times over the picture was shaded by the scene's passes
    /// (`is_counted_scene`), which draw the world and are where surfaces
    /// hide each other: 1 when every sample was shaded exactly once. None
    /// where it was not measured. Without the draws that fill their
    /// target (`FILLING_DRAWS`).
    pub fn overdraw(&self) -> Option<f64> {
        self.passes.iter().find(|pass| is_counted_scene(&pass.name))?;
        self.draws
            .iter()
            .filter(|draw| is_counted_scene(&draw.pass) && !FILLING_DRAWS.contains(&draw.name.as_str()))
            .map(|draw| draw.coverage)
            .sum()
    }

    /// Shader operations run per frame: for each draw, the pixels' worth
    /// of its target that it shaded times what a fragment of it ran,
    /// `work`, where that was counted, and the size of its fragment
    /// shader where it was not. A draw with no fragment shader, a
    /// shadow map's, runs none. None where the shading was not measured.
    ///
    /// Shading is counted by sample, so this leaves out what a GPU pays
    /// where several small triangles share a pixel and each runs the
    /// shader for it. It leaves out too the draws into shadow maps,
    /// whose shading is not counted: the aircraft's has no fragment
    /// shader, and the landmarks' a few operations a texel, which only
    /// leave out what the other of their two draws keeps.
    pub fn fragment_operations(&self) -> Option<f64> {
        // Counted only if the scene's pass was.
        self.passes.iter().find(|pass| is_counted_scene(&pass.name))?;
        if self.draws.iter().any(|draw| is_counted_scene(&draw.pass) && draw.coverage.is_none()) {
            return None;
        }
        Some(
            self.draws
                .iter()
                .filter(|draw| draw.operations > 0)
                .filter_map(|draw| {
                    let pass = self.passes.iter().find(|pass| pass.name == draw.pass)?;
                    Some(draw.coverage? * pass.pixels as f64 * draw.work.unwrap_or(draw.operations as f64))
                })
                .sum(),
        )
    }
}

/// How some measurements of one quantity were spread.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Distribution {
    /// How many measurements there were.
    pub count: u32,
    pub median: f64,
    /// The value that 95% of the measurements did not exceed.
    pub p95: f64,
    pub max: f64,
}

/// Summarises measurements; None if there are none. The 95th percentile
/// is by nearest rank: the smallest measurement that at least 95% of
/// them do not exceed.
pub fn distribution(samples: &[f64]) -> Option<Distribution> {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let max = *sorted.last()?;
    Some(Distribution {
        count: n as u32,
        median: (sorted[(n - 1) / 2] + sorted[n / 2]) / 2.0,
        p95: sorted[(n * 95).div_ceil(100).max(1) - 1],
        max,
    })
}

/// What the page measured while it drew one scene over and over with
/// the flight frozen, frame after frame as fast as the GPU took them:
/// no frame waited for the display (`web/bench.html`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measured {
    pub counts: Counts,
    /// How many frames were timed, after those left out to warm up.
    pub frames: u32,
    /// The GPU's time for each frame, ms: from WebGPU's timestamp
    /// queries, the start of the frame's first pass to the end of its
    /// last (`render::Stats::gpu_ms`). None where the browser has none,
    /// WebGPU without `timestamp-query`. `Report::timestamp_quantum_ms`
    /// says whether the browser rounded them.
    pub gpu_ms: Option<Distribution>,
    /// The time from one frame's work being done on the GPU to the
    /// next's, ms, with the next frame already given to the GPU when the
    /// one before it is done (`queue.onSubmittedWorkDone`): what the
    /// device draws in a second, uncapped, is 1000 over it. Every
    /// browser with WebGPU has it. It is the GPU's time where the GPU is
    /// slower than the page, and the page's where the page is slower.
    pub throughput_ms: Distribution,
    /// The time the page's own code took to prepare and submit a frame,
    /// ms (`flightsimFrame`).
    pub cpu_ms: Distribution,
    /// Each round's median, ms, of `gpu_ms` or, where there is none, of
    /// `throughput_ms`, in the order they ran: the scene is timed once
    /// in each round, and this result is of the round whose median is
    /// the median of these.
    pub rounds: Vec<f64>,
    /// The frame of `throughput_ms`'s longest: what to look at when it is
    /// far from the rest. Absent from reports older than it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slowest: Option<Slowest>,
    /// The median GPU time of each pass that ran, ms, over the frames
    /// timed, by the pass's name (`render::gpu::PASSES`): where a frame's
    /// time goes. Absent from reports older than it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass_gpu_ms: Option<std::collections::BTreeMap<String, f64>>,
    /// The median time of each step of the page's own work in a frame,
    /// ms, over the frames timed (`flightsimCpuLaps`): where `cpu_ms`
    /// goes. The renderer's steps are `render: ...`, and are within
    /// `render: view`. Absent from reports older than it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_laps_ms: Option<std::collections::BTreeMap<String, f64>>,
}

/// The frame that took longest from the one before it being done on the
/// GPU to it being done, and how the page waited for it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slowest {
    /// Its place among the frames timed, from 0.
    pub frame: u32,
    /// When it was done, ms from the first timed frame's start.
    pub at_ms: f64,
    /// How long it took, ms: `throughput_ms.max`.
    pub ms: f64,
    /// How many times the page looked whether it was done before it was,
    /// and the longest it was away between two looks, ms. Many looks:
    /// its work was done late. One long absence: the page was not let
    /// back to look.
    pub looks: u32,
    pub longest_look_ms: f64,
    /// The GPU's time for the frame itself, ms, where it was timed.
    pub gpu_ms: Option<f64>,
    /// Of `ms`, the time the page's thread spent in long tasks (50 ms or
    /// more, `PerformanceObserver` "longtask"): busy, where it is most of
    /// it. 0 where the browser does not report them.
    #[serde(default)]
    pub long_task_ms: f64,
}

impl Measured {
    /// The median frame: the GPU's time where it was measured, the
    /// throughput where it was not.
    pub fn median_ms(&self) -> f64 {
        self.gpu_ms.unwrap_or(self.throughput_ms).median
    }
}

/// The size a scene was drawn at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    /// The size of the gallery's pictures, whatever the window: the same
    /// counts as the gallery's records.
    Picture,
    /// The size of the browser's window: what flying costs there.
    Screen,
}

/// One scene drawn at one size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    /// The scene's name in `gallery/BUILD.bazel`.
    pub scene: String,
    pub size: Size,
    pub result: Measured,
}

/// The graphics adapter as WebGPU describes it (`GPUAdapterInfo`). Any
/// of these may be empty: browsers say as little as they like.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Adapter {
    pub vendor: String,
    pub architecture: String,
    pub device: String,
    pub description: String,
}

/// Where the benchmark ran, as the tool that ran it there says, for a
/// machine whose browser cannot say it of itself: the rented GPU worker
/// (`gallery/bench_worker_test.rs`). Absent for a device whose own
/// browser opened `/bench`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Host {
    /// What the machine is: "rented GPU worker (vast.ai)".
    pub name: String,
    /// The GPU and its driver as Chrome names them (`chrome://gpu`).
    pub gpu: String,
    pub driver: String,
    /// The browser and its version, as it gives them over DevTools.
    pub browser: String,
    /// The settings the tool added to every scene's own (`extra` of
    /// `/bench`): what the parts of one timing run share, and parts of
    /// another do not (`gallery/src/bench_worker.rs`). Empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub extra: String,
}

/// The build of the page that was timed, as the page says of itself
/// (`data-build`, from //app:app_wasm).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// Bazel's: "fastbuild", the default; "opt", which `?opt` loads
    /// from `//server:opt`.
    pub compilation_mode: String,
    /// Rust's `-C opt-level` for the page's crates.
    pub opt_level: String,
    /// The level wasm-opt was run at on the page's wasm. None: it is not
    /// run.
    pub wasm_opt: Option<String>,
    /// Whether the page is the dev server's, with hot reload and naga
    /// (`tools/ibazel run //server`), or as shipped (`app/reload.bzl`).
    pub hot_reload: bool,
    /// The build's id, stamped into the page (`web/stamp.py`): its code
    /// and its data. None in a report from before it was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// A benchmark of one device: the gallery's scenes, timed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    /// When the benchmark finished, as the browser's clock had it:
    /// ISO 8601, UTC.
    pub time: String,
    pub user_agent: String,
    /// The browser's name and full version, where it says them
    /// (`navigator.userAgentData`), which the user agent no longer does;
    /// the user agent otherwise.
    pub browser: String,
    /// None where the browser would not say.
    pub adapter: Option<Adapter>,
    /// Device pixels per CSS pixel.
    pub device_pixel_ratio: f64,
    pub host: Option<Host>,
    pub build: Build,
    /// The step that every GPU time of the report is a whole number of,
    /// ms, where they all are of one of 1, 0.5, 0.1, 0.05 or 0.01 ms, as
    /// the page found (`quantum` in `web/bench.html`): 0.1 where
    /// the browser rounded its timestamps to 100 µs, as Chrome does
    /// without its WebGPU developer features. None where the times are
    /// as fine as the GPU's clock, or where there are none.
    pub timestamp_quantum_ms: Option<f64>,
    pub runs: Vec<Run>,
}

/// The largest report that is read, bytes. One with every scene at both
/// sizes is about 30 kB.
pub const MAX_BYTES: usize = 1 << 20;

/// The most runs a report may hold.
pub const MAX_RUNS: usize = 1000;

/// Reads a report, refusing anything that is not exactly one.
pub fn parse(json: &[u8]) -> Result<Report, String> {
    if json.len() > MAX_BYTES {
        return Err(format!("a report is at most {MAX_BYTES} bytes"));
    }
    let report: Report = serde_json::from_slice(json).map_err(|e| format!("not a report: {e}"))?;
    if report.runs.len() > MAX_RUNS {
        return Err(format!("a report has at most {MAX_RUNS} runs"));
    }
    Ok(report)
}

/// One report of the parts of one benchmark, each of other scenes of
/// the same device, browser and build: the GPU worker's, timed in
/// shards (`gallery/bench_worker_test.rs`). The runs in the order of
/// the parts, the time the last part's, the timestamps' step the one
/// they all had.
pub fn join(parts: Vec<Report>) -> Result<Report, String> {
    let mut parts = parts.into_iter();
    let mut whole = parts.next().ok_or("no report to join")?;
    for part in parts {
        let same = (&part.user_agent, &part.browser, &part.adapter, &part.host, &part.build, part.device_pixel_ratio)
            == (&whole.user_agent, &whole.browser, &whole.adapter, &whole.host, &whole.build, whole.device_pixel_ratio);
        if !same {
            return Err(format!("parts of different benchmarks: {} and {}", slug(&whole), slug(&part)));
        }
        if part.timestamp_quantum_ms != whole.timestamp_quantum_ms {
            return Err("parts whose timestamps were rounded differently".into());
        }
        if part.runs.iter().any(|run| whole.runs.iter().any(|other| other.scene == run.scene && other.size == run.size)) {
            return Err("parts that timed the same scene".into());
        }
        whole.time = whole.time.max(part.time);
        whole.runs.extend(part.runs);
    }
    Ok(whole)
}

/// The longest name `slug` gives, characters.
const SLUG_LENGTH: usize = 80;

/// A file name for a device's report, from what its adapter says about
/// itself: lower-case letters, digits and single hyphens, nothing else,
/// so that it names a file in one directory whatever the browser sent.
pub fn slug(report: &Report) -> String {
    // A host that is named is named first: its adapter is a GPU that a
    // device of one's own may have too.
    let adapter = report.adapter.iter().flat_map(|a| [&a.vendor, &a.architecture, &a.device, &a.description]);
    let fields: Vec<&String> = report.host.iter().map(|host| &host.name).chain(adapter).collect();
    let words: Vec<&str> = fields
        .into_iter()
        .flat_map(|field| field.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|word| !word.is_empty())
        .collect();
    let mut name = words.join("-").to_ascii_lowercase();
    name.truncate(SLUG_LENGTH);
    let name = name.trim_end_matches('-');
    let name = if name.is_empty() { "unknown" } else { name };
    // One file for each build of the page on a device.
    let mode: String = report.build.compilation_mode.chars().filter(char::is_ascii_alphanumeric).collect();
    let reload = if report.build.hot_reload { "-reload" } else { "" };
    format!("{name}-{}{reload}", if mode.is_empty() { "unknown" } else { &mode })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Counts like the renderer's, with the scene pass shaded
    /// `coverage` times over by a shader of 100 operations.
    pub fn counts(triangles: u64, draw_calls: u32, pixels: u64, coverage: Option<f64>) -> Counts {
        Counts {
            backend: "WebGPU".into(),
            width: pixels as u32,
            height: 1,
            memory_mib: 200,
            passes: vec![
                Pass {
                    name: "scene".into(),
                    draw_calls,
                    triangles,
                    pixels,
                    samples: 4,
                    bytes_written: pixels * 56,
                },
                Pass {
                    name: "tonemap".into(),
                    draw_calls: 1,
                    triangles: 1,
                    pixels,
                    samples: 1,
                    bytes_written: pixels * 4,
                },
            ],
            draws: vec![
                Draw {
                    name: "terrain".into(),
                    pass: "scene".into(),
                    operations: 100,
                    texture_reads: 0,
                    coverage,
                    march_steps: None,
                    light_steps: None,
                    work: None,
                    triangles: 0,
                },
                Draw {
                    name: "tonemap".into(),
                    pass: "tonemap".into(),
                    operations: 20,
                    texture_reads: 1,
                    coverage: Some(1.0),
                    march_steps: None,
                    light_steps: None,
                    work: None,
                    triangles: 0,
                },
            ],
            buildings: Default::default(),
            terrain: Default::default(),
            pavement: Default::default(),
            refused_tiles: 0,
        }
    }

    fn spread(value: f64) -> Distribution {
        distribution(&[value]).unwrap()
    }

    pub fn run(scene: &str, size: Size, counts: Counts, gpu_ms: Option<f64>) -> Run {
        Run {
            scene: scene.into(),
            size,
            result: Measured {
                counts,
                frames: 1,
                gpu_ms: gpu_ms.map(spread),
                throughput_ms: spread(gpu_ms.unwrap_or(16.7)),
                cpu_ms: spread(1.0),
                rounds: vec![gpu_ms.unwrap_or(16.7)],
                slowest: None,
                pass_gpu_ms: None,
                cpu_laps_ms: None,
            },
        }
    }

    pub fn report(adapter: Option<Adapter>, runs: Vec<Run>) -> Report {
        Report {
            time: "2026-11-24T10:00:00.000Z".into(),
            user_agent: "test".into(),
            browser: "test".into(),
            adapter,
            device_pixel_ratio: 2.0,
            host: None,
            build: build("opt"),
            timestamp_quantum_ms: None,
            runs,
        }
    }

    pub fn build(mode: &str) -> Build {
        Build { compilation_mode: mode.into(), opt_level: "3".into(), wasm_opt: None, hot_reload: false, id: None }
    }

    #[test]
    fn counts_add_up() {
        let counts = counts(1000, 10, 500, Some(1.5));
        assert_eq!(counts.triangles(), 1001);
        assert_eq!(counts.draw_calls(), 11);
        assert_eq!(counts.bytes_written(), 500 * 60);
        assert_eq!(counts.overdraw(), Some(1.5));
        // 1.5 times over 500 pixels at 100 operations, and the tone curve
        // once at 20.
        assert_eq!(counts.fragment_operations(), Some(75_000.0 + 10_000.0));
    }

    #[test]
    fn nothing_is_made_up_where_shading_was_not_measured() {
        let counts = counts(1000, 10, 500, None);
        assert_eq!(counts.overdraw(), None);
        assert_eq!(counts.fragment_operations(), None);
    }

    /// A shadow map's draws, whose shading is not counted, leave the
    /// operations of the rest counted, and their triangles are told
    /// apart.
    #[test]
    fn shadow_maps_are_counted_apart() {
        let mut counts = counts(1000, 10, 500, Some(1.5));
        for (n, name) in ["aircraft shadow", "shadow cascade 0", "shadow cascade 1"].into_iter().enumerate() {
            counts.passes.insert(
                0,
                Pass { name: name.into(), draw_calls: 2, triangles: 300 + n as u64, pixels: 64, samples: 1, bytes_written: 192 },
            );
            counts.draws.insert(0, Draw { name: name.into(), pass: name.into(), operations: 5, texture_reads: 0, coverage: None, march_steps: None, light_steps: None, work: None, triangles: 0 });
        }
        assert_eq!(counts.triangles(), 1001 + 300 + 301 + 302);
        assert_eq!((counts.shadow_triangles(), counts.shadow_draw_calls()), (301 + 302, 4));
        assert_eq!(counts.fragment_operations(), Some(75_000.0 + 10_000.0));
    }

    #[test]
    fn a_distribution_is_by_rank() {
        assert_eq!(distribution(&[]), None);
        let one = distribution(&[3.0]).unwrap();
        assert_eq!((one.count, one.median, one.p95, one.max), (1, 3.0, 3.0, 3.0));
        // 1 to 100 in some other order: the 95th of a hundred is 95.
        let samples: Vec<f64> = (0..100).map(|i| ((i * 37) % 100 + 1) as f64).collect();
        let all = distribution(&samples).unwrap();
        assert_eq!((all.count, all.median, all.p95, all.max), (100, 50.5, 95.0, 100.0));
        let few = distribution(&[4.0, 1.0, 2.0]).unwrap();
        assert_eq!((few.median, few.p95, few.max), (2.0, 4.0, 4.0));
    }

    #[test]
    fn a_report_survives_being_written_and_read() {
        let report = report(None, vec![run("a", Size::Picture, counts(10, 1, 100, Some(1.0)), Some(2.5))]);
        let json = serde_json::to_vec(&report).unwrap();
        assert_eq!(parse(&json).unwrap(), report);
    }

    #[test]
    fn only_a_report_is_a_report() {
        let good = serde_json::to_value(report(None, vec![])).unwrap();
        assert!(parse(good.to_string().as_bytes()).is_ok());

        let mut extra = good.clone();
        extra["path"] = "../../etc/passwd".into();
        assert!(parse(extra.to_string().as_bytes()).is_err());

        let mut missing = good.clone();
        missing.as_object_mut().unwrap().remove("time");
        assert!(parse(missing.to_string().as_bytes()).is_err());

        assert!(parse(b"[]").is_err());
        assert!(parse(b"{").is_err());
        // Padding is still JSON, but too much of it.
        let padded = format!("{}{good}", " ".repeat(MAX_BYTES));
        assert!(parse(padded.as_bytes()).is_err());

        let run = serde_json::to_value(run("a", Size::Screen, counts(1, 1, 1, None), None)).unwrap();
        let mut many = good.clone();
        many["runs"] = vec![run; MAX_RUNS + 1].into();
        assert!(parse(many.to_string().as_bytes()).is_err());
    }

    #[test]
    fn parts_of_one_benchmark_are_joined_and_others_are_not() {
        let at = |scene: &str| run(scene, Size::Picture, counts(1, 1, 1, None), Some(1.0));
        let first = report(None, vec![at("a"), at("b")]);
        let second = Report { time: "2026-11-24T11:00:00.000Z".into(), ..report(None, vec![at("c")]) };
        let whole = join(vec![first.clone(), second.clone()]).unwrap();
        let scenes: Vec<&str> = whole.runs.iter().map(|run| run.scene.as_str()).collect();
        assert_eq!(scenes, ["a", "b", "c"]);
        assert_eq!(whole.time, "2026-11-24T11:00:00.000Z");
        assert!(join(vec![first.clone(), first.clone()]).is_err());
        let other = Report { build: build("fastbuild"), ..second.clone() };
        assert!(join(vec![first.clone(), other]).is_err());
        let rounded = Report { timestamp_quantum_ms: Some(0.1), ..second };
        assert!(join(vec![first, rounded]).is_err());
        assert!(join(vec![]).is_err());
    }

    #[test]
    fn a_slug_names_a_file_and_nothing_else() {
        let adapter = |vendor: &str, description: &str| {
            Some(Adapter {
                vendor: vendor.into(),
                architecture: "".into(),
                device: "".into(),
                description: description.into(),
            })
        };
        let name = |adapter| slug(&report(adapter, vec![]));
        assert_eq!(name(adapter("apple", "Apple M2 Pro")), "apple-apple-m2-pro-opt");
        assert_eq!(name(adapter("../..", "/etc/passwd\0")), "etc-passwd-opt");
        assert_eq!(name(adapter("", " -- ")), "unknown-opt");
        assert_eq!(name(adapter("Ünïcode", "…")), "n-code-opt");
        assert_eq!(name(None), "unknown-opt");
        let long = name(adapter("x", &"ab ".repeat(100)));
        assert!(long.len() <= SLUG_LENGTH + 4 && !long.contains("--"), "{long}");
        // Each build its own file, whatever it says it is.
        let debug = Report { build: build("fast/../build"), ..report(adapter("apple", "M1"), vec![]) };
        assert_eq!(slug(&debug), "apple-m1-fastbuild");
        let reloading = Report { build: Build { hot_reload: true, ..build("fastbuild") }, ..report(adapter("apple", "M1"), vec![]) };
        assert_eq!(slug(&reloading), "apple-m1-fastbuild-reload");
        // A host is named by itself and its GPU, whatever the adapter.
        let hosted = Report {
            host: Some(Host {
                name: "rented GPU worker (vast.ai)".into(),
                gpu: "NVIDIA GeForce RTX 3060".into(),
                driver: "NVIDIA 580.65.06".into(),
                browser: "HeadlessChrome/143.0.7499.40".into(),
                extra: String::new(),
            }),
            ..report(adapter("nvidia", "ampere"), vec![])
        };
        assert_eq!(slug(&hosted), "rented-gpu-worker-vast-ai-nvidia-ampere-opt");
    }
}
