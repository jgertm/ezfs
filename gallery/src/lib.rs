//! Drawing and comparing the gallery's scenes, and holding them to a
//! budget.
//!
//! A scene is drawn by the real page in the pinned headless Chrome. Its
//! address (see `app/src/start.rs`) places the aircraft, pauses the
//! flight and hides the HUD, so the same scene gives the same picture
//! every time. `defs.bzl` turns each scene into a build action.
//!
//! # A scene's record
//!
//! Beside each picture, `<scene>.json` is a `Record`: what drawing the
//! scene asked of the GPU. Everything in it is a count, the same on
//! every machine, except `predicted`, which is what those counts come
//! to on each device that has a benchmark in `perf/` (see the `perf`
//! crate). `check` holds a record to a `Budget`, to the memory of the
//! scene's device class and to the record accepted with its reference.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{io, thread};

use base64::Engine;
use browser::Chrome;
use perf::{Counts, Report};
use serde::{Deserialize, Serialize};

/// The server, stopped when dropped.
pub struct Server {
    child: Child,
    pub port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts the server at `executable` on a free port of the loopback
/// interface, with `options` on its command line, and waits until it
/// listens. Nothing outside the machine can reach it. The server serves
/// the directory it runs in, which is the root of its runfiles: the
/// site, laid out as the page asks for it. A test that has the server
/// as data already runs there, with the server's runfiles among its own.
///
/// The server is given port 0 and binds a free port itself, and its
/// first line says which: a port chosen here, released, and handed to it
/// could be taken by something else first, and a test then talked to
/// that, or to nothing (`//app:settles_test` once found the port it
/// was given refused). Its output goes on to this process's.
pub fn serve(executable: &Path, options: &[&str]) -> io::Result<Server> {
    let executable = executable.canonicalize()?;
    let mut runfiles = executable.clone().into_os_string();
    runfiles.push(".runfiles/_main");
    let runfiles = Path::new(&runfiles);
    let mut command = Command::new(&executable);
    command.arg("0").args(["--address", "127.0.0.1"]).args(options).stdout(Stdio::piped());
    if runfiles.is_dir() {
        command.current_dir(runfiles);
    }
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().expect("piped");
    let (found, port) = mpsc::channel();
    thread::spawn(move || {
        let mut found = Some(found);
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            println!("{line}");
            let listening = line
                .strip_prefix("ezfs at http://localhost:")
                .and_then(|rest| rest.split('/').next())
                .and_then(|port| port.parse::<u16>().ok());
            if let (Some(port), Some(sender)) = (listening, found.take()) {
                let _ = sender.send(port);
            }
        }
    });
    let mut server = Server { child, port: 0 };
    match port.recv_timeout(Duration::from_secs(30)) {
        Ok(port) => server.port = port,
        Err(_) => {
            let status = server.child.try_wait()?;
            return Err(io::Error::other(format!("the server did not say it was listening within 30 s; it {}", status.map_or("is still running".to_string(), |s| format!("exited, {s}")))));
        }
    }
    Ok(server)
}

/// Starts Chrome drawing with `renderer`, and says what it draws on.
/// Chrome falls back to a software Vulkan, quietly, when the GPU's
/// driver does not load: a picture from that is not a GPU's, and asking
/// for the GPU then fails here.
pub fn launch(width: u32, height: u32, renderer: browser::Renderer) -> io::Result<(Chrome, browser::Gpu)> {
    let mut chrome = Chrome::launch(width, height, renderer)?;
    let gpu = chrome.gpu()?;
    let software = ["SwiftShader", "llvmpipe", "lavapipe"];
    if renderer == browser::Renderer::Gpu && software.iter().any(|name| gpu.device.contains(name)) {
        return Err(io::Error::other(format!(
            "asked for the GPU, Chrome drew on {} ({}): the worker's Vulkan driver did not load",
            gpu.device, gpu.driver
        )));
    }
    Ok((chrome, gpu))
}

