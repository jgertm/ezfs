//! `bazelisk run //deploy:load -- <scenario> ...`: a load test of the
//! public site (deploy/README.md, "Load testing").
//!
//!     start      N players load the page
//!     fly        N players load it and fly the recorded flight for M minutes
//!     telemetry  N players' telemetry, in the page's format and cadence
//!     abuse      the hostile cases (src/cases.rs), once, from this address
//!     quota      what Cloudflare's analytics say a run consumed
//!     clean      removes the telemetry load tests wrote (and nothing else)
//!
//! Against the live site by default, within a budget of its free tiers
//! (src/budget.rs), refused beyond it without `--allow`; against the
//! stand-in with `--site http://localhost:<port> --data http://localhost:<port>`
//! (`//deploy:serve`), where nothing is budgeted. Each player has its
//! own connections, HTTP/2 to each origin as a browser has them, and
//! asks for each file when the recorded page asked for it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use clap::{Args, Parser, Subcommand};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Full, StreamBody};
use hyper::body::Frame;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use load::budget::{self, Cost, Entry};
use load::cases::{self, Case};
use load::plan::{self, Body, Kind, Origin, Request};
use load::stats::{self, Sample};
use serde_json::{Value, json};
use tokio::sync::{Mutex, Semaphore};

#[derive(Parser)]
#[command(about = "Load-tests the public site: virtual players as the page asks, within the free tiers' budget")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// N players load the page
    Start(Players),
    /// N players load the page and fly the recorded flight
    Fly(Players),
    /// N players' telemetry only, in the page's format and cadence
    Telemetry(Players),
    /// The hostile cases, once (a few hundred requests): trips this
    /// address's rate limits for a minute
    Abuse(AbuseArgs),
    /// What Cloudflare's analytics say was consumed in a run's window
    Quota(QuotaArgs),
    /// Removes the telemetry load tests wrote: sessions `10adbeef…` only
    Clean(CleanArgs),
}

#[derive(Args, Clone)]
struct Common {
    /// The site's origin
    #[arg(long, default_value = "https://ezfs.fly")]
    site: String,
    /// The data origin
    #[arg(long, default_value = "https://data.ezfs.fly")]
    data: String,
    /// Go beyond the day's budget (deploy/load/src/budget.rs)
    #[arg(long)]
    allow: bool,
    /// Print the plan and the budget, send nothing
    #[arg(long)]
    plan: bool,
    /// The report, JSON; by default under ~/.local/state/ezfs/load/
    #[arg(long)]
    out: Option<PathBuf>,
    /// Where live runs are written down, to hold a day to the budget
    #[arg(long, default_value = "~/.local/state/ezfs/load/ledger.jsonl")]
    ledger: String,
    /// The account's id and API token (deploy/README.md, Credentials):
    /// for removing the telemetry a run wrote
    #[arg(long, default_value = "~/.config/ezfs")]
    config: String,
    /// Leave the telemetry a run wrote in the bucket
    #[arg(long)]
    keep_telemetry: bool,
    /// Requests in flight at once, over all players
    #[arg(long, default_value_t = 64)]
    max_inflight: usize,
    /// Bytes a second over all players, Mbit/s: so that a run measures
    /// the site and not this machine's line (0: no cap)
    #[arg(long, default_value_t = 400.0)]
    max_mbps: f64,
}

#[derive(Args, Clone)]
struct Players {
    #[command(flatten)]
    common: Common,
    #[arg(long, default_value_t = 1)]
    players: usize,
    /// Seconds over which the players start, evenly
    #[arg(long, default_value_t = 0.0)]
    ramp: f64,
    /// Minutes of flight after the first load (fly, telemetry)
    #[arg(long, default_value_t = 1.0)]
    minutes: f64,
    /// The recorded page's fetches (//deploy:fetches_test)
    #[arg(long, default_value = "~/.local/state/ezfs/logs/fetches.json")]
    recording: String,
    /// The recording on a phone's screen (fetches-phone.json)
    #[arg(long)]
    phone: bool,
    /// Leave out the sound's worklet and wasm, which a page fetches when
    /// the player first touches it
    #[arg(long)]
    no_sound: bool,
    /// Players' telemetry too (fly)
    #[arg(long)]
    telemetry: bool,
    /// A real session's records, as pull-telemetry writes them; by
    /// default the newest in ~/.local/state/ezfs/telemetry
    #[arg(long)]
    template: Option<String>,
    /// The data bucket's keys as they are now, for objects changed since
    /// the recording and for `--scatter`: a release.json, a manifest
    /// ({"keys": [...]}), or `live`, the newest manifest in the data
    /// bucket (an R2 list and a read)
    #[arg(long)]
    keys: Option<String>,
    /// Spread players over the world: each object one of the same kind
    /// no other player asks for (a cold region); needs `--keys`
    #[arg(long)]
    scatter: bool,
    /// Requests in flight at once for one player
    #[arg(long, default_value_t = 16)]
    player_inflight: usize,
}

