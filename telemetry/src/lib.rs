//! What a page with `telemetry` in its address tells the server it was
//! loaded from: one record when it starts and one about every second
//! after (`app/src/telemetry.rs` sends them; `server/src/main.rs` keeps
//! them; `tools/telemetry` reads them). For seeing what a browser
//! nobody here can look at does with the page: its adapter, its frame
//! rate and where the time of a frame goes, what it has loaded, and
//! what went wrong.
//!
//! # The file
//!
//! The server appends each record it takes as one line of JSON to
//! `<started>-<session>.jsonl`, the session's file (`file_name`), in
//! its telemetry directory (by default
//! `~/.local/state/ezfs/telemetry/`). Every line is a `Record`:
//!
//! ```json
//! {"format":1,"session":"9f86d081884c7d65","started":1795958495123.0,"n":0,"time":0.0,
//!  "kind":"start","user_agent":"Mozilla/5.0 ...","adapter":{...},...}
//! {"format":1,"session":"9f86d081884c7d65","started":1795958495123.0,"n":1,"time":1003.2,
//!  "kind":"second","seconds":1.0032,"frames_drawn":9,...}
//! ```
//!
//! - Lines are in the order the server took the records, which is not
//!   always the order they were sent (two beacons in flight may arrive
//!   either way round): `n` is the order.
//! - `session` names the page's run: sixteen hex digits, a hash of its
//!   start record (`session_id`), so the same start makes the same name
//!   and nothing random is drawn. `started` is when the page began, UTC
//!   POSIX ms; `n` counts the records from 0; `time` is ms since
//!   `started` on the page's clock.
//! - `kind` is `boot` (`Boot`), once, first, as soon as the page's
//!   code runs, before anything that could hang; `stage` (`Stage`) as
//!   each stage of the page's start begins and ends, with how long it
//!   took, or fails, with why; `start` (`Start`), once, when the
//!   renderer is up; `second` (`Second`), about every second; `end`
//!   (`End`), when the page stops for an error it cannot go on from (a
//!   panic, a lost GPU device), with what it said.
//!
//! What is in a record is all there is: nothing of the person, no
//! address, no cookie. README, "Telemetry".

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The version of the record's shape.
pub const FORMAT: u32 = 1;

/// The most a record may be when it is posted, bytes: a second's record
/// is a few kB; its messages are capped (`MAX_MESSAGES`, `MAX_TEXT`).
pub const MAX_BYTES: usize = 256 * 1024;

/// The most distinct messages a record holds, and the longest text of
/// one, characters. More of the same message are counted, not kept.
pub const MAX_MESSAGES: usize = 50;
pub const MAX_TEXT: usize = 4000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub format: u32,
    pub session: String,
    /// When the page began, UTC POSIX ms.
    pub started: f64,
    /// The record's place in the session, from 0.
    pub n: u64,
    /// ms since `started`, on the page's clock.
    pub time: f64,
    #[serde(flatten)]
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Body {
    Boot(Boot),
    Stage(Stage),
    Start(Start),
    Second(Second),
    End(End),
}

/// What the page knows as soon as its code runs: before it asks for
/// the GPU, or anything else that could hang.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Boot {
    /// `navigator.userAgent`.
    pub user_agent: String,
    /// Whether the page is a secure context (HTTPS or localhost), which
    /// WebGPU needs.
    pub secure_context: bool,
    /// Whether `navigator.gpu` is there.
    pub webgpu: bool,
    /// The window, CSS pixels; the canvas it will be, device pixels;
    /// the ratio between them.
    pub window: [u32; 2],
    pub canvas: [u32; 2],
    pub device_pixel_ratio: f64,
    /// The build the page is (`perf::Build`, as JSON).
    pub build: serde_json::Value,
    /// The page's settings: its address's query.
    pub settings: String,
}

