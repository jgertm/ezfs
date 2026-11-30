//! Development server. Serves the files it was given as Bazel data and
//! tells connected browsers which of them changed after each rebuild.
//!
//! Run through ibazel, which keeps this process alive across rebuilds and
//! writes a line to stdin when a build completes.
//!
//! It also takes in benchmarks. The page at `/bench` times the gallery's
//! scenes on whatever GPU the browser has and posts the result to
//! `/perf`, and the server keeps it as `perf/<adapter>.json` in the
//! workspace, where the build finds it. That is the one thing the server
//! writes, so it is strict about it: the body must be a `perf::Report`
//! and nothing else, of bounded size, and the file's name is made here
//! from letters, digits and hyphens.
//!
//! And it takes in telemetry: a page opened with `telemetry` in its
//! address posts a record to `/telemetry` at its start and about every
//! second (`telemetry::Record`, which documents the file). Each is
//! appended as a line to its session's file in the telemetry directory,
//! one line a second is printed for each session that streams, a
//! session's file stops growing at `TELEMETRY_CAP`, and only the newest
//! `TELEMETRY_KEPT` sessions' files are kept. The body must be a record
//! and nothing else, and the file's name is made here from its time and
//! its session's name, which is hex digits only.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, BufRead};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::{Stream, StreamExt};
use clap::Parser;
use tower_http::CompressionLevel;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::compression::CompressionLayer;

#[derive(Parser)]
#[command(about = "Serves the simulator for development, with hot reload")]
struct Cli {
    /// Port to listen on
    #[arg(default_value_t = 8765)]
    port: u16,

    /// Address to listen on. All interfaces by default, so that the
    /// server can be reached from another machine; the gallery and the
    /// browser tests give 127.0.0.1, the loopback interface alone
    #[arg(long, default_value = "0.0.0.0")]
    address: std::net::IpAddr,

    /// Directory to save benchmarks posted to /perf in. By default perf/
    /// in the workspace when started with `bazel run`; otherwise they
    /// are kept in memory only
    #[arg(long)]
    perf_dir: Option<PathBuf>,

    /// Print a line for each file asked for: the status, the bytes sent and the address
    #[arg(long)]
    log_requests: bool,

    /// Answer each file this many milliseconds late, as a network
    /// farther than the loopback would: for tests of the order the page
    /// fetches in (app/src/gate.rs)
    #[arg(long, default_value_t = 0)]
    latency_ms: u64,

    /// Directory to keep telemetry from pages opened with `telemetry`
    /// in: by default ~/.local/state/flightsim/telemetry
    #[arg(long)]
    telemetry_dir: Option<PathBuf>,
}

/// The most a session's telemetry file grows to, bytes: about four
/// hours of records a second. What comes after is dropped, and said so.
const TELEMETRY_CAP: u64 = 50 << 20;

/// How many sessions' telemetry files are kept: when a session starts,
/// the oldest beyond these are removed.
const TELEMETRY_KEPT: usize = 20;

/// Where telemetry is kept, and the sessions that have written to it
/// since the server started: the bytes each has written.
struct Telemetry {
    dir: PathBuf,
    written: Mutex<BTreeMap<String, u64>>,
}

/// Tars this server serves files from as well, beside the files in its
/// directory: their runfiles paths, separated by spaces, given when it
/// is built (`//server:packed`). Each is read once, at start, for where
/// its files are; a file is then served from its place in the tar.
const TARS: Option<&str> = option_env!("SITE_TARS");

/// The tars: `TARS` as built, or for a server built without them, the
/// Mac worker's (`//server:portable`, built for the Mac while the site is
/// built here: tools/mac_worker/defs.bzl), `SITE_TARS` in its
/// environment, which its test sets.
fn tars() -> String {
    TARS.map(str::to_string).or_else(|| std::env::var("SITE_TARS").ok()).unwrap_or_default()
}