/// A scene as the page drew it.
pub struct Picture {
    pub png: Vec<u8>,
    /// What drawing it asked of the GPU: the same on every machine.
    pub counts: Counts,
    /// How long the scene took to load and draw here.
    pub seconds: f64,
    /// Where those seconds went, in order: the page and its wasm loaded
    /// until the first frame, the terrain loaded until the picture
    /// settled, and the screenshot. Printed, never recorded.
    pub phases: Vec<(&'static str, f64)>,
}

/// Loads the page with `query` and takes its picture once the terrain
/// is all there and the page has said what drawing it takes
/// (`app/src/measure.rs`).
pub fn draw(chrome: &mut Chrome, server: &Server, query: &str) -> io::Result<Picture> {
    let start = Instant::now();
    let mut phases = Vec::new();
    let mut lap = {
        let mut last = Instant::now();
        move |phases: &mut Vec<(&'static str, f64)>, name| {
            phases.push((name, last.elapsed().as_secs_f64()));
            last = Instant::now();
        }
    };
    chrome.open(&format!("http://localhost:{}/{query}", server.port))?;
    // The page writes the controls on its first frame (app/src/lib.rs).
    chrome.wait_for("document.body?.dataset.controls", chrome.patience())?;
    lap(&mut phases, "page and wasm to the first frame");
    let stats = chrome.wait_for("document.body?.dataset.stats", chrome.patience())?;
    lap(&mut phases, "terrain until settled");
    let counts = serde_json::from_str(stats.as_str().unwrap_or("")).map_err(io::Error::other)?;
    // Two more frames: the one that reported is on screen.
    chrome.evaluate(
        "new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))",
    )?;
    let png = chrome.screenshot()?;
    lap(&mut phases, "two frames and the screenshot");
    Ok(Picture {
        png,
        counts,
        seconds: start.elapsed().as_secs_f64(),
        phases,
    })
}

/// Sets another scene in the page that `draw` loaded and takes its
/// picture as `draw` does. A scene the page will not set in place
/// (another aircraft: `rescene` in app/src/lib.rs says which) is loaded
/// as a page of its own.
pub fn draw_next(chrome: &mut Chrome, server: &Server, query: &str) -> io::Result<Picture> {
    let start = Instant::now();
    match chrome.evaluate(&format!("window.ezfsScene({query:?})")) {
        Ok(_) => {}
        Err(e) if e.to_string().contains("another aircraft") || e.to_string().contains("another way of drawing") => return draw(chrome, server, query),
        Err(e) => return Err(e),
    }
    let stats = chrome.wait_for("document.body?.dataset.stats", chrome.patience())?;
    let settled = start.elapsed().as_secs_f64();
    let counts = serde_json::from_str(stats.as_str().unwrap_or("")).map_err(io::Error::other)?;
    // Two more frames: the one that reported is on screen.
    chrome.evaluate("new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))")?;
    let png = chrome.screenshot()?;
    Ok(Picture {
        png,
        counts,
        seconds: start.elapsed().as_secs_f64(),
        phases: vec![("the scene set in the page until settled", settled), ("two frames and the screenshot", start.elapsed().as_secs_f64() - settled)],
    })
}

/// Run before the page's own scripts: a promise that the page keeps
/// when it says its frames are there to be asked for (`driven`,
/// app/src/start.rs).
const DRIVEN: &str = "window.ezfsDriven = new Promise(done => \
    document.addEventListener('ezfs-driven', () => done(true), { once: true }));";

/// What films a clip in the page: see the file.
const FILM: &str = include_str!("film.js");

/// How a clip is encoded, by the browser's own encoder (WebCodecs).
#[derive(Clone, Debug, PartialEq)]
pub struct Encoding {
    /// The codec as WebCodecs names it, with its profile: "vp09.00.40.08".
    pub codec: String,
    /// The same codec as Matroska names it: "V_VP9".
    pub container: String,
    /// The quantiser every frame is encoded at, in the codec's own
    /// scale: 0 is its finest.
    pub quantizer: u32,
    /// WebCodecs' `latencyMode`: "quality" or "realtime".
    pub latency: String,
}

/// A clip as the page filmed it.
pub struct Clip {
    /// The file: WebM.
    pub video: Vec<u8>,
    pub record: Temporal,
    /// Where the seconds went, in order: see `film`.
    pub phases: Vec<(String, f64)>,
    /// How many of those phases are the loading, before the first frame
    /// was drawn, and how many after those are the filming, from the
    /// first frame drawn to the file put together.
    pub loading: usize,
    pub filming: usize,
    /// The encoders the browser offered, for the log.
    pub encoders: String,
    /// The GPU's time for each frame of the clip that was timed, as the
    /// frame's number and ms, in order; None where the browser does not
    /// measure it. See `Speed`.
    pub gpu_ms: Option<Vec<(usize, f64)>>,
    /// The canvas the frames were drawn on, pixels.
    pub canvas: (u32, u32),
    /// The frames asked for as pictures, by number, in order: PNG files
    /// of the canvas as it was given to the encoder.
    pub stills: Vec<(u32, Vec<u8>)>,
}

/// How many bytes of the clip are taken from the page at once: the
/// DevTools protocol carries them as text, in messages of limited size.
const SLICE: usize = 6_000_000;

/// Films a scene in motion: loads the page with `query`, which must
/// have `driven` and `stepped` in it, and has it film `frames` frames,
/// `rate` to a second when played: first the scene as it is loaded and
/// settled, then after each step. A frame is taken only of a complete
/// picture, so frame n is what the page draws n steps on and nothing
/// else: not how fast the frames were drawn or the terrain came in. And
/// nothing is paced by the clock. The page encodes the frames itself as
/// it draws them and makes the file, which is then taken from it in one
/// piece: `film.js`. The frames numbered in `stills` it also makes PNG
/// files of, from what it gives the encoder.
pub fn film(chrome: &mut Chrome, server: &Server, query: &str, frames: u32, rate: u32, encoding: &Encoding, stills: &[u32]) -> io::Result<Clip> {
    let start = Instant::now();
    chrome.before_every_page(DRIVEN)?;
    chrome.open(&format!("http://localhost:{}/{query}", server.port))?;
    chrome.evaluate("window.ezfsDriven")?;
    chrome.evaluate(FILM)?;
    let opened = start.elapsed().as_secs_f64();
    let options = serde_json::json!({
        "frames": frames,
        "rate": rate,
        "codec": encoding.codec,
        "container": encoding.container,
        "quantizer": encoding.quantizer,
        "latency": encoding.latency,
        "stills": stills,
    });
    let said = chrome.evaluate(&format!("window.ezfsFilm({options})"))?;
    chrome.refuse_recovered()?;
    let filmed = start.elapsed().as_secs_f64() - opened;
    let said: serde_json::Value = serde_json::from_str(said.as_str().unwrap_or("")).map_err(io::Error::other)?;

    let taking = Instant::now();
    let bytes = said["bytes"].as_u64().ok_or_else(|| io::Error::other("the page made no clip"))? as usize;
    let mut take = |array: &str, bytes: usize| -> io::Result<Vec<u8>> {
        let mut taken = Vec::with_capacity(bytes);
        while taken.len() < bytes {
            let slice = chrome.evaluate(&format!("{array}.subarray({}, {}).toBase64()", taken.len(), (taken.len() + SLICE).min(bytes)))?;
            let slice = base64::engine::general_purpose::STANDARD.decode(slice.as_str().unwrap_or("")).map_err(io::Error::other)?;
            if slice.is_empty() {
                return Err(io::Error::other(format!("the page gave none of {array}")));
            }
            taken.extend(slice);
        }
        Ok(taken)
    };
    let video = take("window.ezfsClip", bytes)?;
    let sizes: Vec<(u32, usize)> = serde_json::from_value(said["stills"].clone()).map_err(io::Error::other)?;
    if sizes.iter().map(|(n, _)| *n).ne(stills.iter().copied()) {
        return Err(io::Error::other(format!("asked for frames {stills:?} as pictures, the page made {sizes:?}")));
    }
    let pictures = sizes
        .iter()
        .enumerate()
        .map(|(k, &(n, bytes))| Ok((n, take(&format!("window.ezfsStills[{k}][1]"), bytes)?)))
        .collect::<io::Result<Vec<_>>>()?;
    let taken = taking.elapsed().as_secs_f64();
    let encoders = chrome.evaluate(&format!("window.ezfsEncoders(1280, 720, {rate})"))?.as_str().unwrap_or("").to_string();
    let encoders = format!("{encoders}; the clip's colours as its encoder has them: {}, {} key frames", said["colour"], said["key_frames"]);

    let record = temporal(&serde_json::from_value(said["counts"].clone()).map_err(io::Error::other)?, rate);
    let seconds = |value: &serde_json::Value| value.as_f64().unwrap_or(f64::NAN) / 1000.0;
    let (marks, spent) = (&said["marks"], &said["spent"]);
    let mut phases = vec![
        ("the page, its wasm and what it starts with fetched".to_string(), seconds(&marks["assets"])),
        ("the renderer made, its pipelines compiled".into(), seconds(&marks["renderer"]) - seconds(&marks["assets"])),
        ("the ground under the aircraft fetched".into(), seconds(&marks["ground"]) - seconds(&marks["renderer"])),
        ("until the page can be asked for a frame".into(), opened - seconds(&marks["ground"])),
        (
            format!(
                "terrain streamed and meshed, the exposure settled: {:.2} s of it in {} frames of the page, the rest waiting for what it asked for ({} requests, {:.1} MB, the last answered {:.2} s in)",
                seconds(&spent["settling_frames"]) - seconds(&spent["first_draw"]),
                spent["settling_calls"],
                said["requests"],
                said["fetched"].as_f64().unwrap_or(f64::NAN) / 1e6,
                seconds(&said["last_request"])
            ),
            seconds(&spent["settling"]) - seconds(&spent["first_draw"]),
        ),
    ];
    let loading = phases.len();
    let named = [
        ("the first frame drawn", "first_draw"),
        ("stepping and drawing the other frames", "drawing"),
        ("waiting for terrain between them", "terrain"),
        ("frames taken from the canvas and given to the encoder", "framing"),
        ("waiting for the encoder to take frames", "queue"),
        ("waiting for the GPU's times of the last frames", "gathering"),
        ("the encoder finishing after the last frame", "flushing"),
        ("the last frames decoded again and measured", "decoding"),
        ("the file put together", "muxing"),
    ];
    phases.extend(named.map(|(name, key)| (name.to_string(), seconds(&spent[key]))));
    let accounted: f64 = seconds(&spent["settling"]) - seconds(&spent["first_draw"]) + named.iter().map(|(_, key)| seconds(&spent[key])).sum::<f64>();
    phases.push(("the rest of filming".into(), filmed - accounted));
    let filming = named.len() + 1;
    phases.push((format!("the file taken from the page ({:.1} MB)", bytes as f64 / 1e6), taken));
    phases.push((
        "(beside the drawing, in the page's own time: frames measured)".into(),
        seconds(&spent["measuring"]),
    ));
    // Each kept frame's number, GPU time and its passes' times
    // (`ezfsGpuTimes`): the clip keeps the first two.
    let timed: Option<Vec<(usize, f64, serde_json::Value)>> = serde_json::from_value(said["gpu_ms"].clone()).map_err(io::Error::other)?;
    let gpu_ms = timed.map(|times| times.into_iter().map(|(n, ms, _)| (n, ms)).collect());
    let canvas = serde_json::from_value(said["canvas"].clone()).map_err(io::Error::other)?;
    Ok(Clip { video, record, phases, loading, filming, encoders, gpu_ms, canvas, stills: pictures })
}

/// How much a clip's picture changes from frame to frame: what
/// `<scene>.clip.json`, beside the clip, holds. It is measured from the
/// clip as encoded, decoded again, so it is of what is watched; and of
/// its luma, in the levels of the file (8 bits: 219 from black to white
/// where the range is limited, as the encoder says it is). Nothing is
/// compensated for: a camera flying over a sharp picture changes every
/// pixel honestly, so the numbers rank clips and show where to look
/// first, and do not say that anything is wrong.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Temporal {
    pub frames: usize,
    /// Frames a second.
    pub rate: u32,
    pub width: usize,
    pub height: usize,
    /// |frame n+1 - frame n| over every pixel and every pair of frames:
    /// what moves, flicker or not.
    pub change: Spread,
    /// |frame n+1 - 2 frame n + frame n-1| / 2 over every pixel and
    /// every three frames: how far a pixel is from half-way between the
    /// frames before and after. Steady change, a gradient gliding past,
    /// comes to nothing here; a pixel that goes up and comes back, which
    /// is what shimmer and crawling edges are made of, counts in full.
    pub flicker: Spread,
    /// The share of pixels whose flicker is more than `FLICKERING`
    /// levels, over every three frames.
    pub flickering: f64,
    /// The largest mean flicker of any three frames, and the middle
    /// one's number: where a pop would be.
    pub worst: f64,
    pub worst_frame: usize,
    /// Pairs of frames that are the same picture exactly. In a clip of
    /// a scene in motion these are frames that were not drawn anew.
    pub identical: usize,
}

