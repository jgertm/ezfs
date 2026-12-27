//! The server reads site files from the directories and tar archives in its Bazel data.
//! It restricts file access to those assets. It writes telemetry records.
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
//!
//! A native program posts the complete chunks of its session records to
//! `/records/<session>/<chunk>.rec` (record/README.md) with its device's
//! token. The server keeps a chunk only if the SHA-256 of the token is
//! in the keys file. It keeps the chunk in the directory of that key's
//! device. Without a keys file it keeps no chunk.
//!
//! `/adsb/trace/<address>/<day>` answers the trace of an aircraft on a
//! UTC day, as `/adsb/trace/71be20/2024-07-04`, or the `latest`, from
//! adsb.lol (adsb/README.md). `/adsb?url=<link>` is the page that flies
//! the recording a link shows. Both are only there with
//! `--fetch-recordings`. No address in a request is ever asked.

use std::collections::BTreeMap;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_ENCODING, CONTENT_TYPE, ETAG, IF_NONE_MATCH, LINK, LOCATION, RETRY_AFTER};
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
    /// in: by default ~/.local/state/ezfs/telemetry
    #[arg(long)]
    telemetry_dir: Option<PathBuf>,

    /// Directory to keep the session records that devices send, as
    /// <device>/<session>/<chunk>.rec: by default ~/.local/state/ezfs/records
    #[arg(long)]
    records_dir: Option<PathBuf>,

    /// The devices that may send session records, a line each: the
    /// device's name and the SHA-256 of its token in hex. By default
    /// ~/.config/ezfs/record_keys. Without the file, no device may
    #[arg(long)]
    record_keys: Option<PathBuf>,

    /// Answer only the session records that devices post: no site, no
    /// telemetry, nothing else. For a receiver that devices on the
    /// network reach
    #[arg(long)]
    records_only: bool,

    /// The most the session records may take, GiB: the oldest chunks
    /// go first
    #[arg(long, default_value_t = 20)]
    records_cap_gib: u64,

    /// Fetch recorded flights from adsb.lol and its archives on GitHub,
    /// and their weather from the Iowa Environmental Mesonet, for the
    /// links that players open. Without it the server asks nobody
    #[arg(long)]
    fetch_recordings: bool,

    /// Directory to keep the traces of recorded flights in: by default
    /// ~/.local/state/ezfs/traces
    #[arg(long, requires = "fetch_recordings")]
    traces_dir: Option<PathBuf>,

    /// The most the traces may take, MiB: the oldest go first
    #[arg(long, default_value_t = 256)]
    traces_cap_mib: u64,

    /// Ask this host for recorded flights and their weather, as
    /// http://127.0.0.1:1, in place of adsb.lol, GitHub and the Iowa
    /// Environmental Mesonet: for a test, which asks no other machine
    #[arg(long, value_name = "ORIGIN", requires = "fetch_recordings")]
    traces_from: Option<String>,
}

/// The most a chunk of a session record may be, bytes: five minutes of
/// frames are well below 1 MB.
const RECORD_MAX: usize = 64 << 20;

/// Where session records are kept, and the file of the devices that
/// may send them.
struct Records {
    dir: PathBuf,
    keys: PathBuf,
    /// The most the records take, bytes (`record::files::prune`).
    cap: u64,
}

/// The device whose token `authorization` holds (`Bearer <token>`), as
/// the keys file names it: a name of letters, digits and dashes.
fn device(keys: &str, authorization: &str) -> Option<String> {
    use sha2::Digest;
    let token = authorization.strip_prefix("Bearer ")?.trim();
    if token.is_empty() {
        return None;
    }
    let hash: String = sha2::Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    keys.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).find_map(|line| {
        let (name, key) = line.split_once(char::is_whitespace)?;
        let ok = name.len() <= 32 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        (ok && key.trim().eq_ignore_ascii_case(&hash)).then(|| name.to_string())
    })
}