#[derive(Args, Clone)]
struct AbuseArgs {
    #[command(flatten)]
    common: Common,
    /// Only these cases (src/cases.rs), by name
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
}

#[derive(Args)]
struct QuotaArgs {
    /// A run's report: its window, and where the answer is added
    #[arg(long)]
    report: Option<PathBuf>,
    /// Or a window, s since 1970
    #[arg(long)]
    since: Option<u64>,
    #[arg(long)]
    until: Option<u64>,
    #[arg(long, default_value = "~/.config/ezfs")]
    config: String,
}

#[derive(Args)]
struct CleanArgs {
    /// Say what would go, remove nothing
    #[arg(long)]
    dry_run: bool,
    #[arg(long, default_value = "~/.config/ezfs")]
    config: String,
}

fn home(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(rest),
        None => PathBuf::from(path),
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).expect("after 1970").as_secs()
}

/// Whether an origin is this machine's: the stand-in, which is not budgeted.
fn local(origin: &str) -> bool {
    let authority = origin.split("://").nth(1).unwrap_or(origin).split('/').next().unwrap_or("");
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    };
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

// ---------------------------------------------------------------- HTTP

type ReqBody = BoxBody<Bytes, std::io::Error>;
type Http = Client<hyper_rustls::HttpsConnector<HttpConnector>, ReqBody>;

/// A browser's connections to one origin: HTTP/2 over TLS, one
/// connection that every request shares; HTTP/1.1 to the stand-in.
fn client(origin: &str) -> Http {
    // ring has no post-quantum key exchange, which browsers offer now
    // (rustls 0.23.48 deprecates it for that): a load test's handshakes
    // carry nothing secret, and aws-lc-rs, which has it, needs CMake.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("ring has TLS 1.2 and 1.3")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let https = hyper_rustls::HttpsConnectorBuilder::new().with_tls_config(tls).https_or_http().enable_http1().enable_http2().build();
    let mut builder = Client::builder(TokioExecutor::new());
    builder.http2_only(origin.starts_with("https://")).pool_idle_timeout(Duration::from_secs(300));
    builder.build(https)
}

/// A cap on bytes a second over the whole run: bodies are read no
/// faster, and the time held back is counted.
struct Cap {
    rate: f64,
    state: Mutex<(f64, Instant)>,
}

impl Cap {
    async fn take(&self, bytes: usize) -> f64 {
        let wait = {
            let mut s = self.state.lock().await;
            let now = Instant::now();
            s.0 = (s.0 + now.duration_since(s.1).as_secs_f64() * self.rate).min(self.rate * 0.05);
            s.1 = now;
            s.0 -= bytes as f64;
            if s.0 < 0.0 { -s.0 / self.rate } else { 0.0 }
        };
        if wait > 0.0 {
            tokio::time::sleep(Duration::from_secs_f64(wait)).await;
        }
        wait
    }
}

#[derive(Default)]
struct Progress {
    done: AtomicUsize,
    bytes: AtomicU64,
    ok: AtomicUsize,
    refused: AtomicUsize,
    failed: AtomicUsize,
    players_done: AtomicUsize,
}

struct Run {
    site: String,
    data: String,
    begun: Instant,
    inflight: Semaphore,
    max_inflight: usize,
    cap: Option<Cap>,
    progress: Progress,
}

const USER_AGENT: &str = "ezfs-load/1 (the site's own load test, deploy/load)";

fn body(b: &Body) -> ReqBody {
    match b {
        Body::None => Empty::new().map_err(|never| match never {}).boxed(),
        Body::Bytes(bytes) => Full::new(Bytes::from(bytes.as_ref().clone())).map_err(|never| match never {}).boxed(),
        Body::Streamed(bytes) => {
            let chunks: Vec<Result<Frame<Bytes>, std::io::Error>> = bytes.chunks(64 * 1024).map(|c| Ok(Frame::data(Bytes::copy_from_slice(c)))).collect();
            BodyExt::boxed(StreamBody::new(futures_util::stream::iter(chunks)))
        }
    }
}