/// The mean, the 99th percentile and the largest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spread {
    pub mean: f64,
    pub p99: f64,
    pub max: f64,
}

/// A flicker of more than this, levels of 255, makes a pixel count as
/// flickering: twice what a still picture may differ by from its
/// reference in a channel (`CHANNEL_TOLERANCE`). `film.js` counts by it.
pub const FLICKERING: f64 = 8.0;

/// What the page counted of a clip's decoded frames (`meter` in
/// `film.js`): how many pixels changed by each number of levels from
/// one frame to the next (`change[d]`), how many were each number of
/// half levels from half-way between the frames before and after
/// (`flicker[d]`), the mean of that for each three frames, in levels,
/// and how many pixels flickered and pairs were identical.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Counted {
    pub frames: usize,
    pub width: usize,
    pub height: usize,
    pub identical: usize,
    pub flickering: u64,
    pub change: Vec<u64>,
    pub flicker: Vec<u64>,
    pub means: Vec<f64>,
}

/// A spread from a histogram: `histogram[i]` values of `i * step`.
fn spread(histogram: &[u64], step: f64) -> Spread {
    let n: u64 = histogram.iter().sum();
    if n == 0 {
        return Spread::default();
    }
    let total: f64 = histogram.iter().enumerate().map(|(value, count)| value as f64 * step * *count as f64).sum();
    let mut below = 0;
    let p99 = histogram.iter().position(|count| {
        below += count;
        below as f64 >= 0.99 * n as f64
    });
    Spread {
        mean: total / n as f64,
        p99: p99.unwrap_or(0) as f64 * step,
        max: histogram.iter().rposition(|count| *count > 0).unwrap_or(0) as f64 * step,
    }
}

/// A clip's record from what the page counted.
pub fn temporal(counted: &Counted, rate: u32) -> Temporal {
    let triples: u64 = counted.flicker.iter().sum();
    let worst = counted.means.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1));
    Temporal {
        frames: counted.frames,
        rate,
        width: counted.width,
        height: counted.height,
        change: spread(&counted.change, 1.0),
        flicker: spread(&counted.flicker, 0.5),
        flickering: counted.flickering as f64 / triples.max(1) as f64,
        worst: worst.map_or(0.0, |(_, mean)| mean),
        // The first mean is of frames 0 to 2, whose middle is frame 1.
        worst_frame: worst.map_or(0, |(n, _)| n + 1),
        identical: counted.identical,
    }
}

/// What `<scene>.clip.json`, beside a clip, holds: how much its picture
/// changes from frame to frame, and how fast the GPU drew its frames.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filmed {
    #[serde(flatten)]
    pub temporal: Temporal,
    /// None where the browser does not time the GPU.
    pub speed: Option<Speed>,
}

/// How fast the GPU drew a clip's frames: the renderer's own work on
/// the GPU for each frame, from WebGPU's timestamp queries, from the
/// start of its first pass to the end of its last, as `/bench` measures
/// it (`render::Stats::gpu_ms`, `gpu::Timing`). Taking each frame from
/// the canvas and encoding it are not in it, nor anything else the page
/// or the browser does: it is what the frame rate would be if the GPU
/// were all there was to it.
///
/// It is of the machine that filmed, which for the `gpu` renderer is the
/// rented GPU worker (an RTX 3060), not of any machine anyone flies on;
/// those are measured by `/bench` into `perf/`, and these never go
/// there. On the worker other clips or pictures may be drawn on the same
/// GPU at the same time, by other Chromes, and a pass the GPU set aside
/// for another's work is timed with that work in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Speed {
    /// What drew: the GPU and its driver as Chrome names them, and the
    /// browser and its version.
    pub device: String,
    pub driver: String,
    pub browser: String,
    /// The canvas, pixels.
    pub width: u32,
    pub height: u32,
    /// Of how many frames of the clip. `ms.count` says how many were
    /// counted: not the first `WARM_UP`, nor a frame drawn while the
    /// times of four others were still on their way back from the GPU,
    /// which is not timed.
    pub frames: u32,
    /// The GPU's time for a frame, ms, over the frames counted: median,
    /// 95th percentile, longest, and the number of the frame that took
    /// longest.
    /// Chrome gives timestamps to 0.1 ms unless started with WebGPU's
    /// developer features, as the gallery's Chrome on the GPU is.
    pub ms: perf::Distribution,
    pub slowest_frame: usize,
    /// The frames a second those come to, uncapped: 1000 / ms.
    pub fps: Rates,
    /// And on a display of 60 Hz that shows a frame only at a refresh:
    /// 60 over the whole refreshes a frame of that length takes.
    pub fps_at_60_hz: Rates,
    /// Each frame's time, ms, in order, the warm-up's too; null for one
    /// not timed.
    pub frame_ms: Vec<Option<f64>>,
}

/// Frames a second for each of a `perf::Distribution`'s times: the
/// median's, the 95th percentile's and the longest's.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rates {
    pub median: f64,
    pub p95: f64,
    pub worst: f64,
}

/// The first frames of a clip, which are timed but not counted in its
/// `Speed`: the GPU is still coming up to speed after waiting for the
/// terrain, and the first frame takes several times as long as those
/// after it. As many as `/bench` leaves out (`WARM_UP` in
/// app/src/measure.rs).
pub const WARM_UP: usize = 10;

/// The display refresh `Speed::fps_at_60_hz` is held to, Hz.
pub const REFRESH: f64 = 60.0;

/// How fast a clip's frames were drawn, from the GPU's time for each that
/// was timed, by the frame's number, of `frames` in the clip; None if
/// none was.
pub fn speed(gpu_ms: &[(usize, f64)], frames: u32, canvas: (u32, u32), drawn_on: &DrawnOn, browser: &str) -> Option<Speed> {
    let counted = || gpu_ms.iter().filter(|(n, _)| *n >= WARM_UP);
    let times: Vec<f64> = counted().map(|(_, ms)| *ms).collect();
    let ms = perf::distribution(&times)?;
    let slowest_frame = counted().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |(n, _)| *n);
    let mut frame_ms = vec![None; frames as usize];
    for &(n, ms) in gpu_ms {
        if let Some(slot) = frame_ms.get_mut(n) {
            *slot = Some(ms);
        }
    }
    let rates = |rate: &dyn Fn(f64) -> f64| Rates {
        median: rate(ms.median),
        p95: rate(ms.p95),
        worst: rate(ms.max),
    };
    // A frame of no measurable length still takes a refresh.
    // A frame of exactly a refresh takes one, whatever the rounding.
    let refreshes = |ms: f64| (ms * REFRESH / 1000.0 - 1e-9).ceil().max(1.0);
    Some(Speed {
        device: drawn_on.device.clone(),
        driver: drawn_on.driver.clone(),
        browser: browser.into(),
        width: canvas.0,
        height: canvas.1,
        frames,
        fps: rates(&|ms| if ms > 0.0 { 1000.0 / ms } else { f64::INFINITY }),
        fps_at_60_hz: rates(&|ms| REFRESH / refreshes(ms)),
        ms,
        slowest_frame,
        frame_ms,
    })
}

impl std::fmt::Display for Speed {
    /// One line: "GPU 2.31 ms median, 2.80 p95, 4.12 worst: 433 / 357 / 243 fps uncapped, 60 / 60 / 60 at 60 Hz (179 of 180 frames timed, 1280x720, ...)".
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let Speed { ms, fps, fps_at_60_hz: at60, .. } = self;
        write!(
            f,
            "GPU {:.2} ms median, {:.2} p95, {:.2} worst (frame {}): {:.0} / {:.0} / {:.0} fps uncapped, {:.0} / {:.0} / {:.0} at 60 Hz ({} of {} frames counted, {}x{}, {}, driver {}, {})",
            ms.median, ms.p95, ms.max, self.slowest_frame, fps.median, fps.p95, fps.worst, at60.median, at60.p95, at60.worst,
            ms.count, self.frames, self.width, self.height, self.device, self.driver, self.browser,
        )
    }
}

/// What a scene was drawn on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DrawnOn {
    /// `--//gallery:renderer`: "gpu" or "software".
    pub renderer: String,
    /// The GPU as Chrome names it, and its driver: `browser::Gpu`.
    /// Pictures differ between GPU models and between drivers.
    pub device: String,
    pub driver: String,
}