/// Keeps a chunk of a session record that a device sent. Its name and
/// its header must agree. The file is whole before it has its name.
fn keep_record(records: &Records, device: &str, session: &str, chunk: &str, body: &[u8]) -> Result<PathBuf, (StatusCode, String)> {
    let number = record::files::chunk_name_ok(chunk).ok_or((StatusCode::BAD_REQUEST, "not a chunk's name".to_string()))?;
    if !record::files::session_name_ok(session) {
        return Err((StatusCode::BAD_REQUEST, "not a session's name".into()));
    }
    let (header, _) = record::files::header(body).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    if header.session != session || header.chunk != number {
        return Err((StatusCode::BAD_REQUEST, "the chunk's header names another chunk".into()));
    }
    let dir = records.dir.join(device).join(session);
    let internal = |e: io::Error| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    fs::create_dir_all(&dir).map_err(internal)?;
    let path = dir.join(chunk);
    let part = dir.join(format!("{chunk}.receiving"));
    fs::write(&part, body).map_err(internal)?;
    fs::rename(&part, &path).map_err(internal)?;
    record::files::prune(&records.dir, records.cap);
    Ok(path)
}

/// Takes in a chunk of a session record from a device with a token.
async fn receive_record(State(site): State<Site>, axum::extract::Path((session, chunk)): axum::extract::Path<(String, String)>, headers: HeaderMap, body: Bytes) -> Response {
    let records = site.records.clone();
    let authorization = headers.get(axum::http::header::AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let kept = tokio::task::spawn_blocking(move || {
        let keys = fs::read_to_string(&records.keys).unwrap_or_default();
        let device = device(&keys, &authorization).ok_or((StatusCode::FORBIDDEN, "no device has that token".to_string()))?;
        keep_record(&records, &device, &session, &chunk, &body).map(|_| format!("record: {device} {session} {chunk}"))
    })
    .await;
    match kept {
        Ok(Ok(line)) => {
            println!("{line}");
            (StatusCode::CREATED, "kept").into_response()
        }
        Ok(Err((status, e))) => (status, e).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// The trace of an aircraft on a day, gzipped JSON, or why there is none
/// in the words the page shows.
async fn recorded_trace(State(traces): State<Arc<adsb::Keeper>>, axum::extract::Path((icao, day)): axum::extract::Path<(String, String)>, request: axum::extract::Request) -> Response {
    use recording::fetch::Failure;
    let latest = day == "latest";
    let (Some(icao), true, at) = (recording::link::icao(&icao), icao.len() <= 7, recording::link::day(&day)) else {
        return (StatusCode::BAD_REQUEST, "not an aircraft's address").into_response();
    };
    if at.is_none() && !latest {
        return (StatusCode::BAD_REQUEST, "not a day").into_response();
    }
    let never = (CACHE_CONTROL, "no-store");
    match traces.trace(&icao, at, visitor(&request)).await {
        // The licence goes with the data: Open Database License 1.0, 4.2.
        Ok(trace) => (
            [(CONTENT_TYPE, "application/json"), (CONTENT_ENCODING, "gzip"), (CACHE_CONTROL, "private, max-age=600"), (LINK, TRACE_LICENCE)],
            trace,
        )
            .into_response(),
        Err(Failure::Busy(wait)) => {
            (StatusCode::SERVICE_UNAVAILABLE, [never, (RETRY_AFTER, &format!("{:.0}", wait.ceil()))], Failure::Busy(wait).to_string()).into_response()
        }
        Err(Failure::Fault) => (StatusCode::BAD_GATEWAY, [never], Failure::Fault.to_string()).into_response(),
        Err(failure) => (StatusCode::NOT_FOUND, [never], failure.to_string()).into_response(),
    }
}

/// The weather reports of some airports about an hour, as the archive has
/// them: `/adsb/weather/KSFO-KOAK/<POSIX seconds>`.
async fn past_weather(State(traces): State<Arc<adsb::Keeper>>, axum::extract::Path((stations, utc)): axum::extract::Path<(String, i64)>, request: axum::extract::Request) -> Response {
    use recording::weather;
    let stations: Option<Vec<String>> = stations.split('-').map(weather::station).collect();
    let Some(stations) = stations.filter(|s| s.len() <= weather::STATIONS && (0..=1 << 36).contains(&utc)) else {
        return (StatusCode::BAD_REQUEST, "not airports and a time").into_response();
    };
    match traces.reports(&stations, weather::hour(utc as f64), visitor(&request)).await {
        Ok(reports) => ([(CONTENT_TYPE, "text/plain; charset=utf-8"), (CACHE_CONTROL, "private, max-age=600")], reports).into_response(),
        Err(failure) => (StatusCode::BAD_GATEWAY, [(CACHE_CONTROL, "no-store")], failure.to_string()).into_response(),
    }
}

/// Who asks, by the address of the connection.
fn visitor(request: &axum::extract::Request) -> IpAddr {
    request.extensions().get::<ConnectInfo<SocketAddr>>().map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |c| c.0.ip())
}

/// Whose a trace is, and its licence, as links (RFC 8288).
const TRACE_LICENCE: &str = "<https://opendatacommons.org/licenses/odbl/1-0/>; rel=\"license\", <https://adsb.lol/>; rel=\"author\"; title=\"adsb.lol\"";

/// The page that flies the recording a link shows: the simulator's, with
/// the link in its address. The link is all that is after `url=`, because
/// one that was pasted as it is has `&` in it too.
async fn recorded(uri: Uri) -> Response {
    let query = uri.query().unwrap_or("");
    let link = query.strip_prefix("url=").or_else(|| query.split_once("&url=").map(|(_, link)| link)).unwrap_or("");
    let link = recording::link::decoded(link).unwrap_or_default();
    let to = if link.is_empty() { "/".to_string() } else { format!("/?adsb={}", recording::link::encoded(&link)) };
    (StatusCode::FOUND, [(LOCATION, to), (CACHE_CONTROL, "no-store".into())]).into_response()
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

/// The index of the tars this server serves files from as well, beside
/// the files in its directory: its runfiles path, given when the server
/// is built (`//server:packed`; site/defs.bzl, `tars_index`). It says
/// where each file is in which tar, so a start reads no tar.
const TARS_INDEX: Option<&str> = option_env!("SITE_TARS_INDEX");

/// The files in tars: by `TARS_INDEX` as built, or for a server built
/// without it, from the tars `SITE_TARS` in its environment names.
fn tars(root: &Path) -> io::Result<Tarred> {
    match TARS_INDEX {
        Some(index) => site::indexed(root, &std::fs::read_to_string(root.join(index)).map_err(|e| io::Error::new(e.kind(), format!("{index}: {e}")))?),
        None => tarred(root, &std::env::var("SITE_TARS").unwrap_or_default()),
    }
}

/// The directory of the page served at `/` and of its build's id, if
/// they are not the site's own (`web/index.html`, `web/build.txt`):
/// given when the server is built (`//server:lifecycle`).
const PAGE: Option<&str> = option_env!("SITE_PAGE");

/// The id of the build the site is, written beside the page by
/// web/stamp.py: README, "One build at a time".
fn build_file(root: &Path) -> PathBuf {
    root.join(PAGE.unwrap_or("web")).join("build.txt")
}

/// The file a request path asks for: `site::resolve`, with `PAGE`'s
/// page at `/`.
fn file_of(root: &Path, url_path: &str) -> Option<PathBuf> {
    match PAGE {
        Some(page) if url_path == "/" => Some(root.join(page).join("index.html")),
        _ => resolve(root, url_path),
    }
}

/// The header every file is served with, naming the build it is of.
const BUILD_HEADER: &str = "x-ezfs-build";

use site::{BINARY, Tarred, content_type, resolve, tarred};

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
    records: Arc<Records>,
    /// Who fetches recorded flights, if the server does
    /// (`--fetch-recordings`).
    traces: Option<Arc<adsb::Keeper>>,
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
/// `x-ezfs-build`, read for each request so that it changes the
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
    let build = tokio::fs::read_to_string(build_file(&site.root)).await.map(|b| b.trim().to_string()).unwrap_or_default();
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
    let Some(path) = file_of(&site.root, uri.path()) else {
        return missing();
    };
    let Some(mut body) = read(site, &path).await else {
        return missing();
    };
    if path.ends_with(site::INDEX) {
        if let Some(page) = filled(site, &body).await {
            body = page;
        }
    }
    // A version the public site has no object for is not served here
    // either.
    if let Some(asked) = version(uri) {
        if !labelled(site, &path, &body, asked).await {
            let said = format!("{}: asked for as {asked}, and it is {}: the public site has no such object", uri.path(), label(&body));
            return ((StatusCode::NOT_FOUND, [(CACHE_CONTROL, "no-store")], said).into_response(), 0);
        }
    }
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

/// The page with the site's commit filled in, if the site has one, and
/// whether the server fetches recordings; None for the page as it is.
async fn filled(site: &Site, page: &[u8]) -> Option<Vec<u8>> {
    let page = std::str::from_utf8(page).ok()?;
    let commit = tokio::fs::read_to_string(site.root.join(site::COMMIT)).await.ok();
    let named = commit.and_then(|commit| site::with_commit(page, &commit));
    let fetches = site.traces.as_ref().and_then(|_| site::with_recordings(named.as_deref().unwrap_or(page)));
    fetches.or(named).map(String::into_bytes)
}

/// Whether a request names a version of the file it asks for.
fn versioned(uri: &Uri) -> bool {
    version(uri).is_some()
}

/// The version of the file a request names (`?v=`).
fn version(uri: &Uri) -> Option<&str> {
    uri.query().into_iter().flat_map(|q| q.split('&')).find_map(|pair| pair.strip_prefix("v="))
}

/// A file of the site, from its directory or from a tar.
async fn read(site: &Site, path: &Path) -> Option<Vec<u8>> {
    match tokio::fs::read(path).await {
        Ok(body) => Some(body),
        Err(_) => untar(&site.tarred, path.strip_prefix(site.root.as_ref()).ok().and_then(Path::to_str).unwrap_or("")).await,
    }
}

/// A file's label: the first 8 bytes of its SHA-256, hex. The public
/// site holds each file as the object `<label>/<path>` and no other
/// (deploy/src/release.rs, `object_key`).
fn label(body: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(body)[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether the public site has the file at `path` under the label
/// `asked`: its own, or for a page of an index of tiles the label that
/// index asks for it under (`terrain_format::Index::page_label`), as
/// the release names it too (deploy/src/release.rs, `page_labels`).
async fn labelled(site: &Site, path: &Path, body: &[u8], asked: &str) -> bool {
    if label(body) == asked {
        return true;
    }
    let Some(relative) = path.strip_prefix(site.root.as_ref()).ok().and_then(Path::to_str).filter(|p| p.ends_with(".page")) else { return false };
    for index in terrain_format::INDEXES {
        let Some(json) = read(site, &site.root.join(index)).await.and_then(|json| String::from_utf8(json).ok()) else { continue };
        let Ok(index) = terrain_format::Index::from_json(&json) else { continue };
        if index.page_label(relative).is_some_and(|label| label == asked) {
            return true;
        }
    }
    false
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
/// at most 24 requests at once (README, "Terrain in the simulator").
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
        tarred: Arc::new(if cli.records_only { tarred(&root, "")? } else { tars(&root)? }),
        root: Arc::new(root),
        log_requests: cli.log_requests,
        latency: std::time::Duration::from_millis(cli.latency_ms),
        telemetry: Arc::new(Telemetry {
            dir: cli.telemetry_dir.unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state/ezfs/telemetry")
            }),
            written: Mutex::default(),
        }),
        records: Arc::new(Records {
            dir: cli.records_dir.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state/ezfs/records")),
            keys: cli.record_keys.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/ezfs/record_keys")),
            cap: cli.records_cap_gib << 30,
        }),
        traces: cli.fetch_recordings.then(|| Arc::new(adsb::Keeper::new(
            cli.traces_from.map_or_else(recording::fetch::Hosts::default, |host| recording::fetch::Hosts { api: host.clone(), archive: host.clone(), weather: host }),
            cli.traces_dir.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state/ezfs/traces")),
            cli.traces_cap_mib << 20,
        ))),
    };
    let (address, port) = (cli.address, cli.port);
    let listener = tokio::net::TcpListener::bind((address, port))
        .await
        .map_err(|e| io::Error::new(e.kind(), format!("cannot listen on {address} port {port}: {e}")))?;
    // Port 0 asks for any free one: say which it is. The tests start
    // the server so (`gallery::serve`) and read it from this line.
    let port = listener.local_addr()?.port();
    if cli.records_only {
        println!("ezfs records at http://localhost:{port}/records/ (listening on {address}): nothing else");
        return axum::serve(listener, records_router(site)).await;
    }
    if address.is_unspecified() {
        println!("ezfs at http://localhost:{port}/ (listening on all interfaces)");
    } else {
        println!("ezfs at http://localhost:{port}/ (listening on {address} only)");
    }

    if site.traces.is_some() {
        println!("recorded flights are fetched from adsb.lol (Open Database License 1.0)");
    }

    axum::serve(listener, router(site).into_make_service_with_connect_info::<SocketAddr>()).await
}

/// What a receiver of session records answers (`--records-only`): the
/// chunks devices post, and nothing else.
fn records_router(site: Site) -> Router {
    Router::new()
        .route("/records/{session}/{chunk}", axum::routing::post(receive_record).layer(DefaultBodyLimit::max(RECORD_MAX)))
        .with_state(site)
}

/// What a server that fetches recorded flights answers besides.
fn recordings_router<S: Clone + Send + Sync + 'static>(traces: Arc<adsb::Keeper>) -> Router<S> {
    Router::new()
        .route("/adsb", axum::routing::get(recorded))
        .route("/adsb/", axum::routing::get(recorded))
        .route("/adsb/trace/{icao}/{day}", axum::routing::get(recorded_trace))
        .route("/adsb/weather/{stations}/{utc}", axum::routing::get(past_weather))
        .with_state(traces)
}

/// What the server answers: telemetry posted, and the site's files.
fn router(site: Site) -> Router {
    let recordings = site.traces.clone().map_or_else(Router::new, recordings_router);
    Router::new()
        // A larger body is refused before it is read.
        .route("/telemetry", axum::routing::post(receive_telemetry).layer(DefaultBodyLimit::max(telemetry::MAX_BYTES)))
        .route("/records/{session}/{chunk}", axum::routing::post(receive_record).layer(DefaultBodyLimit::max(RECORD_MAX)))
        .merge(recordings)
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

    /// Traces from hosts that do not answer: no test asks another machine.
    fn traces(root: &Path) -> Arc<adsb::Keeper> {
        let host = || "http://127.0.0.1:1".to_string();
        Arc::new(adsb::Keeper::new(recording::fetch::Hosts { api: host(), archive: host(), weather: host() }, root.join("traces"), 1 << 20))
    }

    /// Answers a request for `target`, sent as it is written, with
    /// nothing normalised on the way, by a server of `root`: the status.
    fn status(root: &Path, target: &str) -> u16 {
        ask(root, &format!("GET {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"), router)
    }

    /// Sends `request`, as it is written, to a server of `root` that
    /// `routes` makes: the status.
    fn ask(root: &Path, request: &str, routes: fn(Site) -> Router) -> u16 {
        use std::io::{Read, Write};
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let site = Site {
            root: Arc::new(root.to_path_buf()),
            tarred: Arc::new(tarred(root, "").unwrap()),
            log_requests: false,
            latency: std::time::Duration::ZERO,
            telemetry: Arc::new(Telemetry { dir: root.join("telemetry"), written: Mutex::default() }),
            records: Arc::new(Records { dir: root.join("records"), keys: root.join("record_keys"), cap: 1 << 30 }),
            traces: None,
        };
        let listener = runtime.block_on(tokio::net::TcpListener::bind(("127.0.0.1", 0))).unwrap();
        let port = listener.local_addr().unwrap().port();
        runtime.spawn(async move { axum::serve(listener, routes(site)).await });
        let request = request.to_string();
        let asked = std::thread::spawn(move || {
            let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream.write_all(request.as_bytes()).unwrap();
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

    /// A chunk is kept for the device whose token's hash is in the keys
    /// file, under that device's name. Another token, a name that climbs
    /// out, or a header that names another chunk is refused.
    #[test]
    fn records_are_kept_only_from_known_devices() {
        use sha2::Digest;
        let dir = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("records");
        let hash: String = sha2::Sha256::digest(b"deck-token").iter().map(|b| format!("{b:02x}")).collect();
        let keys = format!("# device sha256(token)\nsteamdeck {hash}\n");
        assert_eq!(device(&keys, "Bearer deck-token").as_deref(), Some("steamdeck"));
        assert_eq!(device(&keys, "Bearer other"), None);
        assert_eq!(device(&keys, &format!("Bearer {hash}")), None, "the hash is not the token");
        assert_eq!(device("", "Bearer deck-token"), None);
        let records = Records { dir: dir.clone(), keys: dir.join("keys"), cap: 1 << 30 };
        let session = "20261213T101500Z-1a2b";
        let header = record::Header { format: record::FORMAT, session: session.into(), chunk: 3, started: 0.0, from: 0.0, build: String::new(), release: String::new(), seed: 0, query: "?".into(), size: [1, 1], present: "fifo".into(), gpu: String::new(), follows: String::new() };
        let mut body = record::MAGIC.to_vec();
        body.extend(serde_json::to_vec(&header).unwrap());
        body.push(b'\n');
        let path = keep_record(&records, "steamdeck", session, "00003.rec", &body).unwrap();
        assert_eq!(path, dir.join("steamdeck").join(session).join("00003.rec"));
        assert_eq!(fs::read(&path).unwrap(), body);
        for (name, chunk) in [(session, "00004.rec"), ("../x", "00003.rec"), (session, "../00003.rec"), (session, "00003.part")] {
            assert!(keep_record(&records, "steamdeck", name, chunk, &body).is_err(), "{name} {chunk}");
        }
        assert!(keep_record(&records, "steamdeck", session, "00003.rec", b"not a record").is_err());
    }

    /// A receiver of records (`--records-only`) answers nothing but a
    /// chunk's post: no page, no file, no telemetry. A chunk with a known
    /// token is kept; one with another token is refused.
    #[test]
    fn a_receiver_answers_records_only() {
        use sha2::Digest;
        let root = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("receiver");
        fs::create_dir_all(root.join("web")).unwrap();
        fs::write(root.join("web/index.html"), "page").unwrap();
        let hash: String = sha2::Sha256::digest(b"deck-token").iter().map(|b| format!("{b:02x}")).collect();
        fs::write(root.join("record_keys"), format!("steamdeck {hash}\n")).unwrap();
        let get = |target: &str| ask(&root, &format!("GET {target} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"), records_router);
        assert_eq!(status(&root, "/web/index.html"), 200, "the site's server serves the page");
        for target in ["/", "/web/index.html", "/telemetry", "/records/20261213T101500Z-1a2b/00000.rec"] {
            assert!(get(target) >= 400, "{target}");
        }
        let session = "20261213T101500Z-1a2b";
        let header = record::Header { format: record::FORMAT, session: session.into(), chunk: 0, started: 0.0, from: 0.0, build: String::new(), release: String::new(), seed: 0, query: "?".into(), size: [1, 1], present: "fifo".into(), gpu: String::new(), follows: String::new() };
        let body = [record::MAGIC, &serde_json::to_vec(&header).unwrap(), b"\n"].concat();
        let post = |token: &str| {
            let head = format!("POST /records/{session}/00000.rec HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            ask(&root, &(head + std::str::from_utf8(&body).unwrap()), records_router)
        };
        assert_eq!(post("wrong"), 403);
        assert!(!root.join("records/steamdeck").exists());
        assert_eq!(post("deck-token"), 201);
        assert_eq!(fs::read(root.join("records/steamdeck").join(session).join("00000.rec")).unwrap(), body);
    }

    /// A trace is asked for by an address and a day and nothing else, and
    /// a link goes into the page's address whole.
    #[test]
    fn a_recorded_flight_is_named_by_address_and_day() {
        let status = |root: &PathBuf, target: &str| {
            let fetches = |site: Site| router(Site { traces: Some(traces(&site.root)), ..site });
            ask(root, &format!("GET {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"), fetches)
        };
        let root = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("recorded");
        fs::create_dir_all(&root).unwrap();
        for target in ["/adsb/trace/71be2/2024-07-04", "/adsb/trace/71be20/2024-02-30", "/adsb/trace/71be20/https:%2F%2Fexample.org", "/adsb/trace/71be20,71be21/latest"] {
            assert_eq!(status(&root, target), 400, "{target}");
        }
        assert_eq!(status(&root, "/adsb/trace/71be20/2020-01-01"), 404);
        assert_eq!(status(&root, "/adsb/trace/71be20/2024-07-04"), 502, "no host answers");
        for target in ["/adsb/weather/KSF/1720000000", "/adsb/weather/KSFO/now", "/adsb/weather/KSFO&x=1/1720000000"] {
            assert_eq!(status(&root, target), 400, "{target}");
        }
        assert_eq!(status(&root, "/adsb/weather/KSFO-KOAK/1720000000"), 502);
        assert_eq!(status(&root, "/adsb"), 302);
        let to = |target: &str| {
            let response = tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(recorded(target.parse().unwrap()));
            response.headers()[LOCATION].to_str().unwrap().to_string()
        };
        let page = "/?adsb=https%3A%2F%2Fglobe.example.org%2F%3Ficao%3D71be20%26showTrace%3D2024-07-04";
        assert_eq!(to("/adsb?url=https://globe.example.org/?icao=71be20&showTrace=2024-07-04"), page, "as it was pasted");
        assert_eq!(to("/adsb?url=https%3A%2F%2Fglobe.example.org%2F%3Ficao%3D71be20%26showTrace%3D2024-07-04"), page);
        assert_eq!(to("/adsb?url=//example.org"), "/?adsb=%2F%2Fexample.org");
    }

    /// A server that was not told to fetch recorded flights has nothing
    /// that could, no route for them, and a page that asks for none.
    #[test]
    fn by_default_no_recording_is_fetched() {
        assert!(!Cli::parse_from(["server"]).fetch_recordings);
        assert!(Cli::try_parse_from(["server", "--traces-from", "http://127.0.0.1:1"]).is_err());
        let root = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("off");
        fs::create_dir_all(&root).unwrap();
        for target in ["/adsb", "/adsb/", "/adsb?url=https://globe.example.org/?icao=71be20", "/adsb/trace/71be20/latest", "/adsb/trace/71be20/2024-07-04", "/adsb/weather/KSFO/1720000000"] {
            assert_eq!(status(&root, target), 404, "{target}");
        }
    }

    /// The page names the commit of a site that has one, and
    /// says whether the server fetches recordings.
    #[test]
    fn the_page_names_the_commit() {
        let root = PathBuf::from(std::env::var_os("TEST_TMPDIR").expect("run by bazel")).join("commit");
        fs::create_dir_all(root.join("web")).unwrap();
        let site = Site {
            root: Arc::new(root.clone()),
            tarred: Arc::default(),
            log_requests: false,
            latency: std::time::Duration::ZERO,
            telemetry: Arc::new(Telemetry { dir: root.join("telemetry"), written: Mutex::default() }),
            records: Arc::new(Records { dir: root.join("records"), keys: root.join("record_keys"), cap: 0 }),
            traces: None,
        };
        fs::write(root.join(site::INDEX), r#"<meta name="ezfs-commit" content="">"#).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let page = |site: &Site| {
            let (response, _) = runtime.block_on(answer(site, &Uri::from_static("/"), &HeaderMap::new()));
            let body = runtime.block_on(axum::body::to_bytes(response.into_body(), 1 << 20)).unwrap();
            String::from_utf8(body.to_vec()).unwrap()
        };
        assert_eq!(page(&site), r#"<meta name="ezfs-commit" content="">"#);
        fs::write(root.join(site::COMMIT), "0123abcde\n").unwrap();
        assert_eq!(page(&site), r#"<meta name="ezfs-commit" content="0123abcde">"#);
        fs::write(root.join(site::INDEX), r#"<meta name="ezfs-recordings" content="">"#).unwrap();
        assert_eq!(page(&site), r#"<meta name="ezfs-recordings" content="">"#);
        let fetches = Site { traces: Some(traces(&root)), ..site.clone() };
        assert_eq!(page(&fetches), r#"<meta name="ezfs-recordings" content="fetched">"#);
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