const INDEX: &str = "web/index.html";
/// The id of the build the site is, written beside the page by
/// web/stamp.py: README, "One build at a time".
const BUILD: &str = "web/build.txt";
/// The header every file is served with, naming the build it is of.
const BUILD_HEADER: &str = "x-flightsim-build";
/// The benchmark page, served at /bench.
const BENCH: &str = "web/bench.html";
const BINARY: &str = "application/octet-stream";

type Hashes = BTreeMap<String, u64>;

/// Files served from tars: each path as the page asks for it, with the
/// tar, the offset and the length of its content.
type Tarred = BTreeMap<String, (Arc<PathBuf>, u64, usize)>;

/// Where each regular file of the tars is, each tar a path relative to
/// `root`. Reads only the headers.
fn tarred(root: &Path, tars: &str) -> io::Result<Tarred> {
    let mut files = Tarred::new();
    for tar in tars.split_whitespace() {
        let path = Arc::new(root.join(tar));
        let mut archive = tar::Archive::new(fs::File::open(path.as_ref())?);
        for entry in archive.entries_with_seek()? {
            let entry = entry?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let name = entry.path()?.to_string_lossy().trim_start_matches("./").to_string();
            files.insert(name, (path.clone(), entry.raw_file_position(), entry.size() as usize));
        }
    }
    Ok(files)
}

/// The content of a file served from a tar.
async fn untar(files: &Tarred, path: &str) -> Option<Vec<u8>> {
    let (tar, offset, length) = files.get(path)?.clone();
    tokio::task::spawn_blocking(move || {
        use std::os::unix::fs::FileExt;
        let mut content = vec![0; length];
        fs::File::open(tar.as_ref())?.read_exact_at(&mut content, offset)?;
        io::Result::Ok(content)
    })
    .await
    .ok()?
    .ok()
}

#[derive(Clone)]
struct Site {
    root: Arc<PathBuf>,
    /// Files that are in tars rather than in `root`.
    tarred: Arc<Tarred>,
    /// Carries the changed paths, as a JSON array, after each rebuild.
    changes: broadcast::Sender<String>,
    /// Where benchmarks are saved, if anywhere.
    perf_dir: Option<Arc<PathBuf>>,
    /// The last benchmark received, as it was or would have been saved.
    last_benchmark: Arc<Mutex<Option<String>>>,
    /// Whether to print each request.
    log_requests: bool,
    /// How late each file is answered (`--latency-ms`).
    latency: std::time::Duration,
    telemetry: Arc<Telemetry>,
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("glb") => "model/gltf-binary",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        // Terrain data and landmarks' meshes, already compressed, and
        // pages of the terrain index, which are digests and do not
        // compress.
        Some("ter" | "geoid" | "page" | "lmk" | "road" | "brg") => BINARY,
        _ => "text/plain; charset=utf-8",
    }
}

fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Every file under `dir`, as slash-separated paths relative to `root`.
fn files(root: &Path, dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                files(root, &path)
            } else {
                path.strip_prefix(root)
                    .ok()
                    .and_then(Path::to_str)
                    .map(|p| vec![p.replace('\\', "/")])
                    .unwrap_or_default()
            }
        })
        .collect()
}

/// Content hashes of the files a browser might need to reload for.
/// Terrain tiles and the pages of their index are left out: there are
/// tens of thousands, and a browser comes by changed ones through the
/// root of the index, which is watched.
fn hashes(root: &Path) -> Hashes {
    files(root, root)
        .into_iter()
        .filter(|name| !name.ends_with(".ter") && !name.ends_with(".page") && !name.ends_with(".road") && !name.ends_with(".brg"))
        .filter_map(|name| Some((name.clone(), hash(&fs::read(root.join(name)).ok()?))))
        .collect()
}

/// Paths that are new or whose content differs.
fn changed(before: &Hashes, after: &Hashes) -> Vec<String> {
    after
        .iter()
        .filter(|(name, hash)| before.get(*name) != Some(hash))
        .map(|(name, _)| name.clone())
        .collect()
}

/// Maps a request path to a file under `root`, refusing anything that
/// would escape it.
fn resolve(root: &Path, url_path: &str) -> Option<PathBuf> {
    let path = Path::new(match url_path.trim_start_matches('/') {
        "" => INDEX,
        "bench" => BENCH,
        relative => relative,
    });
    path.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then(|| root.join(path))
}