/// Sends one request and reads its answer to the end.
async fn fetch(http: &Http, run: &Run, player: usize, r: &Request) -> Sample {
    let base = match r.origin {
        Origin::Site => &run.site,
        Origin::Data => &run.data,
    };
    let n = match (&r.body, r.path.as_str()) {
        (Body::Bytes(b), "/telemetry") => serde_json::from_slice::<Value>(b).ok().and_then(|v| v["n"].as_u64()),
        _ => None,
    };
    let mut sample = Sample {
        player,
        kind: r.kind,
        origin: r.origin,
        path: r.path.clone(),
        sent: run.begun.elapsed().as_secs_f64(),
        status: 0,
        ttfb: 0.0,
        total: 0.0,
        wire: 0,
        cache: None,
        site_answered: false,
        first_load: r.first_load,
        label: r.label.clone(),
        text: String::new(),
        n,
        error: None,
        held: 0.0,
    };
    let mut builder = hyper::Request::builder().method(r.method).uri(format!("{base}{}", r.path)).header("user-agent", USER_AGENT);
    for (name, value) in &r.headers {
        builder = builder.header(name, value);
    }
    let request = match builder.body(body(&r.body)) {
        Ok(request) => request,
        Err(e) => {
            sample.error = Some(e.to_string());
            return sample;
        }
    };
    let t0 = Instant::now();
    let response = match tokio::time::timeout(Duration::from_secs(120), http.request(request)).await {
        Ok(Ok(response)) => response,
        Ok(Err(e)) => {
            sample.error = Some(format!("{e:?}"));
            sample.total = t0.elapsed().as_secs_f64();
            return sample;
        }
        Err(_) => {
            sample.error = Some("no answer in 120 s".into());
            sample.total = t0.elapsed().as_secs_f64();
            return sample;
        }
    };
    sample.ttfb = t0.elapsed().as_secs_f64();
    sample.status = response.status().as_u16();
    let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    sample.cache = header("cf-cache-status");
    // The site's answers name the build; Cloudflare's own refusals (the
    // WAF's, the quota's) do not. An object is the bucket's answer.
    sample.site_answered = match r.origin {
        Origin::Site => header("x-ezfs-build").is_some(),
        Origin::Data => header("access-control-allow-origin").is_some() || sample.status == 200,
    };
    let keep_text = matches!(r.kind, Kind::Telemetry | Kind::Abuse);
    let mut text = Vec::new();
    let mut incoming = response.into_body();
    let deadline = t0 + Duration::from_secs(300);
    loop {
        let frame = match tokio::time::timeout_at(deadline.into(), incoming.frame()).await {
            Ok(Some(Ok(frame))) => frame,
            Ok(Some(Err(e))) => {
                sample.error = Some(format!("the body: {e:?}"));
                break;
            }
            Ok(None) => break,
            Err(_) => {
                sample.error = Some("the body took over 300 s".into());
                break;
            }
        };
        if let Some(data) = frame.data_ref() {
            sample.wire += data.len() as u64;
            run.progress.bytes.fetch_add(data.len() as u64, Ordering::Relaxed);
            if keep_text && text.len() < 512 {
                text.extend_from_slice(&data[..data.len().min(512 - text.len())]);
            }
            if let Some(cap) = &run.cap {
                sample.held += cap.take(data.len()).await;
            }
        }
    }
    sample.text = String::from_utf8_lossy(&text).into_owned();
    sample.total = t0.elapsed().as_secs_f64();
    let p = &run.progress;
    p.done.fetch_add(1, Ordering::Relaxed);
    match sample.status {
        _ if sample.error.is_some() => p.failed.fetch_add(1, Ordering::Relaxed),
        200..=399 => p.ok.fetch_add(1, Ordering::Relaxed),
        _ => p.refused.fetch_add(1, Ordering::Relaxed),
    };
    sample
}

/// One player: its requests, each when the recorded page asked for it
/// (after `start`), at most `inflight` at once, on its own connections.
async fn player(run: Arc<Run>, p: usize, start: f64, requests: Vec<Request>, inflight: usize) -> Vec<Sample> {
    let (site, data) = (client(&run.site), client(&run.data));
    let own = Arc::new(Semaphore::new(inflight.max(1)));
    let mut tasks = vec![];
    for r in requests {
        let due = run.begun + Duration::from_secs_f64(start + r.at);
        tokio::time::sleep_until(due.into()).await;
        let mine = own.clone().acquire_owned().await.expect("never closed");
        let (run, http) = (run.clone(), if r.origin == Origin::Site { site.clone() } else { data.clone() });
        tasks.push(tokio::spawn(async move {
            let _all = run.inflight.acquire().await.expect("never closed");
            let sample = fetch(&http, &run, p, &r).await;
            drop(mine);
            sample
        }));
    }
    let mut out = vec![];
    for t in tasks {
        out.push(t.await.expect("a request's task panicked"));
    }
    run.progress.players_done.fetch_add(1, Ordering::Relaxed);
    out
}