/// A stage of the page's start, as it begins, ends or fails. The
/// stages are the page's marks (`assets`, `renderer`, `ground`,
/// `complete`, `settled`) and, inside the renderer's start, `adapter`,
/// `device`, `pipeline <name>` for each, and `first frame`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    pub name: String,
    pub phase: Phase,
    /// How long it took, ms, when it ended or failed.
    pub ms: Option<f64>,
    /// What it was doing or found: which pipeline of how many, the
    /// limits and features asked for, why it failed.
    pub detail: String,
    /// The adapter, when the stage that asked for it ends.
    pub adapter: Option<Adapter>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Began,
    Ended,
    Failed,
}

/// The page's marks, in the order its start reaches them: each stage
/// begins when the one before ends.
pub const MARKS: &[&str] = &["assets", "renderer", "ground", "complete", "settled"];

/// The stage after a mark, if any.
pub fn next_mark(mark: &str) -> Option<&'static str> {
    MARKS.iter().position(|m| *m == mark).and_then(|n| MARKS.get(n + 1)).copied()
}

/// Where a session's start got to: the stage it ended in, or the
/// stages begun and not ended or failed, the innermost last; and
/// whether it failed. `Ok(None)` for a start that settled.
pub fn stopped(records: &[Record]) -> Result<Option<String>, String> {
    let mut open: Vec<&str> = Vec::new();
    let mut ordered: Vec<&Record> = records.iter().collect();
    ordered.sort_by_key(|r| r.n);
    for record in ordered {
        match &record.body {
            Body::Stage(stage) => match stage.phase {
                Phase::Began => open.push(&stage.name),
                Phase::Ended => {
                    open.retain(|name| *name != stage.name);
                    if stage.name == "settled" {
                        return Ok(None);
                    }
                }
                Phase::Failed => return Err(format!("{} failed: {}", stage.name, stage.detail)),
            },
            Body::End(end) => {
                let said: Vec<&str> = end.messages.iter().map(|m| m.text.as_str()).collect();
                return Err(format!("stopped in {}: {}", open.last().unwrap_or(&"its start"), said.join(" | ")));
            }
            _ => {}
        }
    }
    Ok(Some(open.last().map_or("before its first stage".to_string(), |name| format!("in {name}"))))
}

/// What the page runs on, once, when the renderer is up.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Start {
    /// `navigator.userAgent`.
    pub user_agent: String,
    /// The adapter as WebGPU reports it, asked for as the page asks for
    /// the one it draws with; None where the browser says nothing.
    pub adapter: Option<Adapter>,
    /// Whether the GPU's time is measured (WebGPU's `timestamp-query`):
    /// without it, `Second::gpu` is None.
    pub timestamp_query: bool,
    /// The canvas, device pixels; the window, CSS pixels; and the
    /// device pixel ratio between them.
    pub canvas: [u32; 2],
    pub window: [u32; 2],
    pub device_pixel_ratio: f64,
    /// The build the page is: its id and how it was compiled
    /// (`perf::Build`, as JSON).
    pub build: serde_json::Value,
    /// The page's settings: its address's query (`app/src/start.rs`).
    pub settings: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Adapter {
    pub vendor: String,
    pub architecture: String,
    pub device: String,
    pub description: String,
    /// The adapter's features, as WebGPU names them.
    pub features: Vec<String>,
    /// The limits that bound what the page draws (`LIMITS`), as the
    /// adapter has them; the page asks for WebGPU's defaults.
    pub limits: BTreeMap<String, f64>,
}

/// The adapter limits a record keeps: what sizes the page's targets,
/// buffers and bindings.
pub const LIMITS: &[&str] = &[
    "maxTextureDimension2D",
    "maxTextureArrayLayers",
    "maxBindGroups",
    "maxSampledTexturesPerShaderStage",
    "maxStorageBuffersPerShaderStage",
    "maxStorageTexturesPerShaderStage",
    "maxUniformBufferBindingSize",
    "maxStorageBufferBindingSize",
    "maxBufferSize",
    "maxVertexBuffers",
    "maxColorAttachments",
    "maxColorAttachmentBytesPerSample",
    "maxComputeWorkgroupStorageSize",
    "maxComputeInvocationsPerWorkgroup",
];