/// Serves a file.
///
/// A request that names a version of the file (`?v=<digest>`, as the app
/// does for terrain tiles and the pages of their index) is answered once
/// and for all: `immutable`, and no ETag, because a browser never asks
/// about such a file again. Anything else gets `no-cache` with an ETag,
/// which makes the browser check every time but skip the download, and
/// reuse its compiled wasm, when the file is unchanged.
///
/// Every file is served with the id of the build the site is now, in
/// `x-flightsim-build`, read for each request so that it changes the
/// moment a rebuild writes it. A page compares it with its own and
/// reloads when they differ (app/src/assets.rs). A request that names a
/// build (`?build=<id>`, as the page asks for its code) is answered only
/// if that is the build served: otherwise 409, and the page that asked
/// reloads rather than run code of one build with files of another.
async fn file(State(site): State<Site>, uri: Uri, headers: HeaderMap) -> Response {
    if !site.latency.is_zero() {
        // On a blocking thread: the runtime is built without its timer.
        let latency = site.latency;
        let _ = tokio::task::spawn_blocking(move || std::thread::sleep(latency)).await;
    }
    let build = tokio::fs::read_to_string(site.root.join(BUILD)).await.map(|b| b.trim().to_string()).unwrap_or_default();
    let asked = uri.query().into_iter().flat_map(|q| q.split('&')).find_map(|pair| pair.strip_prefix("build="));
    let (mut response, sent) = match asked {
        Some(asked) if asked != build => (
            (StatusCode::CONFLICT, [(CACHE_CONTROL, "no-store")], format!("build {asked} is not served; build {build} is")).into_response(),
            0,
        ),
        _ => answer(&site, &uri, &headers).await,
    };
    if let Ok(value) = build.parse() {
        response.headers_mut().insert(BUILD_HEADER, value);
    }
    if site.log_requests {
        println!("{} {sent} {uri}", response.status().as_u16());
    }
    response
}

/// The answer to a request for a file, and how many bytes of the file
/// are in it.
async fn answer(site: &Site, uri: &Uri, headers: &HeaderMap) -> (Response, usize) {
    let missing = || (StatusCode::NOT_FOUND.into_response(), 0);
    let Some(path) = resolve(&site.root, uri.path()) else {
        return missing();
    };
    let body = match tokio::fs::read(&path).await {
        Ok(body) => body,
        Err(_) => {
            let relative = path.strip_prefix(site.root.as_ref()).ok().and_then(Path::to_str).unwrap_or("");
            match untar(&site.tarred, relative).await {
                Some(body) => body,
                None => return missing(),
            }
        }
    };
    let sent = body.len();
    // Compression hides the size from the browser; the page's loading bar
    // needs it to show progress.
    let size = [("x-uncompressed-length", body.len().to_string())];
    let content = [(CONTENT_TYPE, content_type(&path))];
    if versioned(uri) {
        let caching = [(CACHE_CONTROL, "public, max-age=31536000, immutable")];
        return ((caching, size, content, body).into_response(), sent);
    }
    let etag = format!("\"{:016x}\"", hash(&body));
    let caching = [(ETAG, etag.clone()), (CACHE_CONTROL, "no-cache".into())];
    if headers.get(IF_NONE_MATCH).is_some_and(|known| known.as_bytes() == etag.as_bytes()) {
        return ((StatusCode::NOT_MODIFIED, caching).into_response(), 0);
    }
    ((caching, size, content, body).into_response(), sent)
}

/// Whether a request names a version of the file it asks for.
fn versioned(uri: &Uri) -> bool {
    uri.query().is_some_and(|q| q.split('&').any(|pair| pair.starts_with("v=")))
}

/// Writes a benchmark into `dir` under a name made from its adapter, and
/// returns the file. `json` is the report, already read and written out
/// again, so nothing reaches the disk that is not one.
fn save_benchmark(dir: &Path, report: &perf::Report, json: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let file = dir.join(format!("{}.json", perf::slug(report)));
    fs::write(&file, json)?;
    Ok(file)
}