fn progress(run: Arc<Run>, players: usize, requests: usize) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let p = &run.progress;
            eprintln!(
                "{:>6.1} s  players {}/{}  requests {}/{}  {:.1} MB  ok {} refused {} failed {}  in flight {}",
                run.begun.elapsed().as_secs_f64(),
                p.players_done.load(Ordering::Relaxed),
                players,
                p.done.load(Ordering::Relaxed),
                requests,
                p.bytes.load(Ordering::Relaxed) as f64 / 1e6,
                p.ok.load(Ordering::Relaxed),
                p.refused.load(Ordering::Relaxed),
                p.failed.load(Ordering::Relaxed),
                run.max_inflight.saturating_sub(run.inflight.available_permits()),
            );
        }
    })
}

fn new_run(c: &Common) -> Arc<Run> {
    Arc::new(Run {
        site: c.site.trim_end_matches('/').to_string(),
        data: c.data.trim_end_matches('/').to_string(),
        begun: Instant::now(),
        inflight: Semaphore::new(c.max_inflight.max(1)),
        max_inflight: c.max_inflight.max(1),
        cap: (c.max_mbps > 0.0).then(|| Cap { rate: c.max_mbps * 1e6 / 8.0, state: Mutex::new((0.0, Instant::now())) }),
        progress: Progress::default(),
    })
}

// ---------------------------------------------------------------- what is served

/// The build the site serves: `X-Ezfs-Build` of `/`, a static asset
/// (free). Its code is asked for by it.
async fn build(site: &str) -> Result<String, String> {
    let http = client(site);
    let request = hyper::Request::builder().method("HEAD").uri(format!("{site}/")).header("user-agent", USER_AGENT).body(body(&Body::None)).map_err(|e| e.to_string())?;
    let response = http.request(request).await.map_err(|e| format!("{site}/: {e:?}"))?;
    response
        .headers()
        .get("x-ezfs-build")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .ok_or_else(|| format!("{site}/ names no build (HTTP {})", response.status()))
}

struct Credentials {
    account: String,
    token: String,
}

fn credentials(config: &str) -> Result<Credentials, String> {
    let dir = home(config);
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).map(|s| s.trim().to_string()).map_err(|e| format!("{}: {e}", dir.join(name).display()));
    Ok(Credentials { account: read("cloudflare_account_id")?, token: read("cloudflare_api_token")? })
}

fn api(c: &Credentials) -> deploy::host::Cloudflare {
    deploy::host::Cloudflare { account: c.account.clone(), token: c.token.clone(), script: String::new(), scratch: scratch() }
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ezfs-load-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// A bucket of the account, through R2's S3 API with the token's key
/// pair (deploy/README.md, Credentials).
fn bucket(c: &Credentials, name: &str) -> Result<deploy::store::R2Bucket, String> {
    let verified = api(c).call("GET", &format!("/accounts/{}/tokens/verify", c.account), None, vec![], None)?;
    let id = verified["result"]["id"].as_str().ok_or("the token has no id")?.to_string();
    Ok(deploy::store::R2Bucket { account: c.account.clone(), bucket: name.into(), access_key: id, secret: deploy::release::sha256_hex(c.token.as_bytes()), scratch: scratch() })
}

/// The telemetry bucket's sessions: those of load tests, and the rest.
fn telemetry_sessions(b: &dyn deploy::store::Bucket) -> Result<(Vec<String>, usize), String> {
    let mut sessions: Vec<String> = b.list("t/")?.iter().filter_map(|k| k.split('/').nth(1).map(str::to_string)).collect();
    sessions.sort();
    sessions.dedup();
    let ours: Vec<String> = sessions.iter().filter(|s| ours(s)).cloned().collect();
    let others = sessions.len() - ours.len();
    Ok((ours, others))
}

fn ours(session: &str) -> bool {
    session.len() == 16 && session.starts_with(plan::SESSION_PREFIX) && session.chars().all(|c| c.is_ascii_hexdigit())
}

/// Removes the load tests' sessions, and nothing else.
fn clean(config: &str, dry_run: bool) -> Result<usize, String> {
    let c = credentials(config)?;
    let b = bucket(&c, "ezfs-telemetry")?;
    use deploy::store::Bucket;
    let keys: Vec<String> = b.list(&format!("t/{}", plan::SESSION_PREFIX))?.into_iter().filter(|k| k.split('/').nth(1).is_some_and(ours)).collect();
    let (_, others) = telemetry_sessions(&b)?;
    println!("{} records of load tests' sessions; {others} other sessions, left as they are", keys.len());
    if !dry_run {
        for chunk in keys.chunks(200) {
            b.delete(chunk)?;
        }
    }
    Ok(keys.len())
}

// ---------------------------------------------------------------- scenarios

fn read_json(path: &Path) -> Result<Value, String> {
    serde_json::from_slice(&std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?).map_err(|e| format!("{}: {e}", path.display()))
}

fn template(path: Option<&str>) -> Result<Vec<Value>, String> {
    let path = match path {
        Some(p) => home(p),
        None => {
            let dir = home("~/.local/state/ezfs/telemetry");
            let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == "jsonl")).collect();
            files.sort();
            files.pop().ok_or_else(|| format!("no session in {}: --template", dir.display()))?
        }
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).map_err(|e| format!("{}: {e}", path.display()))).collect()
}