/// About a second of the page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Second {
    /// How long the record covers, s.
    pub seconds: f64,
    /// Frames the GPU finished, and frames the browser called for
    /// (`requestAnimationFrame`), in it (`app/src/hud.rs`,
    /// `count_drawn`).
    pub frames_drawn: u32,
    pub calls: u32,
    /// Frames the page rendered: encoded a frame's passes and gave them
    /// to the GPU. A call may run the page's frame without rendering
    /// (the GPU still busy with the last, or a still picture at rest),
    /// so this may be fewer than `frames_drawn`, which counts the GPU's
    /// work done, not pictures. Then calls on which the page ran no
    /// frame because enough were being drawn (`hud::draw_now`), and the
    /// most frames being drawn at once.
    pub frames_rendered: u32,
    pub held_back: u32,
    pub most_in_flight: u32,
    /// The median and the longest time between frames rendered, ms;
    /// None with fewer than two.
    pub interval_ms: Option<Spread>,
    /// The median and the longest delay between a frame's submission to
    /// the GPU and the browser's report of its work done
    /// (`onSubmittedWorkDone`), ms, over the frames done in the second;
    /// None with none. The GPU's time and what the browser holds back.
    #[serde(default)]
    pub submit_to_done_ms: Option<Spread>,
    /// The render scale at the second's end: the share of the canvas's
    /// size the scene is drawn at (`render::scale`).
    #[serde(default = "full")]
    pub scale: f64,
    /// The page's fidelity at the second's end (`render::scale`), where
    /// it chooses one: what a device nobody here holds settles at, and
    /// why.
    #[serde(default)]
    pub fidelity: Option<Fidelity>,
    /// The step of a survey every frame of the second timed (`survey` in
    /// app/src/lib.rs); None where it was none, or more than one.
    #[serde(default)]
    pub survey: Option<String>,
    /// The page's own time for a frame rendered, ms, step by step
    /// (`render::Laps`), the mean over the frames; `total` is their sum.
    pub laps: BTreeMap<String, f64>,
    /// The GPU's time for a frame by pass, ms, the mean over the frames
    /// timed, and `frame` from the start of the first pass to the end
    /// of the last. None where it is not measured, and then
    /// `gpu_unmeasured` says why.
    pub gpu: Option<BTreeMap<String, f64>>,
    pub gpu_unmeasured: Option<String>,
    /// The last frame drawn: triangles, draw calls, bytes of render
    /// targets and meshes (`render::Stats::memory_bytes`).
    pub triangles: u64,
    pub draws: u32,
    pub bytes: u64,
    /// Terrain tiles loaded, and asked for and not yet come; fetches of
    /// the landmarks' meshes on their way; tiles that failed to load,
    /// all told.
    pub tiles_loaded: u32,
    pub tiles_waited_for: u32,
    pub landmarks_waited_for: u32,
    pub tiles_failed: u32,
    /// Where the camera is: degrees, and m above the WGS 84 ellipsoid.
    pub camera: [f64; 3],
    /// The force the pilot applies at the end of the second, N: pulling,
    /// rolling right, pushing the right pedal (`sim::controls`).
    #[serde(default)]
    pub stick: [f64; 3],
    /// The page's fetches in the second, by kind of file (`app/src/gate.rs`):
    /// `start`, `terrain`, `roads`, `landmarks`, `buildings`, `bridges`,
    /// `lights`. A kind that did nothing is left out.
    #[serde(default)]
    pub fetches: BTreeMap<String, Fetches>,
    /// Simulated time over the real time the same frames covered: under
    /// 1 when frames take longer than the longest step a frame may take
    /// (0.1 s); 0 with no frame.
    pub sim_rate: f64,
    /// What went wrong since the last record.
    pub messages: Vec<Message>,
    /// Where the exposure stands at the second's end (README,
    /// "Rendering": exposure).
    #[serde(default)]
    pub exposure: Option<Exposure>,
    /// Targets of a frame summed up (`?telemetry&inspect`): the next few
    /// of those read and not yet sent, a few to a record so that each
    /// stays well within a beacon's 64 kB.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inspected: Vec<Inspected>,
}