impl DrawnOn {
    pub fn new(renderer: browser::Renderer, gpu: &browser::Gpu) -> DrawnOn {
        DrawnOn {
            renderer: renderer.name().into(),
            device: gpu.device.clone(),
            driver: gpu.driver.clone(),
        }
    }
}

impl DrawnOn {
    /// Whether `other` was drawn with the same driver: the numbers of the
    /// version, so that "NVIDIA 615.71.9.0" is "NVIDIA 615.71.09.0".
    pub fn same_driver(&self, other: &DrawnOn) -> bool {
        let numbers = |driver: &str| -> Option<Vec<u32>> { driver.split_whitespace().last()?.split('.').map(|n| n.parse().ok()).collect() };
        match (numbers(&self.driver), numbers(&other.driver)) {
            (Some(a), Some(b)) => a == b,
            _ => self.driver == other.driver,
        }
    }
}

impl std::fmt::Display for DrawnOn {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "the {} renderer, {}, driver {}", self.renderer, self.device, self.driver)
    }
}

/// What `draw --counts` writes: the counts, and what drew them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drawn {
    pub counts: Counts,
    pub drawn_on: DrawnOn,
}

/// What `/bench` (web/bench.html) says when it stops: done, with its
/// report, or failed, with why.
pub const BENCH_OUTCOME: &str =
    "document.body?.dataset.report !== undefined ? 'done' : document.body?.dataset.failed !== undefined ? 'failed: ' + document.body.dataset.failed : null";

/// Waits up to `limit` for `/bench` in `chrome` to finish, and reads
/// the report it left in the page (`data-report`), refusing anything
/// that is not exactly one (`perf::parse`). Err says why there is none.
pub fn bench_report(chrome: &mut Chrome, limit: Duration) -> io::Result<Report> {
    let outcome = chrome.wait_for(BENCH_OUTCOME, limit)?;
    if outcome.as_str() != Some("done") {
        return Err(io::Error::other(format!("the benchmark did not finish: {outcome}")));
    }
    let json = chrome.evaluate("document.body.dataset.report")?;
    perf::parse(json.as_str().unwrap_or_default().as_bytes()).map_err(io::Error::other)
}

/// Writes `report` into `dir` as `perf/` keeps it: `<perf::slug>.json`,
/// pretty JSON with a newline after. Returns the file.
pub fn save_report(dir: &Path, report: &Report) -> io::Result<std::path::PathBuf> {
    std::fs::create_dir_all(dir)?;
    let file = dir.join(format!("{}.json", perf::slug(report)));
    std::fs::write(&file, serde_json::to_string_pretty(report).map_err(io::Error::other)? + "\n")?;
    Ok(file)
}

/// What the page logged that should never be logged.
pub fn problems(chrome: &Chrome) -> Vec<&String> {
    problems_in(&chrome.console)
}

/// `problems` among the console lines of any browser.
pub fn problems_in(console: &[String]) -> Vec<&String> {
    console
        .iter()
        .filter(|line| {
            line.contains("panicked")
                || line.starts_with("uncaught")
                // WebGPU's validation errors, as Chrome logs them: a shader
                // that does not compile leaves its pipeline invalid, and
                // the frame drawn without it.
                || line.contains("is invalid due to a previous error")
                || line.contains("Error while parsing WGSL")
                // And as Firefox logs them: wgpu's and naga's words.
                || line.contains("Validation Error")
                || line.contains("Shader module creation failed")
        })
        .collect()
}

/// What a device with a benchmark in `perf/` is predicted to take over
/// a scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Predicted {
    /// The benchmark's file in `perf/`, without `.json`.
    pub device: String,
    /// When that benchmark was run.
    pub measured: String,
    /// GPU time of the scene at the size of its picture, ms: the model
    /// of `perf::model`, fitted to the benchmark, on this record's counts.
    pub gpu_ms: f64,
    /// The same with the scene filling the device's own window, whose
    /// size is `screen`, device pixels: `gpu_ms` times how much longer
    /// that device took at that size (`perf::model::screen_factor`).
    /// Absent if the benchmark was not run at both sizes.
    pub screen_gpu_ms: Option<f64>,
    pub screen: Option<(u32, u32)>,
    /// Whether the budget holds it: a device one flies on, not a machine
    /// benchmarked from outside, the rented GPU worker (`perf::Host`).
    #[serde(default = "held")]
    pub budgeted: bool,
}

fn held() -> bool {
    true
}

/// What drawing a scene takes. See the top of this file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// The graphics API, as the page names it: "WebGPU".
    pub backend: String,
    /// The renderer, the GPU and the driver that drew the picture. The
    /// counts do not depend on them; the picture does. Absent from
    /// records older than the GPU renderer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawn_on: Option<DrawnOn>,
    /// The picture, pixels.
    pub width: u32,
    pub height: u32,
    pub triangles: u64,
    pub draw_calls: u32,
    /// The render targets, and the meshes and tables the frame is drawn
    /// from, MiB (`render::Stats::drawn_bytes`).
    pub memory_mib: u64,
    /// Bytes of render target a frame's passes write between them.
    pub bytes_written: u64,
    /// How many times over the picture the scene's pass shades it, and
    /// the shader operations a frame runs: `perf::Counts::overdraw` and
    /// `fragment_operations`. Absent where shading was not counted: the
    /// page counts it only when asked to, with `?overdraw`.
    pub overdraw: Option<f64>,
    pub fragment_operations: Option<u64>,
    /// Of `triangles` and `draw_calls`, those of the landmarks' shadow
    /// maps: `perf::Counts::shadow_triangles`. Absent from records older
    /// than the maps.
    #[serde(default)]
    pub shadow_triangles: u64,
    #[serde(default)]
    pub shadow_draw_calls: u32,
    /// The frame pass by pass and draw by draw: `perf::Pass`, `perf::Draw`.
    pub passes: Vec<perf::Pass>,
    pub draws: Vec<perf::Draw>,
    /// One entry for each device with a benchmark that a model can be
    /// fitted to. Empty when there is none.
    pub predicted: Vec<Predicted>,
    /// The triangles of the ordinary buildings drawn, by their tiles'
    /// level: `perf::Counts::buildings`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub buildings: std::collections::BTreeMap<u8, u64>,
    /// `perf::Counts::terrain`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub terrain: std::collections::BTreeMap<String, u64>,
}

fn hundredths(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// A scene's record from its counts and the benchmarks there are, each
/// with the name of its file.
pub fn record(counts: &Counts, drawn_on: &DrawnOn, benchmarks: &[(String, Report)]) -> Record {
    let predicted = benchmarks.iter().filter_map(|(device, report)| {
        let gpu_ms = perf::model::fit(report)?.predict(counts)?;
        let factor = perf::model::screen_factor(report);
        Some(Predicted {
            device: device.clone(),
            measured: report.time.clone(),
            gpu_ms: hundredths(gpu_ms),
            screen_gpu_ms: factor.map(|factor| hundredths(gpu_ms * factor)),
            screen: factor.and(perf::model::screen_size(report)),
            budgeted: report.host.is_none(),
        })
    });
    Record {
        backend: counts.backend.clone(),
        drawn_on: Some(drawn_on.clone()),
        width: counts.width,
        height: counts.height,
        triangles: counts.triangles(),
        draw_calls: counts.draw_calls(),
        memory_mib: counts.memory_mib,
        bytes_written: counts.bytes_written(),
        overdraw: counts.overdraw().map(|overdraw| (overdraw * 1000.0).round() / 1000.0),
        fragment_operations: counts.fragment_operations().map(|operations| operations.round() as u64),
        shadow_triangles: counts.shadow_triangles(),
        shadow_draw_calls: counts.shadow_draw_calls(),
        passes: counts.passes.clone(),
        draws: counts.draws.clone(),
        predicted: predicted.collect(),
        buildings: counts.buildings.clone(),
        terrain: counts.terrain.clone(),
    }
}

/// The most a count of a scene's record may grow over the accepted
/// record, `reference/<renderer>/<scene>.json`, as a share of it: 10 %.
/// A new landmark adds a draw or two and some thousands of triangles to
/// the scenes that see it; that is less. A change that grows a scene by
/// more is a change somebody looks at: the test fails, and accepting the
/// references makes the new counts the scene's record. Growth is
/// rounded up to a whole count, so that a count may always grow by one.
pub const GROWTH: f64 = 0.10;

/// The counts held to the accepted record, as they are named in it.
pub const COUNTS: [&str; 6] = ["triangles", "draw_calls", "shadow_triangles", "shadow_draw_calls", "memory_mib", "fragment_operations"];

/// A count of the record by its name in `COUNTS`. None where it was not
/// counted.
pub fn count(record: &Record, name: &str) -> Option<u64> {
    match name {
        "triangles" => Some(record.triangles),
        "draw_calls" => Some(record.draw_calls as u64),
        "shadow_triangles" => Some(record.shadow_triangles),
        "shadow_draw_calls" => Some(record.shadow_draw_calls as u64),
        "memory_mib" => Some(record.memory_mib),
        "fragment_operations" => record.fragment_operations,
        _ => panic!("no count {name}"),
    }
}

/// The most `accepted` may grow to: `GROWTH`, rounded up.
pub fn grown(accepted: u64) -> u64 {
    (accepted as f64 * (1.0 + GROWTH)).ceil() as u64
}

/// A device class the game is made to run on: `render::memory::Target`,
/// as `//render:devices` writes it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Device {
    pub name: String,
    pub memory_mib: u64,
    /// Words of its benchmark's file name in perf/.
    pub adapters: Vec<String>,
}