/// The objects' keys for `--scatter`.
fn keys(source: &str, config: &str) -> Result<Vec<String>, String> {
    let value = if source == "live" {
        let c = credentials(config)?;
        let b = bucket(&c, "ezfs-data")?;
        use deploy::store::Bucket;
        let mut manifests = b.list(deploy::publish::MANIFESTS)?;
        manifests.sort();
        let newest = manifests.pop().ok_or("the data bucket has no manifest")?;
        let bytes = b.get(std::slice::from_ref(&newest))?.pop().flatten().ok_or("the manifest is gone")?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?
    } else {
        read_json(&home(source))?
    };
    if let Some(keys) = value["keys"].as_array() {
        return Ok(keys.iter().filter_map(|k| k.as_str().map(str::to_string)).collect());
    }
    Ok(value["objects"].as_array().ok_or("neither a manifest nor a release")?.iter().filter_map(|o| o["path"].as_str().map(str::to_string)).collect())
}

/// The most records and new sessions any one address sends in a
/// minute, and records in 10 s: what the Worker's and the edge's limits
/// by address count (all players are this one address).
fn rates(players: &[(f64, Vec<Request>)]) -> (usize, usize, usize) {
    let mut records: Vec<f64> = vec![];
    let mut sessions: Vec<f64> = vec![];
    for (start, rs) in players {
        for r in rs.iter().filter(|r| r.path == "/telemetry" && r.method == "POST") {
            records.push(start + r.at);
        }
        if let Some(first) = rs.iter().find(|r| r.path == "/telemetry") {
            sessions.push(start + first.at);
        }
    }
    let most = |v: &mut Vec<f64>, window: f64| {
        v.sort_by(f64::total_cmp);
        (0..v.len()).map(|i| v[i..].iter().take_while(|t| **t < v[i] + window).count()).max().unwrap_or(0)
    };
    (most(&mut records, 60.0), most(&mut sessions, 60.0), most(&mut records, 10.0))
}

struct Ledger {
    path: PathBuf,
    run: String,
    live: bool,
}

fn guard(c: &Common, scenario: &str, estimate: &Cost) -> Result<Ledger, String> {
    let live = !local(&c.site) || !local(&c.data);
    let ledger = Ledger { path: home(&c.ledger), run: format!("{}-{scenario}", now()), live };
    if !live {
        println!("the stand-in ({}, {}): not budgeted", c.site, c.data);
        return Ok(ledger);
    }
    let entries = budget::read(&ledger.path)?;
    let quiet = budget::quiet_until(&entries);
    if quiet > now() {
        return Err(format!("a hostile run tripped this address's limits: nothing from here for {} s more", quiet - now()));
    }
    let today = budget::spent(&entries, &budget::day(now()));
    print!("{}", budget::plan_text(&today, estimate));
    let over = budget::over(&today, estimate);
    if !over.is_empty() {
        if c.allow {
            println!("over the budget, with --allow: {}", over.join("; "));
        } else {
            return Err(format!("over the day's budget (--allow to go on): {}", over.join("; ")));
        }
    }
    Ok(ledger)
}

fn write_down(ledger: &Ledger, scenario: &str, target: &str, state: &str, cost: Cost, sessions: Vec<String>, quiet_until: u64) -> Result<(), String> {
    if !ledger.live {
        return Ok(());
    }
    budget::append(
        &ledger.path,
        &Entry { run: ledger.run.clone(), day: budget::day(now()), time: now(), scenario: scenario.into(), target: target.into(), state: state.into(), cost, sessions, quiet_until },
    )
}

fn report_path(c: &Common, scenario: &str) -> PathBuf {
    c.out.clone().unwrap_or_else(|| home("~/.local/state/ezfs/load").join(format!("{}-{scenario}.json", now())))
}

fn save(path: &Path, report: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(report).expect("plain data")).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("the report: {}", path.display());
    Ok(())
}