/// Where the exposure stands (`render::metering`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Exposure {
    /// EV at ISO 100, and the factor the scene's light is multiplied by
    /// (`render::exposure`).
    pub ev100: f64,
    pub factor: f64,
    /// Whether a reading has set it, and whether it has settled.
    pub metered: bool,
    pub settled: bool,
    /// Whether it is held where it is (a fixed exposure, `exposure=`).
    pub held: bool,
    /// The meter's readings that arrived in the second, that came back
    /// failed, and that were taken.
    pub readings: u32,
    pub failed: u32,
    /// The last reading, if any: log2 of the picture's log-average
    /// luminance, cd/m², of the illuminance at the camera, lx, of the
    /// highlights, cd/m², and of the lights' veil, cd/m²; the exposure
    /// that frame was drawn at, EV, and what the reading asks for.
    pub reading: Option<[f64; 6]>,
}

/// A target of a frame, summed up on the CPU from a copy of it
/// (`render::inspect`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Inspected {
    pub label: String,
    pub format: String,
    /// Width, height, layers read.
    pub size: [u32; 3],
    /// The frame read, and the exposure factor it was drawn with.
    pub frame: u64,
    pub exposure: f64,
    pub channels: Vec<InspectedChannel>,
    #[serde(default)]
    pub failed: Option<String>,
}

/// A channel of a target: the least, most and mean finite values; how
/// many texels are NaN, infinite and zero; and the finite mean of each
/// of 8 by 8 cells, row by row from the top left.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InspectedChannel {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
    pub nan: u64,
    pub inf: u64,
    pub zero: u64,
    pub thumbnail: Vec<Option<f32>>,
}

/// A kind's fetches in a second: started, come and failed, the bytes
/// that came; how many wait to start and how many are on the wire at its
/// end; the longest a fetch started in it had waited at the page's gate,
/// ms; and the longest a file that came in it took from being asked for
/// to coming, ms, the browser's own queue and the wire included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fetches {
    pub started: u32,
    pub done: u32,
    pub failed: u32,
    pub bytes: u64,
    pub waiting: u32,
    pub on_wire: u32,
    pub longest_wait_ms: f64,
    #[serde(default)]
    pub longest_ms: f64,
    /// The sum of the times from being asked for to coming of the files
    /// that came in it, ms: with `done`, their mean.
    #[serde(default)]
    pub total_ms: f64,
}

fn full() -> f64 {
    1.0
}

/// The page's end, when it cannot go on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct End {
    pub messages: Vec<Message>,
}

