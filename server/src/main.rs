//! Development server. Serves the files it was given as Bazel data and
//! tells connected browsers which of them changed after each rebuild.
//!
//! Run through ibazel, which keeps this process alive across rebuilds and
//! writes a line to stdin when a build completes.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, BufRead};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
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
}

const INDEX: &str = "web/index.html";
const BINARY: &str = "application/octet-stream";

type Hashes = BTreeMap<String, u64>;

#[derive(Clone)]
struct Site {
    root: Arc<PathBuf>,
    /// Carries the changed paths, as a JSON array, after each rebuild.
    changes: broadcast::Sender<String>,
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
    let relative = url_path.trim_start_matches('/');
    let path = Path::new(if relative.is_empty() { INDEX } else { relative });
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
    let site = Site {
        root: Arc::new(std::env::current_dir()?),
        changes: broadcast::channel(16).0,
    };
    let port = Cli::parse().port;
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