async fn players_run(scenario: &str, a: Players) -> Result<(), String> {
    let c = &a.common;
    let site = c.site.trim_end_matches('/').to_string();
    let recording_path = if a.phone && a.recording.ends_with("fetches.json") { a.recording.replace("fetches.json", "fetches-phone.json") } else { a.recording.clone() };
    let recording = plan::recording(&read_json(&home(&recording_path))?)?;
    let run_id = ((now() / 60) % 65_536) as u16;
    let starts = plan::starts(a.players, a.ramp);
    let started_ms = now() as f64 * 1000.0;
    let template = if scenario == "telemetry" || a.telemetry { Some(template(a.template.as_deref())?) } else { None };
    let keys = match &a.keys {
        Some(source) => Some(keys(source, &c.config)?),
        None if a.scatter => return Err("--scatter needs --keys".into()),
        None => None,
    };
    let minutes = if scenario == "start" { 0.0 } else { a.minutes };
    let until = recording.settled_at() + minutes * 60.0;
    // What the players ask for, of `build`: planned first with no build,
    // to hold the run to the budget before anything is sent, then with
    // the one the site serves.
    let make = |build: &str| -> Result<(Vec<(f64, Vec<Request>)>, Vec<String>), String> {
        let mut players: Vec<(f64, Vec<Request>)> = vec![];
        let mut sessions = vec![];
        for (p, start) in starts.iter().enumerate() {
            let mut requests = if scenario == "telemetry" { vec![] } else { plan::player(&recording, build, &site, minutes, !a.no_sound) };
            if let Some(keys) = &keys {
                let replaced = plan::current(&mut requests, keys);
                if p == 0 && replaced > 0 {
                    println!("{replaced} objects changed since the recording: asked for as they are now");
                }
                if a.scatter {
                    plan::scatter(&mut requests, keys, p, a.players);
                }
            }
            if let Some(t) = &template {
                let session = plan::session(run_id, p as u16);
                requests.extend(plan::telemetry(t, &session, started_ms + start * 1000.0, until, &site)?);
                sessions.push(session);
                requests.sort_by(|x, y| x.at.total_cmp(&y.at));
            }
            players.push((*start, requests));
        }
        Ok((players, sessions))
    };
    let (players, sessions) = make("unknown")?;
    let requests: usize = players.iter().map(|p| p.1.len()).sum();
    let estimate = budget::estimate(&players.iter().map(|p| p.1.clone()).collect::<Vec<_>>());
    println!(
        "{scenario}: {} players over {:.0} s, {requests} requests, {:.0} s of flight after the first load ({:.1} s recorded)",
        a.players,
        a.ramp,
        minutes * 60.0,
        recording.settled_at()
    );
    if template.is_some() {
        let (minute, new, ten) = rates(&players);
        println!(
            "telemetry from this one address: at most {minute} records and {new} new sessions in a minute (the Worker's limits {} and {}), {ten} records in 10 s (the WAF's rule, 100)",
            deploy::publish::RECORDS_A_MINUTE,
            deploy::publish::SESSIONS_A_MINUTE
        );
    }
    let ledger = guard(c, scenario, &estimate)?;
    if ledger.live && !sessions.is_empty() {
        let creds = credentials(&c.config)?;
        let (_, others) = telemetry_sessions(&bucket(&creds, "ezfs-telemetry")?)?;
        if others + sessions.len() > 180 {
            return Err(format!("the telemetry bucket holds {others} sessions; {} more would bring real players near its cap of 200", sessions.len()));
        }
    }
    if c.plan {
        return Ok(());
    }
    let build = build(&site).await?;
    println!("the site serves build {build}");
    let (players, _) = make(&build)?;
    write_down(&ledger, scenario, &site, "planned", estimate, sessions.clone(), 0)?;
    let run = new_run(c);
    let ticker = progress(run.clone(), players.len(), requests);
    let window = (now(), 0);
    let tasks: Vec<_> = players.into_iter().enumerate().map(|(p, (start, rs))| tokio::spawn(player(run.clone(), p, start, rs, a.player_inflight))).collect();
    let mut samples = vec![];
    for t in tasks {
        samples.extend(t.await.map_err(|e| e.to_string())?);
    }
    ticker.abort();
    let window = (window.0, now() + 1);
    let summary = stats::summarize(&samples, run.begun.elapsed().as_secs_f64());
    print!("{}", stats::table(&summary));
    if summary.first_load.n > 0 && scenario != "telemetry" {
        let f = &summary.first_load;
        println!(
            "the recorded page's own first load took {:.1} s (its pace): the network added p50 {:.2} s, p90 {:.2} s, max {:.2} s",
            recording.settled_at(),
            f.p50 - recording.settled_at(),
            f.p90 - recording.settled_at(),
            f.max - recording.settled_at()
        );
    }
    write_down(&ledger, scenario, &site, "done", summary.consumed, sessions.clone(), 0)?;
    let report = json!({
        "scenario": scenario,
        "site": site,
        "data": c.data,
        "live": ledger.live,
        "build": build,
        "players": a.players,
        "ramp": a.ramp,
        "minutes": minutes,
        "phone": a.phone,
        "telemetry": template.is_some(),
        "scatter": a.scatter,
        "keys": a.keys,
        "recorded_first_load": recording.settled_at(),
        "max_mbps": c.max_mbps,
        "window": [window.0, window.1],
        "estimate": estimate,
        "summary": summary,
        "sessions": sessions,
        "samples": samples,
    });
    save(&report_path(c, scenario), &report)?;
    if ledger.live && !sessions.is_empty() && !c.keep_telemetry {
        clean(&c.config, false)?;
    }
    Ok(())
}