/// The device a benchmark in perf/ is of, by the name of its file.
pub fn device_of<'a>(benchmark: &str, devices: &'a [Device]) -> Option<&'a Device> {
    devices.iter().find(|device| device.adapters.iter().any(|word| benchmark.contains(word.as_str())))
}

/// What every scene is held to, whatever it draws: declared once, in
/// `gallery/BUILD.bazel`. Every limit is on the field of `Record` of the
/// same name, except the last two. The counts are held to the scene's
/// accepted record instead (`GROWTH`), and its memory to its device's.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    /// The device class the scene is made for, by name: its memory is
    /// the most the scene may hold.
    pub device: String,
    pub bytes_written: u64,
    pub overdraw: f64,
    /// The largest fragment shader of any draw, in operations, a loop's
    /// body once.
    pub shader_operations: u32,
    /// The most samples a pixel of a marching draw may take on average,
    /// along its ray and towards the light: `perf::Draw::march_steps`
    /// and `light_steps`.
    pub march_steps: f64,
    pub light_steps: f64,
    /// The most operations a fragment of any draw may run on average,
    /// every trip of every loop counted: `perf::Draw::work`.
    pub fragment_work: f64,
    /// The longest any device with a benchmark may be predicted to take
    /// over the scene, ms of GPU time: filling its own window where the
    /// benchmark says what that costs, at the picture's size otherwise.
    pub gpu_ms: f64,
}

/// How a record stands against a budget.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Check {
    /// What is over budget. Empty if the scene is within it.
    pub over: Vec<String>,
    /// What could not be checked, and why.
    pub notes: Vec<String>,
}

/// Holds a record to a budget, to the memory of the scene's device and
/// to the scene's accepted record, if it has one. The devices are those
/// of `//render:devices`; the Steam Deck's benchmark is the first that
/// the GPU time is held to.
pub fn check(record: &Record, budget: &Budget, accepted: Option<&Record>, devices: &[Device]) -> Check {
    let mut check = Check::default();
    let mut limit = |name: &str, value: Option<f64>, most: f64| match value {
        Some(value) if value > most => check.over.push(format!("{name}: {value} is over the budget of {most}")),
        Some(_) => {}
        None => check.notes.push(format!("{name}: not counted, so not checked")),
    };
    let device = devices.iter().find(|device| device.name == budget.device);
    match device {
        Some(device) => limit(&format!("memory_mib on the {}", device.name), Some(record.memory_mib as f64), device.memory_mib as f64),
        None => panic!("no device class {} in //render:devices", budget.device),
    }
    limit("bytes_written", Some(record.bytes_written as f64), budget.bytes_written as f64);
    limit("overdraw", record.overdraw, budget.overdraw);
    for draw in &record.draws {
        let name = format!("shader_operations of {}", draw.name);
        limit(&name, Some(draw.operations as f64), budget.shader_operations as f64);
        if draw.march_steps.is_some() || draw.light_steps.is_some() {
            limit(&format!("march_steps of {}", draw.name), draw.march_steps, budget.march_steps);
            limit(&format!("light_steps of {}", draw.name), draw.light_steps, budget.light_steps);
        }
        if let Some(work) = draw.work {
            limit(&format!("fragment_work of {}", draw.name), Some(work), budget.fragment_work);
        }
    }
    // The Steam Deck's benchmarks first, then the others in the order of
    // their names.
    let mut predicted: Vec<&Predicted> = record.predicted.iter().filter(|predicted| predicted.budgeted).collect();
    predicted.sort_by_key(|predicted| device_of(&predicted.device, devices).is_none_or(|device| device.name != "steam-deck"));
    for predicted in &predicted {
        let (ms, size) = match (predicted.screen_gpu_ms, predicted.screen) {
            (Some(ms), Some((width, height))) => (ms, format!("{width}x{height}")),
            _ => (predicted.gpu_ms, format!("{}x{}", record.width, record.height)),
        };
        limit(&format!("gpu_ms predicted for {} at {size}", predicted.device), Some(ms), budget.gpu_ms);
    }
    if !predicted.iter().any(|predicted| device_of(&predicted.device, devices).is_some_and(|device| device.name == "steam-deck")) {
        check.notes.push(
            "gpu_ms on the Steam Deck: not checked. perf/ has no benchmark of the Deck: \
             open /bench on the Deck and save its report in perf/ (gallery/README.md, \"Performance\")."
                .into(),
        );
    }
    match accepted {
        Some(accepted) => {
            for name in COUNTS {
                match (count(record, name), count(accepted, name)) {
                    (Some(now), Some(then)) if now > grown(then) => check.over.push(format!(
                        "{name}: {now} is {:+.1} % over the accepted record's {then}, more than {} %",
                        100.0 * (now as f64 / then.max(1) as f64 - 1.0),
                        100.0 * GROWTH
                    )),
                    (Some(_), Some(_)) => {}
                    _ => check.notes.push(format!("{name}: not counted in this record or the accepted one, so not compared")),
                }
            }
        }
        None => check.notes.push("no accepted record: the counts are not compared".into()),
    }
    check
}

/// A table of the scenes whose counts changed from the accepted record
/// to the new one: a line a scene, `name: then -> now (share)` for each
/// count that changed. Empty if none did. `scenes` holds each scene's
/// name, accepted record (None for a new scene) and new record.
pub fn cost_changes(scenes: &[(String, Option<Record>, Record)]) -> String {
    let mut out = String::new();
    for (scene, then, now) in scenes {
        let Some(then) = then else {
            out += &format!("{scene:<32} new: {} triangles, {} draws, {} MiB\n", now.triangles, now.draw_calls, now.memory_mib);
            continue;
        };
        let changed: Vec<String> = COUNTS
            .iter()
            .filter_map(|name| match (count(then, name), count(now, name)) {
                (Some(a), Some(b)) if a != b => {
                    let share = if a == 0 { "new".to_string() } else { format!("{:+.1} %", 100.0 * (b as f64 / a as f64 - 1.0)) };
                    Some(format!("{name} {a} -> {b} ({share})"))
                }
                _ => None,
            })
            .collect();
        if !changed.is_empty() {
            out += &format!("{scene:<32} {}\n", changed.join(", "));
        }
    }
    out
}

/// The largest share of differing pixels (`CHANNEL_TOLERANCE`) that
/// still counts as the same picture: 184 pixels of the gallery's 1280 by
/// 720, a patch 14 pixels square. Above zero because a picture is not
/// quite bit-exact from one drawing to the next, nor between GPUs and
/// drivers, on the edges of triangles: an RTX 3060 drawing the gallery
/// again differs from its references in at most 0.005 % of pixels by
/// more than 4 levels (kpao-cockpit), and in none at all in most scenes.
pub const SAME: f64 = 0.0002;

/// The most the mean of a channel may move, of 255, and still be the
/// same picture. Differences of drawing are scattered and of either
/// sign, and come to a thousandth of a level on average; a change of
/// exposure, colour or haze moves the whole picture one way, and may be
/// too small at each pixel to count.
pub const SHIFT: f64 = 0.1;