/// The fidelity's level and what it last judged it by (`render::scale`,
/// README "Render scale").
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fidelity {
    /// The rung of the detail ladder, by name, and the rate the page
    /// paces itself to, frames a second.
    pub rung: String,
    pub rate: f64,
    /// The display's rate as its ticks say, Hz.
    pub display: f64,
    /// The medians of the last window of frames: the page's own time,
    /// the GPU's (from timestamps, or the frame's work start to done),
    /// and between frames done, ms.
    pub cpu_ms: Option<f64>,
    pub gpu_ms: Option<f64>,
    pub interval_ms: Option<f64>,
    /// The share of the GPU's time taken to go with the pixels.
    pub share: f64,
    /// Why the level last changed, and whether even the least of every
    /// lever cannot hold the lowest rate.
    pub why: String,
    pub short: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spread {
    pub median: f64,
    pub worst: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// `error` (a script error or a promise rejected unhandled), `status`
    /// (what the page put in its status line), `panic` (the page's code
    /// stopped), `lost` (the renderer stopped drawing: its GPU device
    /// lost, or an error nobody asked for; with what it held, its last
    /// things made, and whether the page starts again: app/src/recover.rs).
    pub level: String,
    /// In full, up to `MAX_TEXT` characters.
    pub text: String,
    /// How many times it came since the last record.
    pub count: u32,
}

/// The messages of a second, each once with its count, in the order
/// they first came, at most `MAX_MESSAGES` of them.
pub fn messages(said: &[(String, String)]) -> Vec<Message> {
    let mut out: Vec<Message> = Vec::new();
    for (level, text) in said {
        let text: String = text.chars().take(MAX_TEXT).collect();
        if let Some(m) = out.iter_mut().find(|m| m.level == *level && m.text == text) {
            m.count += 1;
        } else if out.len() < MAX_MESSAGES {
            out.push(Message { level: level.clone(), text, count: 1 });
        }
    }
    out
}

/// What a page counts through a second, frame by frame, for `Second`.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub calls: u32,
    pub frames_drawn: u32,
    pub held_back: u32,
    pub most_in_flight: u32,
    /// When each frame was rendered, ms.
    pub rendered: Vec<f64>,
    /// The sum of each step's time over the frames given, ms.
    pub laps: BTreeMap<String, f64>,
    /// The sum of each pass's GPU time over the frames timed, and how
    /// many were.
    pub gpu: BTreeMap<String, f64>,
    pub gpu_frames: u32,
    /// Simulated seconds, and the real seconds the same frames covered.
    pub simulated: f64,
    pub elapsed: f64,
    /// Each frame's delay from its submission to its work done, ms.
    pub done: Vec<f64>,
    /// The survey's step every frame rendered was timing, if they all
    /// were the same one; `mixed` once two differed.
    pub label: Option<String>,
    pub mixed: bool,
}

impl Tally {
    /// A call for a frame, in which `drawn` frames were found finished
    /// and, with `in_flight` being drawn, a frame was given or not.
    pub fn call(&mut self, drawn: u32, gave: bool, in_flight: usize) {
        self.calls += 1;
        self.frames_drawn += drawn;
        self.held_back += u32::from(!gave);
        self.most_in_flight = self.most_in_flight.max(in_flight as u32);
    }

    /// What a frame rendered was timing of a survey (`survey` in
    /// app/src/lib.rs): a step's name, or nothing.
    pub fn label(&mut self, label: Option<&str>) {
        let label = label.map(str::to_string);
        if self.rendered.len() <= 1 {
            self.label = label;
        } else if self.label != label {
            self.mixed = true;
        }
    }

    /// A frame the GPU has drawn, `delay` ms after it was given.
    pub fn done(&mut self, delay: f64) {
        self.done.push(delay);
    }

    /// A step of the flight by `dt` s, drawn or not, in a frame that
    /// came `elapsed` s after the last.
    pub fn step(&mut self, dt: f64, elapsed: f64) {
        self.simulated += dt;
        self.elapsed += elapsed;
    }

    /// A frame drawn at `at`, ms, that took the page `laps` and, where
    /// its GPU time came, took the GPU `gpu` by pass, ms, and
    /// `frame_ms` in all.
    pub fn frame(&mut self, at: f64, laps: &[(&str, f64)], gpu: Option<(&[(&str, f64)], f64)>) {
        self.rendered.push(at);
        for (name, ms) in laps {
            *self.laps.entry(name.to_string()).or_default() += ms;
        }
        if let Some((passes, frame_ms)) = gpu {
            self.gpu_time(passes, frame_ms);
        }
    }

    /// The GPU time of a frame rendered earlier, arrived now: a survey's,
    /// which counts each by the frame that drew it (app/src/lib.rs).
    pub fn gpu_time(&mut self, passes: &[(&str, f64)], frame_ms: f64) {
        for (name, ms) in passes {
            *self.gpu.entry(name.to_string()).or_default() += ms;
        }
        *self.gpu.entry("frame".into()).or_default() += frame_ms;
        self.gpu_frames += 1;
    }
}