async fn abuse(a: AbuseArgs) -> Result<(), String> {
    let c = a.common;
    let site = c.site.trim_end_matches('/').to_string();
    let run_id = ((now() / 60) % 65_536) as u16;
    let mut all = cases::cases(run_id);
    if !a.only.is_empty() {
        if let Some(unknown) = a.only.iter().find(|n| !all.iter().any(|k| k.name == n.as_str())) {
            return Err(format!("no case {unknown}"));
        }
        all.retain(|k| a.only.iter().any(|n| n == k.name));
    }
    let estimate = budget::estimate(&[all.iter().flat_map(|k| k.requests.clone()).collect()]);
    println!("abuse: {} cases, {} requests, from this one address", all.len(), all.iter().map(|k| k.requests.len()).sum::<usize>());
    for k in &all {
        println!("  {:<20} {:>4} × {}", k.name, k.requests.len(), k.why);
    }
    let ledger = guard(&c, "abuse", &estimate)?;
    if ledger.live {
        let creds = credentials(&c.config)?;
        let (_, others) = telemetry_sessions(&bucket(&creds, "ezfs-telemetry")?)?;
        if others + cases::sessions(&all).len() > 180 {
            return Err(format!("the telemetry bucket holds {others} sessions: too near its cap for the cases' sessions"));
        }
        println!("after this, the WAF blocks this address's telemetry for 10 s and the Worker refuses it for up to 60 s; nothing else is run from here for 70 s");
    }
    if c.plan {
        return Ok(());
    }
    println!("the site serves build {}", build(&site).await?);
    let sessions = cases::sessions(&all);
    write_down(&ledger, "abuse", &site, "planned", estimate, sessions.clone(), now() + 600)?;
    let run = new_run(&c);
    let http = client(&site);
    let window = now();
    let mut samples = vec![];
    let mut verdicts = vec![];
    for case in &all {
        let got = run_case(&run, &http, case).await;
        let answers: Vec<(u16, bool)> = got.iter().map(|s| (s.status, s.site_answered)).collect();
        let verdict = cases::verdict(&case.expect, &answers);
        let mut statuses = std::collections::BTreeMap::<String, usize>::new();
        for s in &got {
            *statuses.entry(format!("{}{}", s.status, if s.site_answered || s.status == 0 { "" } else { " (edge)" })).or_default() += 1;
        }
        let ms = stats::percentiles(&got.iter().map(|s| s.ttfb).collect::<Vec<_>>());
        println!("{:<20} {:<6} {statuses:?}  ttfb p50 {:.0} ms{}", case.name, if verdict.is_ok() { "held" } else { "FAILED" }, ms.p50 * 1000.0, verdict.as_ref().err().map(|e| format!(": {e}")).unwrap_or_default());
        verdicts.push(json!({"case": case.name, "why": case.why, "expect": case.expect, "held": verdict.is_ok(), "why_not": verdict.err(), "statuses": statuses, "ttfb": ms}));
        samples.extend(got);
    }
    let summary = stats::summarize(&samples, run.begun.elapsed().as_secs_f64());
    print!("{}", stats::table(&summary));
    write_down(&ledger, "abuse", &site, "done", summary.consumed, sessions.clone(), now() + 70)?;
    save(&report_path(&c, "abuse"), &json!({"scenario": "abuse", "site": site, "live": ledger.live, "window": [window, now() + 1], "estimate": estimate, "cases": verdicts, "summary": summary, "sessions": sessions, "samples": samples}))?;
    if ledger.live && !c.keep_telemetry {
        clean(&c.config, false)?;
    }
    if verdicts.iter().any(|v| v["held"] == false) {
        return Err("a case did not hold".into());
    }
    Ok(())
}