/// Takes in a benchmark from the page at /bench. Answers with one line
/// saying what became of it.
async fn receive_benchmark(State(site): State<Site>, body: Bytes) -> Response {
    let report = match perf::parse(&body) {
        Ok(report) => report,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
    let Ok(json) = serde_json::to_string_pretty(&report).map(|json| json + "\n") else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    *site.last_benchmark.lock().unwrap_or_else(|e| e.into_inner()) = Some(json.clone());
    let runs = report.runs.len();
    let Some(dir) = &site.perf_dir else {
        let kept = "kept in memory only: the server was not started with `bazel run` or --perf-dir, \
                    so it has no workspace to save into. GET /perf returns it";
        println!("benchmark: {runs} runs, {kept}");
        return format!("{kept} ({runs} runs)").into_response();
    };
    match save_benchmark(dir, &report, &json) {
        Ok(file) => {
            println!("benchmark: {runs} runs, saved {}", file.display());
            format!("saved {} ({runs} runs)", file.display()).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("not saved: {e}")).into_response(),
    }
}

/// A short line for a record: what a second of a session came to.
fn telemetry_line(record: &telemetry::Record) -> String {
    let id = &record.session[..8];
    match &record.body {
        telemetry::Body::Boot(boot) => format!(
            "telemetry {id}: boot, {}, WebGPU {}, {}, {}x{} canvas",
            boot.user_agent,
            if boot.webgpu { "there" } else { "missing" },
            if boot.secure_context { "secure" } else { "not a secure context" },
            boot.canvas[0],
            boot.canvas[1]
        ),
        telemetry::Body::Stage(stage) => {
            let took = stage.ms.map_or(String::new(), |ms| format!(" in {ms:.0} ms"));
            let detail = if stage.detail.is_empty() { String::new() } else { format!(": {}", stage.detail) };
            let phase = match stage.phase {
                telemetry::Phase::Began => "began",
                telemetry::Phase::Ended => "ended",
                telemetry::Phase::Failed => "failed",
            };
            format!("telemetry {id}: {} {phase}{took}{detail}", stage.name)
        }
        telemetry::Body::Start(start) => {
            let adapter = start.adapter.as_ref().map_or("no adapter named".into(), |a| {
                [&a.vendor, &a.architecture, &a.device, &a.description].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ")
            });
            format!("telemetry {id}: started, {adapter}, {}x{} canvas, {}", start.canvas[0], start.canvas[1], start.user_agent)
        }
        telemetry::Body::Second(s) => {
            let rate = |n: u32| if s.seconds > 0.0 { n as f64 / s.seconds } else { 0.0 };
            let interval = s.interval_ms.map_or("-".into(), |i| format!("{:.0}/{:.0}", i.median, i.worst));
            let gpu = s.gpu.as_ref().and_then(|g| g.get("frame")).map_or("not measured".into(), |ms| format!("{ms:.1} ms"));
            let page = s.laps.get("total").map_or("-".into(), |ms| format!("{ms:.1} ms"));
            let said = s.messages.iter().map(|m| m.count).sum::<u32>();
            format!(
                "telemetry {id}: {:.1} fps drawn, {:.1} rendered, of {:.0} calls, {} held back, frame interval {interval} ms (median/worst), page {page}, GPU {gpu}, sim {:.2}x{}",
                rate(s.frames_drawn),
                rate(s.frames_rendered),
                rate(s.calls),
                s.held_back,
                s.sim_rate,
                if said > 0 { format!(", {said} messages") } else { String::new() }
            )
        }
        telemetry::Body::End(end) => {
            let said: Vec<&str> = end.messages.iter().map(|m| m.text.as_str()).collect();
            format!("telemetry {id}: the page stopped: {}", said.join(" | "))
        }
    }
}

/// Removes the oldest sessions' files, to make room for a new one's
/// among the `TELEMETRY_KEPT`. Their names start with when they
/// started, so they sort by it.
fn prune_telemetry(dir: &Path) -> io::Result<()> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    files.sort();
    let excess = (files.len() + 1).saturating_sub(TELEMETRY_KEPT);
    for file in &files[..excess] {
        fs::remove_file(file)?;
    }
    Ok(())
}

