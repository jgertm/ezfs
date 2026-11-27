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
//!   "adapter": { "vendor", "architecture", "device", "description" } | null,
//!   "device_pixel_ratio": 2,
//!   "runs": [ {
//!     "scene": "kpao-runway",                  a scene of gallery/BUILD.bazel
//!     "size": "picture" | "screen",            the gallery's size, or the window's
//!     "result": {
//!       "counts": { "backend", "width", "height", "memory_mib",
//!                   "passes": [ { "name", "draw_calls", "triangles",
//!                                 "pixels", "samples", "bytes_written" } ],
//!                   "draws":  [ { "name", "pass", "operations",
//!                                 "texture_reads", "coverage" | null,
//!                                 "march_steps"?, "light_steps"? } ] },
//!       "frames": 300,
//!       "frame_ms": { "count", "median", "p95", "max" },
//!       "cpu_ms":   { ... },
//!       "gpu_ms":   [ { "name": "scene", "ms": { ... } } ],
//!       "gpu_total_ms": { ... } | null
//!     } } ] }
//! ```
//!
//! The fields are described on the types below.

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
}

/// The name of the pass that draws the world.
pub const SCENE_PASS: &str = "scene";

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

    /// How many times over the picture was shaded by the scene's pass,
    /// `SCENE_PASS`, which draws the world and is where surfaces hide
    /// each other: 1 when every sample was shaded exactly once. None
    /// where it was not measured.
    pub fn overdraw(&self) -> Option<f64> {
        let scene = self.passes.iter().find(|pass| pass.name == SCENE_PASS)?;
        self.draws
            .iter()
            .filter(|draw| draw.pass == scene.name)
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
        let scene = self.passes.iter().find(|pass| pass.name == SCENE_PASS)?;
        if self.draws.iter().any(|draw| draw.pass == scene.name && draw.coverage.is_none()) {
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

/// The GPU time of one pass.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PassTime {
    pub name: String,
    pub ms: Distribution,
}

/// What the page measured while it drew one scene over and over with
/// the flight frozen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measured {
    pub counts: Counts,
    /// How many frames were asked for.
    pub frames: u32,
    /// Time from one frame to the next, ms. The browser starts a frame
    /// at most once per refresh of the display, so on a 60 Hz display
    /// 16.7 here says only that the frame was ready in time.
    pub frame_ms: Distribution,
    /// Time the page's own code took to prepare and submit a frame, ms.
    pub cpu_ms: Distribution,
    /// GPU time of each pass, ms, from timestamp queries. Empty where
    /// the browser has none: WebGPU without `timestamp-query`.
    /// Browsers round the timestamps, Chrome to 0.1 ms.
    pub gpu_ms: Vec<PassTime>,
    /// GPU time of all passes of a frame together, ms.
    pub gpu_total_ms: Option<Distribution>,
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

/// A benchmark of one device: the gallery's scenes, timed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    /// When the benchmark finished, as the browser's clock had it:
    /// ISO 8601, UTC.
    pub time: String,
    pub user_agent: String,
    /// None where the browser would not say.
    pub adapter: Option<Adapter>,
    /// Device pixels per CSS pixel.
    pub device_pixel_ratio: f64,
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

/// The longest name `slug` gives, characters.
const SLUG_LENGTH: usize = 80;

/// A file name for a device's report, from what its adapter says about
/// itself: lower-case letters, digits and single hyphens, nothing else,
/// so that it names a file in one directory whatever the browser sent.
pub fn slug(report: &Report) -> String {
    let words: Vec<&str> = report
        .adapter
        .iter()
        .flat_map(|a| [&a.vendor, &a.architecture, &a.device, &a.description])
        .flat_map(|field| field.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|word| !word.is_empty())
        .collect();
    let mut name = words.join("-").to_ascii_lowercase();
    name.truncate(SLUG_LENGTH);
    let name = name.trim_end_matches('-');
    if name.is_empty() { "unknown".into() } else { name.into() }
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
                },
            ],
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
                frame_ms: spread(16.7),
                cpu_ms: spread(1.0),
                gpu_ms: gpu_ms
                    .iter()
                    .map(|&ms| PassTime {
                        name: "scene".into(),
                        ms: spread(ms),
                    })
                    .collect(),
                gpu_total_ms: gpu_ms.map(spread),
            },
        }
    }

    pub fn report(adapter: Option<Adapter>, runs: Vec<Run>) -> Report {
        Report {
            time: "2026-11-24T10:00:00.000Z".into(),
            user_agent: "test".into(),
            adapter,
            device_pixel_ratio: 2.0,
            runs,
        }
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
            counts.draws.insert(0, Draw { name: name.into(), pass: name.into(), operations: 5, texture_reads: 0, coverage: None, march_steps: None, light_steps: None, work: None });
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
        assert_eq!(name(adapter("apple", "Apple M2 Pro")), "apple-apple-m2-pro");
        assert_eq!(name(adapter("../..", "/etc/passwd\0")), "etc-passwd");
        assert_eq!(name(adapter("", " -- ")), "unknown");
        assert_eq!(name(adapter("Ünïcode", "…")), "n-code");
        assert_eq!(name(None), "unknown");
        let long = name(adapter("x", &"ab ".repeat(100)));
        assert!(long.len() <= SLUG_LENGTH && !long.ends_with('-'), "{long}");
    }
}
