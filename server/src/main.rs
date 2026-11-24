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
    /// Port to listen on, on all interfaces
    #[arg(default_value_t = 8765)]
    port: u16,

    /// Directory to save benchmarks posted to /perf in. By default perf/
    /// in the workspace when started with `bazel run`; otherwise they
    /// are kept in memory only
    #[arg(long)]
    perf_dir: Option<PathBuf>,
}

const INDEX: &str = "web/index.html";
/// The benchmark page, served at /bench.
const BENCH: &str = "web/bench.html";
const BINARY: &str = "application/octet-stream";

type Hashes = BTreeMap<String, u64>;

#[derive(Clone)]
struct Site {
    root: Arc<PathBuf>,
    /// Carries the changed paths, as a JSON array, after each rebuild.
    changes: broadcast::Sender<String>,
    /// Where benchmarks are saved, if anywhere.
    perf_dir: Option<Arc<PathBuf>>,
    /// The last benchmark received, as it was or would have been saved.
    last_benchmark: Arc<Mutex<Option<String>>>,
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("glb") => "model/gltf-binary",
        // Terrain data, already compressed.
        Some("ter" | "geoid") => BINARY,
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
/// Terrain tiles are left out: there are tens of thousands, and a page
/// picks up changed ones through its cache checks anyway.
fn hashes(root: &Path) -> Hashes {
    files(root, root)
        .into_iter()
        .filter(|name| !name.ends_with(".ter"))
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

/// Serves a file. `no-cache` with an ETag makes the browser check every
/// time but skip the download, and reuse its compiled wasm, when the file
/// is unchanged.
async fn file(State(site): State<Site>, uri: Uri, headers: HeaderMap) -> Response {
    let Some(path) = resolve(&site.root, uri.path()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(body) = tokio::fs::read(&path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let etag = format!("\"{:016x}\"", hash(&body));
    // A request that names a version of the file (`?v=<digest>`, as the
    // app does for terrain tiles) can be answered once and for all.
    let versioned = uri.query().is_some_and(|q| q.split('&').any(|pair| pair.starts_with("v=")));
    let lifetime = if versioned { "public, max-age=31536000, immutable" } else { "no-cache" };
    let caching = [(ETAG, etag.clone()), (CACHE_CONTROL, lifetime.into())];
    if headers.get(IF_NONE_MATCH).is_some_and(|sent| sent.as_bytes() == etag.as_bytes()) {
        return (StatusCode::NOT_MODIFIED, caching).into_response();
    }
    // Compression hides the size from the browser; the page's loading bar
    // needs it to show progress.
    let size = [("x-uncompressed-length", body.len().to_string())];
    (caching, size, [(CONTENT_TYPE, content_type(&path))], body).into_response()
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

/// Watches stdin for ibazel's build notifications and broadcasts the
/// changed paths to every connected browser.
fn watch_builds(site: Site) {
    let mut known = hashes(&site.root);
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        if line.trim() != "IBAZEL_BUILD_COMPLETED SUCCESS" {
            continue;
        }
        let current = hashes(&site.root);
        let paths = changed(&known, &current);
        known = current;
        if paths.is_empty() {
            continue;
        }
        println!("changed: {}", paths.join(", "));
        if let Ok(message) = serde_json::to_string(&paths) {
            // Fails only when no browser is connected.
            let _ = site.changes.send(message);
        }
    }
}

#[tokio::main]
async fn main() -> io::Result<()> {
    // `bazel run` starts us in the runfiles tree, which mirrors the
    // workspace layout.
    let cli = Cli::parse();
    // `bazel run` says where the workspace is; a server started any
    // other way, by a test for one, has none to write into.
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY").map(PathBuf::from);
    let perf_dir = cli.perf_dir.or(workspace.map(|workspace| workspace.join("perf")));
    let site = Site {
        root: Arc::new(std::env::current_dir()?),
        changes: broadcast::channel(16).0,
        perf_dir: perf_dir.map(Arc::new),
        last_benchmark: Arc::default(),
    };
    let port = cli.port;
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}"))
        .await
        .map_err(|e| io::Error::new(e.kind(), format!("cannot listen on port {port}: {e}")))?;
    println!("flightsim at http://localhost:{port}/ (listening on all interfaces)");

    std::thread::spawn({
        let site = site.clone();
        move || watch_builds(site)
    });
    let app = Router::new()
        .route("/events", get(events))
        // A larger body is refused before it is read.
        .route("/perf", get(last_benchmark).post(receive_benchmark).layer(DefaultBodyLimit::max(perf::MAX_BYTES)))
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

    /// Whatever a browser says its adapter is called, the benchmark
    /// lands in the directory it is meant for.
    #[test]
    fn a_benchmark_is_saved_inside_its_directory() {
        let dir = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("perf");
        let report = perf::Report {
            time: "2026-11-24T10:00:00.000Z".into(),
            user_agent: "test".into(),
            adapter: Some(perf::Adapter {
                vendor: "../../outside".into(),
                architecture: "/etc".into(),
                device: "".into(),
                description: "A GPU (TM) 9000".into(),
            }),
            device_pixel_ratio: 1.0,
            runs: vec![],
        };
        let file = save_benchmark(&dir, &report, "{}\n").unwrap();
        assert_eq!(file, dir.join("outside-etc-a-gpu-tm-9000.json"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "{}\n");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }
}