/// What a page has in hand when it writes a second's record, besides
/// what it tallied.
#[derive(Clone, Debug, Default)]
pub struct Now {
    pub seconds: f64,
    pub timestamp_query: bool,
    pub triangles: u64,
    pub draws: u32,
    pub bytes: u64,
    pub tiles_loaded: u32,
    pub tiles_waited_for: u32,
    pub landmarks_waited_for: u32,
    pub tiles_failed: u32,
    pub camera: [f64; 3],
    pub stick: [f64; 3],
    pub fetches: BTreeMap<String, Fetches>,
    pub scale: f64,
    pub fidelity: Option<Fidelity>,
    pub said: Vec<(String, String)>,
}

/// The median of some numbers, which are not empty.
fn median(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n % 2 == 1 { sorted[n / 2] } else { (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0 }
}

/// The median and the largest of some numbers; None for none.
pub fn spread(values: &[f64]) -> Option<Spread> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    (!sorted.is_empty()).then(|| Spread { median: median(&sorted), worst: *sorted.last().unwrap() })
}

/// A second's record from what was tallied in it and what is in hand.
pub fn second(tally: &Tally, now: Now) -> Second {
    let frames = tally.rendered.len() as u32;
    let intervals: Vec<f64> = tally.rendered.windows(2).map(|w| w[1] - w[0]).collect();
    let mean = |sums: &BTreeMap<String, f64>, n: u32| -> BTreeMap<String, f64> {
        sums.iter().map(|(name, sum)| (name.clone(), round(sum / n.max(1) as f64, 3))).collect()
    };
    let mut laps = mean(&tally.laps, frames);
    if frames > 0 {
        laps.insert("total".into(), round(tally.laps.values().sum::<f64>() / frames as f64, 3));
    }
    Second {
        seconds: round(now.seconds, 4),
        frames_drawn: tally.frames_drawn,
        calls: tally.calls,
        frames_rendered: frames,
        held_back: tally.held_back,
        most_in_flight: tally.most_in_flight,
        interval_ms: spread(&intervals).map(|s| Spread { median: round(s.median, 2), worst: round(s.worst, 2) }),
        submit_to_done_ms: spread(&tally.done).map(|s| Spread { median: round(s.median, 2), worst: round(s.worst, 2) }),
        scale: round(now.scale, 4),
        fidelity: now.fidelity,
        survey: tally.label.clone().filter(|_| !tally.mixed),
        laps,
        gpu: (now.timestamp_query && tally.gpu_frames > 0).then(|| mean(&tally.gpu, tally.gpu_frames)),
        gpu_unmeasured: match (now.timestamp_query, tally.gpu_frames) {
            (false, _) => Some("the browser gives WebGPU no timestamp-query".into()),
            (true, 0) => Some("no frame's GPU time came back in this second".into()),
            (true, _) => None,
        },
        triangles: now.triangles,
        draws: now.draws,
        bytes: now.bytes,
        tiles_loaded: now.tiles_loaded,
        tiles_waited_for: now.tiles_waited_for,
        landmarks_waited_for: now.landmarks_waited_for,
        tiles_failed: now.tiles_failed,
        camera: [round(now.camera[0], 6), round(now.camera[1], 6), round(now.camera[2], 1)],
        stick: now.stick.map(|f| round(f, 1)),
        fetches: now.fetches,
        sim_rate: if tally.elapsed > 0.0 { round(tally.simulated / tally.elapsed, 3) } else { 0.0 },
        messages: messages(&now.said),
        exposure: None,
        inspected: Vec::new(),
    }
}

fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// A session's name from its start record as sent: FNV-1a, 64 bits, in
/// hex (Fowler, Noll and Vo; the parameters of
/// <http://www.isthe.com/chongo/tech/comp/fnv/>). Not random: the same
/// start names the same session, and the start has the time in it.
pub fn session_id(start: &str) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let hash = start.bytes().fold(OFFSET, |h, b| (h ^ b as u64).wrapping_mul(PRIME));
    format!("{hash:016x}")
}