/// Decodes a PNG to its width and its pixels as RGB, row by row.
pub fn pixels(file: &[u8]) -> Result<(usize, Vec<[u8; 3]>), String> {
    let mut reader = png::Decoder::new(io::Cursor::new(file))
        .read_info()
        .map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("too large")?;
    let mut buffer = vec![0; size];
    let info = reader.next_frame(&mut buffer).map_err(|e| e.to_string())?;
    if info.bit_depth != png::BitDepth::Eight || info.color_type.samples() < 3 {
        return Err("not an 8-bit colour picture".into());
    }
    let rgb = buffer[..info.buffer_size()]
        .chunks_exact(info.color_type.samples())
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    Ok((info.width as usize, rgb))
}

/// A channel differing by more than this, of 255, makes a pixel different.
pub const CHANNEL_TOLERANCE: u8 = 4;

/// How two pictures differ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Difference {
    /// The share of pixels with a channel more than `CHANNEL_TOLERANCE`
    /// apart.
    pub share: f64,
    /// How far the mean of each channel moved, red, green and blue, of
    /// 255: the second picture's less the first's.
    pub shift: [f64; 3],
}

impl Difference {
    /// Whether the two are the same picture: few pixels differ, and the
    /// picture as a whole has not moved.
    pub fn same(&self) -> bool {
        self.share <= SAME && self.shift.iter().all(|s| s.abs() <= SHIFT)
    }
}

impl std::fmt::Display for Difference {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [r, g, b] = self.shift;
        write!(
            f,
            "{:.3}% of pixels differ (the same picture allows {:.3}%), the mean moved by {r:+.3} {g:+.3} {b:+.3} levels (allows {SHIFT})",
            self.share * 100.0,
            SAME * 100.0
        )
    }
}

/// How two pictures differ, or an error if they cannot be compared.
pub fn difference(a: &[u8], b: &[u8]) -> Result<Difference, String> {
    let (width_a, a) = pixels(a)?;
    let (width_b, b) = pixels(b)?;
    if width_a != width_b || a.len() != b.len() {
        return Err("the pictures differ in size".into());
    }
    let differing = a
        .iter()
        .zip(&b)
        .filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > CHANNEL_TOLERANCE))
        .count();
    let n = a.len().max(1) as f64;
    let shift = [0, 1, 2].map(|c| a.iter().zip(&b).map(|(p, q)| q[c] as f64 - p[c] as f64).sum::<f64>() / n);
    Ok(Difference { share: differing as f64 / n, shift })
}

/// The gap between the two pictures of `side_by_side`, pixels, and
/// between those of a `sheet`.
const GAP: usize = 16;

/// One picture of `pictures` in rows of `columns`, left to right and
/// then down, each in a cell as large as the largest, on black, as a PNG
/// file. Each is a PNG file.
pub fn sheet(pictures: &[Vec<u8>], columns: usize) -> Result<Vec<u8>, String> {
    let pictures = pictures.iter().map(|file| pixels(file)).collect::<Result<Vec<_>, _>>()?;
    let columns = columns.clamp(1, pictures.len().max(1));
    let rows = pictures.len().div_ceil(columns).max(1);
    let cell_width = pictures.iter().map(|(w, _)| *w).max().unwrap_or(1);
    let cell_height = pictures.iter().map(|(w, p)| p.len() / w).max().unwrap_or(1);
    let (width, height) = (columns * cell_width + (columns - 1) * GAP, rows * cell_height + (rows - 1) * GAP);
    let mut rgb = vec![0u8; width * height * 3];
    for (k, (picture_width, picture)) in pictures.iter().enumerate() {
        let (x0, y0) = ((k % columns) * (cell_width + GAP), (k / columns) * (cell_height + GAP));
        for (y, row) in picture.chunks_exact(*picture_width).enumerate() {
            let at = ((y0 + y) * width + x0) * 3;
            rgb[at..at + picture_width * 3].copy_from_slice(row.as_flattened());
        }
    }
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(file)
}