/// Appends a record to its session's file, unless the file has reached
/// `TELEMETRY_CAP`; says what became of it.
fn keep_telemetry(telemetry: &Telemetry, record: &telemetry::Record) -> io::Result<&'static str> {
    use std::io::Write;
    let line = serde_json::to_string(record).map_err(io::Error::other)? + "\n";
    let file = telemetry.dir.join(telemetry::file_name(record.started, &record.session));
    let mut written = telemetry.written.lock().unwrap_or_else(|e| e.into_inner());
    let had = match written.get(&record.session) {
        Some(&bytes) => bytes,
        None => {
            fs::create_dir_all(&telemetry.dir)?;
            if matches!(record.body, telemetry::Body::Start(_)) {
                prune_telemetry(&telemetry.dir)?;
            }
            fs::metadata(&file).map_or(0, |m| m.len())
        }
    };
    if had >= TELEMETRY_CAP {
        return Ok("dropped: the session's file is full");
    }
    fs::OpenOptions::new().create(true).append(true).open(&file)?.write_all(line.as_bytes())?;
    written.insert(record.session.clone(), had + line.len() as u64);
    Ok(if had + line.len() as u64 >= TELEMETRY_CAP { "kept; the session's file is now full" } else { "kept" })
}

/// Takes in a record of telemetry from a page opened with `telemetry`.
async fn receive_telemetry(State(site): State<Site>, body: Bytes) -> Response {
    let record = match std::str::from_utf8(&body).map_err(|e| e.to_string()).and_then(telemetry::Record::from_json) {
        Ok(record) => record,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
    let telemetry = site.telemetry.clone();
    let line = telemetry_line(&record);
    match tokio::task::spawn_blocking(move || keep_telemetry(&telemetry, &record)).await {
        Ok(Ok(said)) => {
            println!("{line}");
            if said != "kept" {
                println!("telemetry: {said}");
            }
            said.into_response()
        }
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, format!("not kept: {e}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// The last benchmark received since the server started.
async fn last_benchmark(State(site): State<Site>) -> Response {
    match site.last_benchmark.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        Some(json) => ([(CONTENT_TYPE, "application/json")], json).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Streams change notifications as server-sent events.
async fn events(State(site): State<Site>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let changes = BroadcastStream::new(site.changes.subscribe())
        .filter_map(|message| Some(Ok(Event::default().data(message.ok()?))));
    Sse::new(changes).keep_alive(KeepAlive::default())
}

/// What tells one build of a file from the next without reading it:
/// its length, when it was written, and which file on the disk it is
/// (a build replaces a file, it does not write into it).
fn identity(path: &Path) -> Option<(u64, std::time::SystemTime, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::metadata(path).ok()?;
    Some((metadata.len(), metadata.modified().ok()?, metadata.ino()))
}

/// The server's own program and the tars it serves from, each with its
/// `identity`: what a running server holds of a build and cannot take
/// from the disk again as it does every other file. The tars' places
/// of their files are read once, at the start (`tarred`).
fn held(root: &Path) -> Vec<(PathBuf, Option<(u64, std::time::SystemTime, u64)>)> {
    let program = std::env::current_exe().ok();
    let tars: Vec<PathBuf> = tars().split_whitespace().map(|tar| root.join(tar)).collect();
    program.into_iter().chain(tars).map(|path| (path.clone(), identity(&path))).collect()
}

/// Watches stdin for ibazel's build notifications and broadcasts the
/// changed paths to every connected browser.
///
/// ibazel keeps this process across rebuilds, so that it can tell the
/// browsers what changed. A rebuild that changed the server itself, or
/// a tar it has read the index of, would leave it serving the new site
/// with the old program: a server started in the morning answered 404
/// to an address added at noon, and read tiles at the places they had
/// in a tar since rewritten. So after such a build the server starts
/// itself again, as the new program, with the same command line; the
/// browsers, told of the change first, find it when they ask again.
fn watch_builds(site: Site) {
    let mut known = hashes(&site.root);
    let started = held(&site.root);
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        if line.trim() != "IBAZEL_BUILD_COMPLETED SUCCESS" {
            continue;
        }
        let current = hashes(&site.root);
        let paths = changed(&known, &current);
        known = current;
        if !paths.is_empty() {
            println!("changed: {}", paths.join(", "));
            if let Ok(message) = serde_json::to_string(&paths) {
                // Fails only when no browser is connected.
                let _ = site.changes.send(message);
            }
        }
        let stale = started.iter().find(|(path, was)| identity(path) != *was && path.exists());
        if let (Some((changed, _)), Some((program, _))) = (stale, started.first()) {
            use std::os::unix::process::CommandExt;
            println!("{} was rebuilt: starting again as the new server", changed.display());
            // Time for the browsers to be told, then this process is the
            // new program: the port is free the moment it is.
            std::thread::sleep(std::time::Duration::from_millis(200));
            let error = std::process::Command::new(program).args(std::env::args_os().skip(1)).exec();
            eprintln!("could not start {} again: {error}", program.display());
        }
    }
}

/// The runtime's threads, fixed rather than one for each core as tokio
/// has them by default: the server answers one browser on this machine,
/// at most 24 requests at once (README, "Terrain in the simulator"), and
/// on the GPU worker, a container with a limit on its threads, every
/// action runs one (tools/keeper/src/setup.sh).
const WORKER_THREADS: usize = 4;
/// Threads for reading files, which tokio does off its workers, at most;
/// tokio's default is 512.
const BLOCKING_THREADS: usize = 16;

fn main() -> io::Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(WORKER_THREADS)
        .max_blocking_threads(BLOCKING_THREADS)
        .enable_all()
        .build()?
        .block_on(serve())
}

async fn serve() -> io::Result<()> {
    // `bazel run` starts us in the runfiles tree, which mirrors the
    // workspace layout.
    let cli = Cli::parse();
    // `bazel run` says where the workspace is; a server started any
    // other way, by a test for one, has none to write into.
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY").map(PathBuf::from);
    let perf_dir = cli.perf_dir.or(workspace.map(|workspace| workspace.join("perf")));
    let root = std::env::current_dir()?;
    let site = Site {
        tarred: Arc::new(tarred(&root, &tars())?),
        root: Arc::new(root),
        changes: broadcast::channel(16).0,
        perf_dir: perf_dir.map(Arc::new),
        last_benchmark: Arc::default(),
        log_requests: cli.log_requests,
        latency: std::time::Duration::from_millis(cli.latency_ms),
        telemetry: Arc::new(Telemetry {
            dir: cli.telemetry_dir.unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state/flightsim/telemetry")
            }),
            written: Mutex::default(),
        }),
    };
    let (address, port) = (cli.address, cli.port);
    let listener = tokio::net::TcpListener::bind((address, port))
        .await
        .map_err(|e| io::Error::new(e.kind(), format!("cannot listen on {address} port {port}: {e}")))?;
    // Port 0 asks for any free one: say which it is. The tests start
    // the server so (`gallery::serve`) and read it from this line.
    let port = listener.local_addr()?.port();
    if address.is_unspecified() {
        println!("flightsim at http://localhost:{port}/ (listening on all interfaces)");
    } else {
        println!("flightsim at http://localhost:{port}/ (listening on {address} only)");
    }

    std::thread::spawn({
        let site = site.clone();
        move || watch_builds(site)
    });
    let app = Router::new()
        .route("/events", get(events))
        // A larger body is refused before it is read.
        .route("/perf", get(last_benchmark).post(receive_benchmark).layer(DefaultBodyLimit::max(perf::MAX_BYTES)))
        .route("/telemetry", axum::routing::post(receive_telemetry).layer(DefaultBodyLimit::max(telemetry::MAX_BYTES)))
        .fallback(file)
        // Compresses text and wasm, at the fastest level, which already
        // shrinks the wasm severalfold. The event stream and data that is
        // compressed in the file are left alone.
        .layer(
            CompressionLayer::new()
                .quality(CompressionLevel::Fastest)
                .compress_when(DefaultPredicate::new().and(NotForContentType::new(BINARY))),
        )
        .with_state(site);
    axum::serve(listener, app).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_have_their_addresses_and_nothing_escapes_the_site() {
        let root = Path::new("/site");
        assert_eq!(resolve(root, "/"), Some(root.join(INDEX)));
        assert_eq!(resolve(root, "/bench"), Some(root.join(BENCH)));
        assert_eq!(resolve(root, "/app/app/app.js"), Some(root.join("app/app/app.js")));
        assert_eq!(resolve(root, "/../etc/passwd"), None);
        assert_eq!(resolve(root, "//etc/passwd"), Some(root.join("etc/passwd")));
    }

    fn record(session: &str, n: u64, body: telemetry::Body) -> telemetry::Record {
        telemetry::Record { format: telemetry::FORMAT, session: session.into(), started: 1_795_958_495_123.0 + n as f64, n, time: 0.0, body }
    }

    /// Records go into their session's file, one a line; a full file
    /// takes no more; a new session removes the oldest beyond those kept.
    #[test]
    fn telemetry_is_filed_by_session_capped_and_pruned() {
        let dir = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("telemetry");
        let keeper = Telemetry { dir: dir.clone(), written: Mutex::default() };
        let id = telemetry::session_id("one");
        let start = record(&id, 0, telemetry::Body::Start(telemetry::Start::default()));
        assert_eq!(keep_telemetry(&keeper, &start).unwrap(), "kept");
        assert_eq!(keep_telemetry(&keeper, &telemetry::Record { n: 1, body: telemetry::Body::Second(telemetry::Second::default()), ..start.clone() }).unwrap(), "kept");
        let file = dir.join(telemetry::file_name(start.started, &id));
        let lines: Vec<String> = fs::read_to_string(&file).unwrap().lines().map(String::from).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(telemetry::Record::from_json(&lines[0]).unwrap(), start);
        // Full.
        keeper.written.lock().unwrap().insert(id.clone(), TELEMETRY_CAP);
        assert_eq!(keep_telemetry(&keeper, &start).unwrap(), "dropped: the session's file is full");
        assert_eq!(fs::read_to_string(&file).unwrap().lines().count(), 2);
        // Many sessions: the newest are kept.
        for n in 1..=TELEMETRY_KEPT as u64 + 3 {
            let id = telemetry::session_id(&n.to_string());
            keep_telemetry(&keeper, &record(&id, n * 1000, telemetry::Body::Start(telemetry::Start::default()))).unwrap();
        }
        let mut kept: Vec<String> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        kept.sort();
        assert_eq!(kept.len(), TELEMETRY_KEPT, "{kept:?}");
        assert!(!kept.contains(&telemetry::file_name(start.started, &id)), "the oldest is gone");
    }

    /// Whatever a browser says its adapter is called, the benchmark
    /// lands in the directory it is meant for.
    #[test]
    fn a_benchmark_is_saved_inside_its_directory() {
        let dir = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("perf");
        let report = perf::Report {
            time: "2026-11-24T10:00:00.000Z".into(),
            user_agent: "test".into(),
            browser: "test".into(),
            adapter: Some(perf::Adapter {
                vendor: "../../outside".into(),
                architecture: "/etc".into(),
                device: "".into(),
                description: "A GPU (TM) 9000".into(),
            }),
            device_pixel_ratio: 1.0,
            host: None,
            build: perf::Build { compilation_mode: "fastbuild".into(), opt_level: "1".into(), wasm_opt: None, hot_reload: false, id: None },
            timestamp_quantum_ms: None,
            runs: vec![],
        };
        let file = save_benchmark(&dir, &report, "{}\n").unwrap();
        assert_eq!(file, dir.join("outside-etc-a-gpu-tm-9000-fastbuild.json"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "{}\n");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }
}