/// Whether a session's name is one `session_id` makes.
pub fn is_session_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// The name of a session's file: when it started, UTC, to the second,
/// and its id: `20261129T132201Z-9f86d081884c7d65.jsonl`, so that the
/// files sort by when they started.
pub fn file_name(started_ms: f64, session: &str) -> String {
    let seconds = (started_ms / 1000.0).floor() as i64;
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (y, m, d) = civil(days);
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z-{session}.jsonl", of_day / 3600, of_day / 60 % 60, of_day % 60)
}

/// The date of a day counted from 1970-01-01: Howard Hinnant's
/// `civil_from_days`, <https://howardhinnant.github.io/date_algorithms.html>.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

impl Record {
    /// Reads a record, and refuses one of another format or with a
    /// session name `session_id` does not make.
    pub fn from_json(json: &str) -> Result<Record, String> {
        let record: Record = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if record.format != FORMAT {
            return Err(format!("format {}, not {FORMAT}", record.format));
        }
        if !is_session_id(&record.session) {
            return Err(format!("{:?}: not a session's name", record.session));
        }
        if !record.started.is_finite() || record.started < 0.0 {
            return Err(format!("started {}", record.started));
        }
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start() -> Record {
        Record {
            format: FORMAT,
            session: session_id("a start"),
            started: 1_795_958_495_123.0,
            n: 0,
            time: 0.0,
            body: Body::Start(Start {
                user_agent: "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0".into(),
                adapter: Some(Adapter {
                    vendor: "nvidia".into(),
                    architecture: "ampere".into(),
                    limits: [("maxBufferSize".to_string(), 268_435_456.0)].into(),
                    features: vec!["timestamp-query".into()],
                    ..Adapter::default()
                }),
                timestamp_query: true,
                canvas: [2560, 1440],
                window: [1280, 720],
                device_pixel_ratio: 2.0,
                build: serde_json::json!({"compilation_mode": "fastbuild"}),
                settings: "?telemetry".into(),
            }),
        }
    }

    #[test]
    fn a_record_comes_back_as_it_went() {
        let mut tally = Tally::default();
        tally.call(0, true, 1);
        tally.step(0.1, 0.25);
        tally.frame(0.0, &[("terrain", 4.0), ("render: view", 2.0)], Some((&[("scene", 80.0)], 95.0)));
        tally.call(1, false, 4);
        tally.call(1, true, 4);
        tally.step(0.1, 0.25);
        tally.frame(110.0, &[("terrain", 6.0), ("render: view", 2.0)], None);
        let said = vec![("panic".to_string(), "the GPU reported: a lost texture".to_string()); 3];
        let second = second(&tally, Now { seconds: 0.5, timestamp_query: true, triangles: 1_000_000, camera: [37.46, -122.11, 12.3456], said, ..Now::default() });
        assert_eq!((second.calls, second.frames_drawn, second.frames_rendered, second.held_back, second.most_in_flight), (3, 2, 2, 1, 4));
        assert_eq!(second.gpu_unmeasured, None);
        assert_eq!(second.interval_ms, Some(Spread { median: 110.0, worst: 110.0 }));
        assert_eq!(second.laps["terrain"], 5.0);
        assert_eq!(second.laps["total"], 7.0);
        assert_eq!(second.gpu.as_ref().map(|g| (g["scene"], g["frame"])), Some((80.0, 95.0)));
        assert_eq!(second.sim_rate, 0.4);
        assert_eq!(second.messages, vec![Message { level: "panic".into(), text: "the GPU reported: a lost texture".into(), count: 3 }]);
        for record in [start(), Record { n: 1, time: 500.0, body: Body::Second(second), ..start() }, Record { n: 2, body: Body::End(End::default()), ..start() }] {
            let json = serde_json::to_string(&record).unwrap();
            assert_eq!(Record::from_json(&json).unwrap(), record, "{json}");
            assert!(json.contains(r#""kind":""#));
        }
    }

    #[test]
    fn without_timestamp_queries_there_is_no_gpu_time() {
        let mut tally = Tally::default();
        tally.step(0.05, 0.05);
        tally.frame(0.0, &[], None);
        let without = second(&tally, Now { seconds: 1.0, ..Now::default() });
        assert_eq!(without.gpu, None);
        assert_eq!(without.gpu_unmeasured.as_deref(), Some("the browser gives WebGPU no timestamp-query"));
        let none_came = second(&tally, Now { seconds: 1.0, timestamp_query: true, ..Now::default() });
        assert!(none_came.gpu.is_none() && none_came.gpu_unmeasured.is_some());
    }

    #[test]
    fn messages_are_counted_and_capped() {
        let long = "x".repeat(MAX_TEXT + 10);
        let said: Vec<(String, String)> = (0..MAX_MESSAGES + 5).map(|n| ("error".to_string(), n.to_string())).chain([("error".into(), long.clone()), ("error".into(), "0".into())]).collect();
        let kept = messages(&said);
        assert_eq!(kept.len(), MAX_MESSAGES);
        assert_eq!(kept[0].count, 2);
        assert_eq!(messages(&[("status".into(), long)])[0].text.chars().count(), MAX_TEXT);
    }

    fn stage(name: &str, phase: Phase, n: u64) -> Record {
        Record { n, body: Body::Stage(Stage { name: name.into(), phase, ms: (phase != Phase::Began).then_some(12.5), ..Stage::default() }), ..start() }
    }

    #[test]
    fn a_start_says_where_it_got_to() {
        let boot = Record { body: Body::Boot(Boot { webgpu: true, secure_context: true, ..Boot::default() }), ..start() };
        let json = serde_json::to_string(&stage("pipeline terrain", Phase::Failed, 3)).unwrap();
        assert!(json.contains(r#""kind":"stage""#) && json.contains(r#""phase":"failed""#), "{json}");
        assert_eq!(Record::from_json(&json).unwrap(), stage("pipeline terrain", Phase::Failed, 3));
        let mut records = vec![boot, stage("assets", Phase::Began, 1), stage("assets", Phase::Ended, 2), stage("renderer", Phase::Began, 3), stage("pipeline terrain", Phase::Began, 4)];
        assert_eq!(stopped(&records), Ok(Some("in pipeline terrain".into())));
        records.push(stage("pipeline terrain", Phase::Failed, 5));
        assert!(stopped(&records).unwrap_err().starts_with("pipeline terrain failed"));
        records.truncate(5);
        for (n, name) in ["pipeline terrain", "renderer", "ground", "complete", "settled"].into_iter().enumerate() {
            records.push(stage(name, Phase::Ended, 6 + n as u64));
        }
        assert_eq!(stopped(&records), Ok(None));
        assert_eq!(next_mark("assets"), Some("renderer"));
        assert_eq!(next_mark("settled"), None);
        let lost = vec![stage("device", Phase::Began, 1), Record { n: 2, body: Body::End(End { messages: messages(&[("panic".into(), "the GPU device was lost".into())]) }), ..start() }];
        assert_eq!(stopped(&lost), Err("stopped in device: the GPU device was lost".into()));
    }

    #[test]
    fn sessions_are_named_by_their_start_and_filed_by_when() {
        assert_eq!(session_id("a start"), session_id("a start"));
        assert_ne!(session_id("a start"), session_id("another"));
        // FNV-1a's own check values: "" and "a".
        assert_eq!(session_id(""), "cbf29ce484222325");
        assert_eq!(session_id("a"), "af63dc4c8601ec8c");
        assert!(is_session_id(&session_id("x")));
        assert!(!is_session_id("../../etc/passwd"));
        assert!(!is_session_id("CBF29CE484222325"));
        // 2026-11-29 13:21:35 UTC.
        assert_eq!(file_name(1_795_958_495_123.0, "cbf29ce484222325"), "20261129T132135Z-cbf29ce484222325.jsonl");
        assert_eq!(file_name(0.0, "0000000000000000"), "19700101T000000Z-0000000000000000.jsonl");
        let mut bad = serde_json::to_value(start()).unwrap();
        bad["session"] = "../x".into();
        assert!(Record::from_json(&bad.to_string()).is_err());
    }
}