/// One picture with `left` and `right` next to each other on black, as
/// a PNG file. Both are PNG files; they need not be the same size.
pub fn side_by_side(left: &[u8], right: &[u8]) -> Result<Vec<u8>, String> {
    let (left_width, left) = pixels(left)?;
    let (right_width, right) = pixels(right)?;
    let (left_height, right_height) = (left.len() / left_width, right.len() / right_width);
    let (width, height) = (left_width + GAP + right_width, left_height.max(right_height));
    let mut rgb = vec![0u8; width * height * 3];
    for (picture, picture_width, x0) in [(&left, left_width, 0), (&right, right_width, left_width + GAP)] {
        for (y, row) in picture.chunks_exact(picture_width).enumerate() {
            let at = (y * width + x0) * 3;
            rgb[at..at + picture_width * 3].copy_from_slice(row.as_flattened());
        }
    }
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each benchmark in perf/ reads, and is written back to the byte
    /// as `bench_worker` wrote it; and a report saved as a timing test
    /// saves one has the file's name and reads back as the same report.
    /// The server wrote them so until 2026-12-04 (`save_benchmark`).
    #[test]
    fn a_saved_report_is_named_and_written_as_before() {
        let dir = std::path::PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("perf");
        let files = std::env::var("MEASUREMENTS").expect("set by the build");
        for file in files.split_whitespace() {
            let bytes = std::fs::read(file).unwrap();
            let report = perf::parse(&bytes).unwrap_or_else(|e| panic!("{file}: {e}"));
            assert_eq!(format!("{}\n", serde_json::to_string(&report).unwrap()).as_bytes(), bytes, "{file}");
            let saved = save_report(&dir, &report).unwrap();
            assert_eq!(saved.file_name(), Path::new(file).file_name(), "{file}");
            // Pretty, a whole report can be over `perf::MAX_BYTES`, as
            // the server's could: read back without the limit.
            assert_eq!(serde_json::from_slice::<Report>(&std::fs::read(&saved).unwrap()).unwrap(), report, "{file}");
        }
    }

    fn counts(coverage: Option<f64>) -> Counts {
        let pass = |name: &str, triangles, draw_calls, bytes_written| perf::Pass {
            name: name.into(),
            draw_calls,
            triangles,
            pixels: 1000,
            samples: 1,
            bytes_written,
        };
        let draw = |name: &str, pass: &str, operations, coverage: Option<f64>| perf::Draw {
            name: name.into(),
            pass: pass.into(),
            operations,
            texture_reads: 0,
            coverage,
            march_steps: None,
            light_steps: None,
            // The terrain's loops run 50 operations more than its size.
            work: coverage.filter(|_| name != "tonemap").map(|_| operations as f64 + if name == "terrain" { 50.0 } else { 0.0 }),
            triangles: 0,
        };
        Counts {
            backend: "WebGPU".into(),
            width: 40,
            height: 25,
            memory_mib: 300,
            passes: vec![pass("scene", 2_000_000, 200, 56_000), pass("tonemap", 1, 1, 4000)],
            draws: vec![
                draw("terrain", "scene", 150, coverage),
                draw("sky", "scene", 50, coverage.map(|_| 0.5)),
                draw("tonemap", "tonemap", 30, Some(1.0)),
                // A shadow map: no fragment shader, and never counted.
                draw("shadow", "shadow", 0, None),
            ],
            buildings: Default::default(),
            terrain: Default::default(),
            pavement: Default::default(),
            refused_tiles: 0,
        }
    }

    fn budget() -> Budget {
        Budget {
            device: "steam-deck".into(),
            bytes_written: 60_000,
            overdraw: 2.0,
            shader_operations: 200,
            march_steps: 40.0,
            light_steps: 60.0,
            fragment_work: 250.0,
            gpu_ms: 16.6,
        }
    }

    fn devices() -> Vec<Device> {
        vec![
            Device { name: "steam-deck".into(), memory_mib: 400, adapters: vec!["custom-gpu-0932".into()] },
            Device { name: "laptop".into(), memory_mib: 4000, adapters: vec![] },
        ]
    }

    /// Holds a record with no accepted record.
    fn alone(record: &Record, budget: &Budget) -> Check {
        check(record, budget, None, &devices())
    }

    /// A benchmark of a device that takes `ms_per_triangle` a triangle
    /// and nothing else, and whose window makes for three times the
    /// triangles of a picture.
    fn benchmark(ms_per_triangle: f64) -> Report {
        let run = |scene: &str, size, triangles: u64| {
            let mut counts = counts(Some(1.0));
            counts.passes[0].triangles = triangles;
            let ms = perf::distribution(&[triangles as f64 * ms_per_triangle]).unwrap();
            perf::Run {
                scene: scene.into(),
                size,
                result: perf::Measured {
                    counts,
                    frames: 1,
                    gpu_ms: Some(ms),
                    throughput_ms: ms,
                    cpu_ms: ms,
                    rounds: vec![ms.median],
                    slowest: None,
                    pass_gpu_ms: None,
                    cpu_laps_ms: None,
                },
            }
        };
        Report {
            time: "2026-11-24T10:00:00.000Z".into(),
            user_agent: "test".into(),
            browser: "test".into(),
            adapter: None,
            device_pixel_ratio: 1.0,
            host: None,
            build: perf::Build { compilation_mode: "opt".into(), opt_level: "3".into(), wasm_opt: None, hot_reload: false, id: None },
            timestamp_quantum_ms: None,
            runs: vec![
                run("a", perf::Size::Picture, 1_000_000),
                run("b", perf::Size::Picture, 2_000_000),
                run("a", perf::Size::Screen, 3_000_000),
            ],
        }
    }

    #[test]
    fn a_record_is_the_counts_and_what_they_come_to() {
        let record = record(&counts(Some(1.2)), &DrawnOn::default(), &[]);
        assert_eq!((record.triangles, record.draw_calls, record.bytes_written), (2_000_001, 201, 60_000));
        assert_eq!(record.overdraw, Some(1.7));
        // 1.2 times over 1000 pixels at the 200 operations the terrain
        // ran, half of them at 50, the tone curve once at its size of
        // 30, and the shadow map nothing.
        assert_eq!(record.fragment_operations, Some(240_000 + 25_000 + 30_000));
        assert_eq!(record.predicted, []);
        let check = alone(&record, &budget());
        assert_eq!(check.over, [] as [String; 0]);
        assert!(check.notes.iter().any(|note| note.contains("no benchmark of the Deck")), "{:?}", check.notes);
        assert!(check.notes.iter().any(|note| note.contains("no accepted record")), "{:?}", check.notes);
    }

    #[test]
    fn each_limit_is_held() {
        let record = record(&counts(Some(1.2)), &DrawnOn::default(), &[]);
        let over = |budget: Budget| alone(&record, &budget).over;
        let named = |budget: Budget, name: &str| {
            let over = over(budget);
            assert!(over.len() == 1 && over[0].starts_with(name), "{name}: {over:?}");
        };
        named(Budget { bytes_written: 59_999, ..budget() }, "bytes_written");
        named(Budget { overdraw: 1.6, ..budget() }, "overdraw");
        named(Budget { shader_operations: 149, ..budget() }, "shader_operations of terrain");
        named(Budget { fragment_work: 199.0, ..budget() }, "fragment_work of terrain");
        // At the limit is within it.
        assert_eq!(over(Budget { shader_operations: 150, fragment_work: 200.0, ..budget() }), [] as [String; 0]);
    }

    #[test]
    fn the_memory_is_held_to_the_scene_s_device() {
        let mut record = record(&counts(Some(1.2)), &DrawnOn::default(), &[]);
        record.memory_mib = 400;
        assert_eq!(alone(&record, &budget()).over, [] as [String; 0]);
        record.memory_mib = 401;
        let over = alone(&record, &budget()).over;
        assert!(over.len() == 1 && over[0].starts_with("memory_mib on the steam-deck: 401"), "{over:?}");
        assert_eq!(alone(&record, &Budget { device: "laptop".into(), ..budget() }).over, [] as [String; 0]);
    }

    #[test]
    fn a_count_may_grow_by_a_tenth_over_the_accepted_record() {
        let accepted = record(&counts(Some(1.2)), &DrawnOn::default(), &[]);
        let held = |change: &dyn Fn(&mut Record)| {
            let mut now = accepted.clone();
            change(&mut now);
            check(&now, &budget(), Some(&accepted), &devices()).over
        };
        // Any reduction, and growth up to a tenth, pass.
        assert_eq!(held(&|r| r.triangles = 1), [] as [String; 0]);
        // 201 may grow to 221.1, rounded up to 222.
        assert_eq!(held(&|r| r.draw_calls = 222), [] as [String; 0]);
        let over = held(&|r| r.draw_calls = 223);
        assert!(over.len() == 1 && over[0].starts_with("draw_calls: 223 is +10.9 % over the accepted record's 201"), "{over:?}");
        // Growth is rounded up: a small count may grow by one.
        assert_eq!(grown(5), 6);
        assert_eq!(grown(0), 0);
        let over = held(&|r| r.fragment_operations = Some(400_000));
        assert!(over.len() == 1 && over[0].starts_with("fragment_operations"), "{over:?}");
        let over = held(&|r| (r.shadow_triangles, r.shadow_draw_calls, r.memory_mib) = (1, 1, 340));
        assert_eq!(over.len(), 3, "{over:?}");
    }

    #[test]
    fn the_changes_list_each_count_that_changed() {
        let then = record(&counts(Some(1.2)), &DrawnOn::default(), &[]);
        let mut now = then.clone();
        now.draw_calls = 211;
        let table = cost_changes(&[("same".into(), Some(then.clone()), then.clone()), ("grown".into(), Some(then.clone()), now.clone()), ("fresh".into(), None, now)]);
        assert!(!table.contains("same"), "{table}");
        assert!(table.contains("grown") && table.contains("draw_calls 201 -> 211 (+5.0 %)"), "{table}");
        assert!(table.contains("fresh") && table.contains("new: 2000001 triangles, 211 draws"), "{table}");
    }

    #[test]
    fn what_is_not_counted_is_noted_not_failed() {
        let record = record(&counts(None), &DrawnOn::default(), &[]);
        assert_eq!((record.overdraw, record.fragment_operations), (None, None));
        let check = check(&record, &budget(), Some(&record), &devices());
        assert_eq!(check.over, [] as [String; 0]);
        assert_eq!(check.notes.iter().filter(|note| note.contains("not counted")).count(), 2, "{:?}", check.notes);
    }

    #[test]
    fn a_benchmark_predicts_and_is_held_to_the_frame() {
        // 2 ns a triangle: the scene's two million take 4 ms, and 12 ms
        // filling the device's window.
        let benchmarks = [("laptop".to_string(), benchmark(2e-6))];
        let fast = record(&counts(Some(1.2)), &DrawnOn::default(), &benchmarks);
        let predicted = &fast.predicted[0];
        assert_eq!((predicted.device.as_str(), predicted.gpu_ms), ("laptop", 4.0));
        assert_eq!((predicted.screen_gpu_ms, predicted.screen), (Some(12.0), Some((40, 25))));
        assert_eq!(alone(&fast, &budget()).over, [] as [String; 0]);

        // Three times slower: within a frame at the picture's size, but
        // not on the device's screen.
        let slow = record(&counts(Some(1.2)), &DrawnOn::default(), &[("laptop".to_string(), benchmark(6e-6))]);
        assert_eq!(slow.predicted[0].gpu_ms, 12.0);
        let over = alone(&slow, &budget()).over;
        assert!(over.len() == 1 && over[0].starts_with("gpu_ms predicted for laptop at 40x25: 36"), "{over:?}");

        // The Steam Deck's benchmark is held first, and then there is no
        // note of it missing.
        let both = record(&counts(Some(1.2)), &DrawnOn::default(), &[("laptop".to_string(), benchmark(6e-6)), ("amd-custom-gpu-0932-opt".to_string(), benchmark(6e-6))]);
        let held = alone(&both, &budget());
        assert!(held.over.len() == 2 && held.over[0].contains("custom-gpu-0932"), "{:?}", held.over);
        assert!(!held.notes.iter().any(|note| note.contains("Deck")), "{:?}", held.notes);

        // The rented worker is predicted for and not held to the budget.
        let mut rented = benchmark(6e-6);
        rented.host = Some(perf::Host { name: "worker".into(), gpu: "a GPU".into(), driver: "1".into(), browser: "Chrome".into(), extra: String::new() });
        let worker = record(&counts(Some(1.2)), &DrawnOn::default(), &[("worker".to_string(), rented)]);
        assert!(!worker.predicted[0].budgeted && alone(&worker, &budget()).over.is_empty());

        // A benchmark with no GPU times predicts nothing.
        let mut untimed = benchmark(2e-6);
        untimed.runs.iter_mut().for_each(|run| run.result.gpu_ms = None);
        assert_eq!(record(&counts(Some(1.2)), &DrawnOn::default(), &[("phone".to_string(), untimed)]).predicted, []);
    }

    /// A picture of the gallery's size, as a PNG file: a grey
    /// gradient, with what `paint` does to each pixel (x, y, colour).
    fn gradient(paint: impl Fn(usize, usize, [u8; 3]) -> [u8; 3]) -> Vec<u8> {
        let (width, height) = (1280, 720);
        let mut data = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let grey = (40 + (x + y) % 160) as u8;
                data.extend(paint(x, y, [grey, grey, grey]));
            }
        }
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&data).unwrap();
        writer.finish().unwrap();
        file
    }

    #[test]
    fn noise_of_drawing_is_the_same_picture() {
        let reference = gradient(|_, _, c| c);
        // A level up or down at one pixel in a hundred, and a few edge
        // pixels far off: what drawing again does.
        let noisy = gradient(|x, y, c| {
            let n = x * 7 + y * 13;
            if n % 100 == 0 {
                c.map(|v| if n % 200 == 0 { v + 1 } else { v - 1 })
            } else if x < 20 && y < 2 {
                [255; 3]
            } else {
                c
            }
        });
        let d = difference(&reference, &noisy).unwrap();
        assert!(d.same(), "{d}");
    }

    #[test]
    fn a_small_change_or_a_slight_shift_of_the_whole_is_not() {
        let reference = gradient(|_, _, c| c);
        // The picture a fraction of a stop brighter: 3 levels everywhere,
        // under the tolerance at every pixel.
        let brighter = difference(&reference, &gradient(|_, _, c| c.map(|v| v + 3))).unwrap();
        assert!(!brighter.same() && brighter.share == 0.0, "{brighter}");
        // A warmer cast.
        let warmer = difference(&reference, &gradient(|_, _, [r, g, b]| [r + 1, g, b - 1])).unwrap();
        assert!(!warmer.same(), "{warmer}");
        // Something 20 pixels square gone: a wheel, a runway number.
        let gone = difference(&reference, &gradient(|x, y, c| if x < 20 && y < 20 { [0; 3] } else { c })).unwrap();
        assert!(!gone.same(), "{gone}");
    }

    #[test]
    fn a_clip_is_measured() {
        // Three frames of 1000 pixels, as the page counts them: a pixel
        // in ten flashes 40 levels in the middle one and comes back;
        // the rest brightens steadily, 2 a frame.
        let mut change = vec![0; 256];
        (change[2], change[42], change[38]) = (1800, 100, 100);
        let mut flicker = vec![0; 511];
        (flicker[0], flicker[80]) = (900, 100);
        let counted = Counted {
            frames: 3,
            width: 100,
            height: 10,
            identical: 0,
            flickering: 100,
            change,
            flicker,
            means: vec![4.0],
        };
        let t = temporal(&counted, 60);
        assert_eq!((t.frames, t.width, t.height, t.identical, t.rate), (3, 100, 10, 0, 60));
        // Every pixel changes by 2, and a tenth by 40 more or less.
        assert!((t.change.mean - (0.9 * 2.0 + 0.1 * 40.0)).abs() < 1e-9, "{:?}", t.change);
        assert_eq!((t.change.p99, t.change.max), (42.0, 42.0));
        // The steady brightening is no flicker; the flash is all of it.
        assert!((t.flicker.mean - 4.0).abs() < 1e-9, "{:?}", t.flicker);
        assert_eq!((t.flicker.p99, t.flicker.max), (40.0, 40.0));
        assert!((t.flickering - 0.1).abs() < 1e-9);
        assert_eq!((t.worst, t.worst_frame), (4.0, 1));
        // A clip of one frame has nothing to compare.
        let one = Counted { frames: 1, change: vec![0; 256], flicker: vec![0; 511], means: vec![], flickering: 0, ..counted };
        assert_eq!((temporal(&one, 60).change, temporal(&one, 60).flickering, temporal(&one, 60).worst_frame), (Spread::default(), 0.0, 0));
    }

    /// Drivers are the same by the numbers of their versions.
    #[test]
    fn a_driver_is_its_version() {
        let on = |driver: &str| DrawnOn { renderer: "gpu".into(), device: "a GPU".into(), driver: driver.into() };
        assert!(on("NVIDIA 615.71.9.0").same_driver(&on("NVIDIA 615.71.09.0")));
        assert!(!on("NVIDIA 615.71.9.0").same_driver(&on("NVIDIA 580.178.4.0")));
        assert!(!on("NVIDIA 615.71.9.0").same_driver(&on("NVIDIA 615.71.9")));
        assert!(on("SwiftShader").same_driver(&on("SwiftShader")));
    }

    #[test]
    fn a_clip_is_timed() {
        let drawn_on = DrawnOn { renderer: "gpu".into(), device: "a GPU".into(), driver: "1.2".into() };
        // Thirty-one frames: the warm-up, slow, and after it eighteen of
        // 2 ms, one of 20, frame 14, and one of 10; frame 13 was not timed.
        let mut times: Vec<(usize, f64)> = (0..31).filter(|n| *n != 13).map(|n| (n, if n < WARM_UP { 50.0 } else { 2.0 })).collect();
        (times[13].1, times[20].1) = (20.0, 10.0);
        let speed = speed(&times, 31, (1280, 720), &drawn_on, "HeadlessChrome/1").unwrap();
        assert_eq!((speed.ms.count, speed.frames, speed.ms.median, speed.ms.p95, speed.ms.max), (20, 31, 2.0, 10.0, 20.0));
        assert_eq!((speed.slowest_frame, speed.frame_ms[13], speed.frame_ms[14], speed.frame_ms[0]), (14, None, Some(20.0), Some(50.0)));
        assert_eq!((speed.fps.median, speed.fps.p95, speed.fps.worst), (500.0, 100.0, 50.0));
        // 2 and 10 ms fit in a refresh of 16.7; 20 ms takes two.
        assert_eq!((speed.fps_at_60_hz.median, speed.fps_at_60_hz.p95, speed.fps_at_60_hz.worst), (60.0, 60.0, 30.0));
        // Exactly a refresh is one; a hair over is two.
        let refresh = |n: usize, ms: f64| (WARM_UP + n, ms);
        let edge = super::speed(&[refresh(0, 1000.0 / 60.0), refresh(1, 1000.0 / 60.0), refresh(2, 1000.0 / 60.0 + 0.01)], 13, (1, 1), &drawn_on, "").unwrap();
        assert_eq!((edge.fps_at_60_hz.median, edge.fps_at_60_hz.worst), (60.0, 30.0));
        assert_eq!(super::speed(&[], 3, (1, 1), &drawn_on, ""), None);
        assert_eq!(super::speed(&[(0, 1.0)], 3, (1, 1), &drawn_on, ""), None);
        // The record reads back as it was written, beside what it had.
        let counted = Counted { frames: 1, width: 1, height: 1, identical: 0, flickering: 0, change: vec![0; 256], flicker: vec![0; 511], means: vec![] };
        let filmed = Filmed { temporal: temporal(&counted, 60), speed: Some(speed) };
        let json = serde_json::to_string(&filmed).unwrap();
        assert!(json.starts_with("{\"frames\":1,"), "{json}");
        assert_eq!(serde_json::from_str::<Filmed>(&json).unwrap(), filmed);
    }

    #[test]
    fn pictures_go_side_by_side() {
        let picture = |width: u32, height: u32, grey: u8| {
            let mut file = Vec::new();
            let mut encoder = png::Encoder::new(&mut file, width, height);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&vec![grey; (width * height * 3) as usize]).unwrap();
            writer.finish().unwrap();
            file
        };
        let (width, both) = pixels(&side_by_side(&picture(3, 2, 100), &picture(2, 3, 200)).unwrap()).unwrap();
        assert_eq!((width, both.len()), (3 + GAP + 2, (3 + GAP + 2) * 3));
        let at = |x: usize, y: usize| both[y * width + x][0];
        assert_eq!((at(0, 0), at(2, 1), at(0, 2)), (100, 100, 0));
        assert_eq!((at(3, 0), at(3 + GAP, 0), at(4 + GAP, 2)), (0, 200, 200));

        // Three in rows of two: the third under the first.
        let (width, all) = pixels(&sheet(&[picture(3, 2, 100), picture(2, 3, 200), picture(3, 2, 50)], 2).unwrap()).unwrap();
        assert_eq!((width, all.len() / width), (3 + GAP + 3, 3 + GAP + 3));
        let at = |x: usize, y: usize| all[y * width + x][0];
        assert_eq!((at(0, 0), at(3 + GAP, 2), at(4 + GAP, 0), at(0, 3 + GAP), at(3 + GAP, 3 + GAP)), (100, 200, 200, 50, 0));
    }
}