async fn run_case(run: &Arc<Run>, http: &Http, case: &Case) -> Vec<Sample> {
    let begun = Instant::now();
    let gate = Arc::new(Semaphore::new(case.concurrency.max(1)));
    let mut tasks = vec![];
    for r in case.requests.clone() {
        tokio::time::sleep_until((begun + Duration::from_secs_f64(r.at)).into()).await;
        let permit = gate.clone().acquire_owned().await.expect("never closed");
        let (run, http) = (run.clone(), http.clone());
        tasks.push(tokio::spawn(async move {
            let s = fetch(&http, &run, 0, &r).await;
            drop(permit);
            s
        }));
    }
    let mut out = vec![];
    for t in tasks {
        out.push(t.await.expect("a request's task panicked"));
    }
    out
}

/// Cloudflare's analytics for a window (GraphQL Analytics API): the
/// Workers' invocations and CPU time, and R2's operations by bucket.
/// The deploy token reads both (2026-12-05).
fn quota(a: QuotaArgs) -> Result<(), String> {
    let report = a.report.as_ref().map(|p| read_json(p)).transpose()?;
    let (since, until) = match (&report, a.since, a.until) {
        (_, Some(s), Some(u)) => (s, u),
        (Some(r), _, _) => (r["window"][0].as_u64().ok_or("the report has no window")?, r["window"][1].as_u64().ok_or("the report has no window")?),
        _ => return Err("--report, or --since and --until".into()),
    };
    let c = credentials(&a.config)?;
    let iso = |t: u64| {
        let s = t % 86_400;
        format!("{}T{:02}:{:02}:{:02}Z", budget::day(t), s / 3600, s / 60 % 60, s % 60)
    };
    let query = "query($a: String!, $s: Time!, $e: Time!) { viewer { accounts(filter: {accountTag: $a}) {
        workersInvocationsAdaptive(limit: 100, filter: {datetime_geq: $s, datetime_leq: $e}) {
          sum { requests errors subrequests } quantiles { cpuTimeP50 cpuTimeP99 } dimensions { scriptName status } }
        r2OperationsAdaptiveGroups(limit: 100, filter: {datetime_geq: $s, datetime_leq: $e}) {
          sum { requests } dimensions { actionType bucketName } } } } }";
    let answer = api(&c).call(
        "POST",
        "https://api.cloudflare.com/client/v4/graphql",
        Some(&json!({"query": query, "variables": {"a": c.account, "s": iso(since), "e": iso(until)}})),
        vec![],
        None,
    )?;
    if !answer["errors"].is_null() {
        return Err(format!("the analytics refused: {}", answer["errors"]));
    }
    let account = &answer["data"]["viewer"]["accounts"][0];
    println!("Cloudflare's analytics, {} to {} (they come a few minutes late):", iso(since), iso(until));
    for w in account["workersInvocationsAdaptive"].as_array().into_iter().flatten() {
        println!(
            "  Worker {} {}: {} requests, {} errors, {} subrequests, CPU p50 {} µs p99 {} µs",
            w["dimensions"]["scriptName"], w["dimensions"]["status"], w["sum"]["requests"], w["sum"]["errors"], w["sum"]["subrequests"], w["quantiles"]["cpuTimeP50"], w["quantiles"]["cpuTimeP99"]
        );
    }
    for r in account["r2OperationsAdaptiveGroups"].as_array().into_iter().flatten() {
        println!("  R2 {} {}: {}", r["dimensions"]["bucketName"], r["dimensions"]["actionType"], r["sum"]["requests"]);
    }
    if let (Some(path), Some(mut report)) = (a.report, report) {
        report["analytics"] = account.clone();
        save(&path, &report)?;
    }
    Ok(())
}

async fn main_async(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::Start(a) => players_run("start", a).await,
        Command::Fly(a) => players_run("fly", a).await,
        Command::Telemetry(a) => players_run("telemetry", a).await,
        Command::Abuse(a) => abuse(a).await,
        Command::Quota(a) => quota(a),
        Command::Clean(a) => clean(&a.config, a.dry_run).map(|_| ()),
    }
}

fn main() {
    let cli = Cli::parse();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime");
    if let Err(e) = runtime.block_on(main_async(cli)) {
        eprintln!("load: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stand_in_is_this_machine() {
        assert!(local("http://localhost:8765"));
        assert!(local("http://127.0.0.1:1"));
        assert!(local("http://[::1]:1"));
        assert!(!local("https://ezfs.fly"));
        assert!(!local("https://localhost.example"));
    }

    #[test]
    fn only_load_tests_sessions_are_ours() {
        assert!(ours("10adbeef00010002"));
        assert!(!ours("10adbeef0001000"));
        assert!(!ours("637f22c44e1aa04b"));
        assert!(!ours("10adbeef0001000z"));
    }
}
