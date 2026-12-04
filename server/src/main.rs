//! The simulator's server. Serves the site it was given as Bazel data,
//! from its directory and from the tars it was built with, and nothing
//! outside it. It writes one thing: telemetry.
//!
//! A page opened with `telemetry` in its
//! address posts a record to `/telemetry` at its start and about every
//! second (`telemetry::Record`, which documents the file). Each is
//! appended as a line to its session's file in the telemetry directory,
//! one line a second is printed for each session that streams, a
//! session's file stops growing at `TELEMETRY_CAP`, and only the newest
//! `TELEMETRY_KEPT` sessions' files are kept. The body must be a record
//! and nothing else, and the file's name is made here from its time and
//! its session's name, which is hex digits only.

use std::collections::BTreeMap;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use clap::Parser;
use tower_http::CompressionLevel;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::compression::CompressionLayer;

#[derive(Parser)]
#[command(about = "Serves the simulator")]
struct Cli {
    /// Port to listen on
    #[arg(default_value_t = 8765)]
    port: u16,

    /// Address to listen on. All interfaces by default, so that the
    /// server can be reached from another machine; the gallery and the
    /// browser tests give 127.0.0.1, the loopback interface alone
    #[arg(long, default_value = "0.0.0.0")]
    address: std::net::IpAddr,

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

/// The id of the build the site is, written beside the page by
/// web/stamp.py: README, "One build at a time".
const BUILD: &str = "web/build.txt";
/// The header every file is served with, naming the build it is of.
const BUILD_HEADER: &str = "x-flightsim-build";
const BINARY: &str = "application/octet-stream";

use site::{Tarred, resolve, tarred};

/// The content of a file served from a tar.
async fn untar(files: &Tarred, path: &str) -> Option<Vec<u8>> {
    let entry = files.get(path)?.clone();
    tokio::task::spawn_blocking(move || site::read_at(&entry).ok()).await.ok()?
}

#[derive(Clone)]
struct Site {
    root: Arc<PathBuf>,
    /// Files that are in tars rather than in `root`.
    tarred: Arc<Tarred>,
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
        Some("woff") => "font/woff",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("webmanifest") => "application/manifest+json",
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
    let root = std::env::current_dir()?;
    let site = Site {
        tarred: Arc::new(tarred(&root, &tars())?),
        root: Arc::new(root),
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

    axum::serve(listener, router(site)).await
}

/// What the server answers: telemetry posted, and the site's files.
fn router(site: Site) -> Router {
    Router::new()
        // A larger body is refused before it is read.
        .route("/telemetry", axum::routing::post(receive_telemetry).layer(DefaultBodyLimit::max(telemetry::MAX_BYTES)))
        .fallback(file)
        // Compresses text and wasm, at the fastest level, which already
        // shrinks the wasm severalfold. Data that is compressed in the file
        // is left alone.
        .layer(
            CompressionLayer::new()
                .quality(CompressionLevel::Fastest)
                .compress_when(DefaultPredicate::new().and(NotForContentType::new(BINARY))),
        )
        .with_state(site)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Answers a request for `target`, sent as it is written, with
    /// nothing normalised on the way, by a server of `root`: the status.
    fn status(root: &Path, target: &str) -> u16 {
        use std::io::{Read, Write};
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let site = Site {
            root: Arc::new(root.to_path_buf()),
            tarred: Arc::new(tarred(root, "").unwrap()),
            log_requests: false,
            latency: std::time::Duration::ZERO,
            telemetry: Arc::new(Telemetry { dir: root.join("telemetry"), written: Mutex::default() }),
        };
        let listener = runtime.block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0))).unwrap();
        let port = listener.local_addr().unwrap().port();
        runtime.spawn(async move { axum::serve(listener, router(site)).await });
        let target = target.to_string();
        let asked = std::thread::spawn(move || {
            let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(stream, "GET {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            answer
        });
        let answer = runtime.block_on(async {
            while !asked.is_finished() {
                tokio::task::yield_now().await;
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            asked.join().unwrap()
        });
        answer.split(' ').nth(1).and_then(|code| code.parse().ok()).unwrap_or_else(|| panic!("no status in {answer:?}"))
    }

    /// The server serves its site and nothing beside it: whichever way
    /// a path climbs out of the site, plainly, encoded or absolute, the
    /// file outside it is not found, or the request is refused.
    #[test]
    fn nothing_outside_the_site_is_served() {
        let dir = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("traversal");
        let root = dir.join("site");
        fs::create_dir_all(root.join("web")).unwrap();
        fs::write(root.join("web/inside.txt"), "inside").unwrap();
        fs::write(dir.join("secret.txt"), "secret").unwrap();
        assert_eq!(status(&root, "/web/inside.txt"), 200);
        let secret = dir.join("secret.txt");
        let secret = secret.to_str().unwrap();
        for target in [
            "/../secret.txt",
            "/web/../../secret.txt",
            "/%2e%2e/secret.txt",
            "/%2E%2E%2Fsecret.txt",
            "/web/..%2f..%2fsecret.txt",
            "/web/%2e%2e/%2e%2e/secret.txt",
            "/..\\secret.txt",
            &format!("/{secret}"),
            &format!("/{}", secret.trim_start_matches('/')),
            &format!("//{}", secret.trim_start_matches('/')),
            &format!("/%2f{}", secret.trim_start_matches('/')),
            "/../../../../../../../etc/passwd",
            "/%2e%2e/%2e%2e/%2e%2e/%2e%2e/%2e%2e/etc/passwd",
            "/etc/passwd",
        ] {
            // Not found, or refused as no request at all.
            let status = status(&root, target);
            assert!(status == 404 || status == 400, "{target}: {status}");
        }
    }
}
