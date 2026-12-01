//! The `mac` pool: the user's own MacBook as a GPU worker (README, "The
//! Mac worker").
//!
//! A vast.ai worker runs NativeLink whole, store, scheduler and worker,
//! and the keeper reaches in to it through SSH. The Mac cannot be reached
//! from here (its SSH server is off, and it is a laptop that sleeps and
//! goes away), so this pool is the other way round. The keeper runs
//! NativeLink's store and scheduler here, on the loopback interface
//! (`nativelink_mac.json5`), and the Mac runs only NativeLink's worker
//! (`tools/mac_worker/`), which reaches them through an SSH connection
//! of its own to this machine, `ssh -L`, over Tailscale. Nothing listens
//! on any interface but the loopback, on either machine.
//!
//! The Mac's worker reaches the scheduler through the keeper, a relay on
//! `--mac-worker-port`, so that the keeper sees it connect and send its
//! keepalives: the worker is there while its `ConnectWorker` stream is
//! open and has said something within `PRESENT`. A call for the pool
//! when it is not there fails at once, saying so and how to start it;
//! when it goes away during an action, the action's call ends. Nothing
//! waits for the Mac and nothing falls back to another pool.

use std::convert::Infallible;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty};
use hyper::body::{Body, Frame, Incoming};
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::net::{TcpListener, TcpStream};

use crate::Config;
use crate::pool::{Backend, BoxFuture, Lease, Probe, Settings};

/// How recently the Mac's worker must have said something on its stream
/// to count as there. NativeLink's worker sends a keepalive every half of
/// the scheduler's `worker_timeout_s` (`nativelink_mac.json5`), 5 s.
pub const PRESENT: Duration = Duration::from_secs(12);

/// How long a call waits for the worker to connect when there is none,
/// in a keeper's first `GRACE_AFTER_START`: the Mac's worker connects
/// again within a few seconds of a keeper's start (`tools/mac_worker/`).
/// Later, a call fails at once.
const GRACE: Duration = Duration::from_secs(8);
const GRACE_AFTER_START: Duration = Duration::from_secs(30);

/// How long after the Mac's worker was last heard from a call still waits
/// for it to come back, rather than fail at once: a worker heard from so
/// lately has lost its network for a moment, and comes back by itself (its
/// supervisor starts ssh and NativeLink again every 20 s or so). On
/// 2026-12-01 at 07:17Z the Mac's Wi-Fi dropped its association for 53 s
/// and the worker was back 88 s after it was last heard from; a timing
/// asked for in between failed. A Mac asleep or switched off for longer
/// than this fails a call at once, as before.
const RECENT: Duration = Duration::from_secs(180);

/// How long a call waits for the keeper before this one to let go of the
/// Mac: as long as a Mac action may run (gallery/scoreboard_mac_test.rs,
/// ACTION_LIMIT, 540 s), and a minute more.
const HANDOVER: Duration = Duration::from_secs(600);

const CONNECT_WORKER: &str = "/com.github.trace_machina.nativelink.remote_execution.WorkerApi/ConnectWorker";

/// The Linux NativeLink that runs the pool's store and scheduler here:
/// the same pinned release as the vast.ai workers' (`worker.rs`).
pub const NATIVELINK_URL: &str = crate::worker::NATIVELINK_URL;
pub const NATIVELINK_SHA256: &str = crate::worker::NATIVELINK_SHA256;

/// What the keeper knows of the Mac's worker.
#[derive(Default)]
pub struct Presence {
    /// Open `ConnectWorker` streams.
    streams: AtomicUsize,
    /// When the worker last said something on one.
    heard: Mutex<Option<Instant>>,
    /// Whether the store and scheduler are up here.
    pub serving: AtomicBool,
}

impl Presence {
    pub fn connected(&self) -> bool {
        self.streams.load(Ordering::SeqCst) > 0 && self.heard.lock().expect("not poisoned").is_some_and(|at| at.elapsed() < PRESENT)
    }

    /// Whether the worker was heard from within `within`.
    fn heard_within(&self, within: Duration) -> bool {
        self.heard.lock().expect("not poisoned").is_some_and(|at| at.elapsed() < within)
    }

    fn heard(&self) {
        *self.heard.lock().expect("not poisoned") = Some(Instant::now());
    }

    /// When the worker was last heard from, for the messages.
    pub fn last(&self) -> String {
        match *self.heard.lock().expect("not poisoned") {
            Some(at) => format!("last heard from {:.0} s ago", at.elapsed().as_secs_f64()),
            None => "not heard from since the keeper started".into(),
        }
    }
}

/// The message of a call for the pool when the Mac's worker is not there.
pub fn not_connected(presence: &Presence) -> String {
    format!(
        "flightsim keeper: the Mac's worker is not connected ({}). It connects by itself while the Mac is awake, \
         on the network and switched on. On the Mac: `flightsim-mac-worker on`, or \
         `launchctl kickstart -k gui/$(id -u)/org.nix-community.home.flightsim-mac-worker`, starts it, and \
         `flightsim-mac-worker status` says what it is doing (README, \"The Mac worker\"). Nothing that asks for the mac pool runs anywhere else.",
        presence.last()
    )
}

/// The pool's store, scheduler and relay, which the keeper runs while it
/// serves.
pub struct MacBackend {
    config: Config,
    pub presence: Arc<Presence>,
    /// The tasks that run them: aborted, with NativeLink killed, on
    /// release.
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    released: AtomicBool,
    started: Instant,
    /// Set while a keeper before this one holds the Mac's ports, finishing
    /// its Mac action: the Mac comes to this keeper when it is done.
    handing_over: AtomicBool,
}

impl MacBackend {
    pub fn new(config: Config) -> Arc<MacBackend> {
        Arc::new(MacBackend {
            config,
            presence: Arc::new(Presence::default()),
            tasks: Mutex::new(Vec::new()),
            released: AtomicBool::new(false),
            started: Instant::now(),
            handing_over: AtomicBool::new(false),
        })
    }

    fn dir(&self) -> PathBuf {
        self.config.state_dir().join("mac")
    }

    /// Starts the store and scheduler and the relay to them: at once if
    /// the ports are free, and otherwise as soon as they are (a keeper
    /// being replaced holds them until its Mac actions are done).
    pub fn start(self: &Arc<MacBackend>) {
        let me = self.clone();
        let task = tokio::spawn(async move {
            if let Err(e) = me.run().await {
                crate::log(&format!("mac: cannot serve the Mac's worker: {e}"));
            }
        });
        self.tasks.lock().expect("not poisoned").push(task);
    }

    async fn run(self: Arc<MacBackend>) -> io::Result<()> {
        let dir = self.dir();
        std::fs::create_dir_all(&dir)?;
        let binary = tokio::task::spawn_blocking(fetch_nativelink).await.map_err(io::Error::other)??;
        let config_path = dir.join("nativelink.json5");
        std::fs::write(&config_path, nativelink_config(&self.config, &dir))?;
        let mut said = false;
        let relay = loop {
            match TcpListener::bind(("127.0.0.1", self.config.mac_worker_port)).await {
                Ok(listener) => break listener,
                Err(e) => {
                    self.handing_over.store(true, Ordering::SeqCst);
                    if !said {
                        crate::log(&format!(
                            "mac: 127.0.0.1:{} is taken ({e}), by a keeper finishing its Mac actions: waiting for it",
                            self.config.mac_worker_port
                        ));
                        said = true;
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        };
        self.handing_over.store(false, Ordering::SeqCst);
        let relaying = tokio::spawn(relay_worker(relay, self.config.mac_scheduler_port, self.presence.clone()));
        self.tasks.lock().expect("not poisoned").push(relaying);
        loop {
            let log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("nativelink.log"))?;
            let mut child = tokio::process::Command::new(&binary)
                .arg(&config_path)
                .stdin(Stdio::null())
                .stdout(log.try_clone()?)
                .stderr(log)
                .kill_on_drop(true)
                .spawn()?;
            crate::log(&format!(
                "mac: NativeLink's store and scheduler for the Mac on 127.0.0.1:{} (Bazel) and :{} (its worker, through the keeper on :{}), pid {}",
                self.config.mac_cas_port,
                self.config.mac_scheduler_port,
                self.config.mac_worker_port,
                child.id().unwrap_or(0)
            ));
            self.presence.serving.store(true, Ordering::SeqCst);
            let status = child.wait().await;
            self.presence.serving.store(false, Ordering::SeqCst);
            crate::log(&format!(
                "mac: NativeLink ended ({status:?}); its log is {}; starting it again in 5 s",
                dir.join("nativelink.log").display()
            ));
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}

impl Backend for MacBackend {
    fn rent<'a>(&'a self, _settings: &'a Settings) -> BoxFuture<'a, Result<Box<dyn Lease>, String>> {
        Box::pin(async move {
            let began = Instant::now();
            let grace = if self.started.elapsed() < GRACE_AFTER_START { GRACE } else { Duration::ZERO };
            while !(self.presence.connected() && self.presence.serving.load(Ordering::SeqCst)) {
                // A keeper before this one finishing its Mac action holds
                // the Mac's ports: the call waits for the Mac to come
                // here, as long as an action may run, rather than fail
                // and blame the Mac (2026-11-30: three minutes of calls
                // failed so at the switch to generation 8).
                let handing_over = self.handing_over.load(Ordering::SeqCst);
                if handing_over && began.elapsed() >= HANDOVER {
                    return Err(format!(
                        "flightsim keeper: the keeper before this one still holds the Mac after {} s, finishing its Mac action \
                         (its port 127.0.0.1:{} is taken): the Mac comes to this keeper when it is done; ask again then",
                        HANDOVER.as_secs(),
                        self.config.mac_worker_port
                    ));
                }
                // Gone a moment ago, the worker is waited for until `RECENT`
                // after it was last heard from.
                let lately = self.presence.heard_within(RECENT);
                if !handing_over && !lately && (began.elapsed() >= grace || self.released.load(Ordering::SeqCst)) {
                    return Err(not_connected(&self.presence));
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            Ok(Box::new(MacLease { presence: self.presence.clone(), port: self.config.mac_cas_port, since: Instant::now() })
                as Box<dyn Lease>)
        })
    }

    fn idle(&self) -> Option<String> {
        Some(if self.handing_over.load(Ordering::SeqCst) {
            "waiting for the keeper before this one to finish its Mac action and let go of the Mac".into()
        } else if self.presence.connected() {
            format!("the Mac's worker is connected ({}), waiting for a call", self.presence.last())
        } else {
            format!("the Mac's worker is not connected ({})", self.presence.last())
        })
    }

    fn release(&self) {
        self.released.store(true, Ordering::SeqCst);
        // Aborting the task drops NativeLink's child, which kills it.
        for task in self.tasks.lock().expect("not poisoned").drain(..) {
            task.abort();
        }
        self.presence.serving.store(false, Ordering::SeqCst);
    }
}

/// The Mac, for as long as its worker is connected.
struct MacLease {
    presence: Arc<Presence>,
    port: u16,
    since: Instant,
}

impl Lease for MacLease {
    fn instance(&self) -> u64 {
        0
    }

    fn price(&self) -> f64 {
        0.0
    }

    fn describe(&self) -> String {
        format!("the Mac's worker, {}", self.presence.last())
    }

    fn since(&self) -> Instant {
        self.since
    }

    fn ports(&self) -> Vec<u16> {
        vec![self.port]
    }

    fn alive(&mut self) -> bool {
        self.presence.connected() && self.presence.serving.load(Ordering::SeqCst)
    }

    fn goes_away(&self) -> bool {
        true
    }

    fn probe(&self) -> BoxFuture<'_, io::Result<Probe>> {
        // The keeper cannot ask the Mac what it runs: it runs one action
        // at a time, and is taken to be running it while it is connected.
        Box::pin(async move {
            let connected = self.presence.connected();
            Ok(Probe { running: usize::from(connected), nativelink: connected, said: self.presence.last() })
        })
    }

    fn destroy<'a>(&'a mut self, _reject: Option<&'a str>) -> BoxFuture<'a, ()> {
        // Nothing to give back: the Mac is the user's.
        Box::pin(async {})
    }
}

/// The NativeLink binary for this machine, fetched once into the
/// keeper's cache and checked against its pin.
fn fetch_nativelink() -> io::Result<PathBuf> {
    let cache = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache/flightsim/keeper");
    let binary = cache.join(format!("nativelink-{}", &NATIVELINK_SHA256[..16]));
    if binary.exists() {
        return Ok(binary);
    }
    std::fs::create_dir_all(&cache)?;
    let scratch = tempdir(&cache)?;
    let archive = scratch.join("nativelink.tar.gz");
    let run = |command: &mut std::process::Command| -> io::Result<()> {
        let output = command.output()?;
        if output.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("{command:?}: {}", String::from_utf8_lossy(&output.stderr).trim())))
        }
    };
    run(std::process::Command::new("curl").args(["-fsSL", "--retry", "3", "-o"]).arg(&archive).arg(NATIVELINK_URL))?;
    let sum = std::process::Command::new("sha256sum").arg(&archive).output()?;
    let sum = String::from_utf8_lossy(&sum.stdout);
    if sum.split_whitespace().next() != Some(NATIVELINK_SHA256) {
        let _ = std::fs::remove_dir_all(&scratch);
        return Err(io::Error::other(format!("NativeLink from {NATIVELINK_URL} does not match its checksum: {sum}")));
    }
    run(std::process::Command::new("tar").arg("-xzf").arg(&archive).arg("-C").arg(&scratch).arg("nativelink"))?;
    std::fs::rename(scratch.join("nativelink"), &binary)?;
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(binary)
}

fn tempdir(parent: &Path) -> io::Result<PathBuf> {
    let dir = parent.join(format!(".fetch-{}-{}", std::process::id(), crate::pool::unix()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// `nativelink_mac.json5` with its ports and paths.
pub fn nativelink_config(config: &Config, dir: &Path) -> String {
    include_str!("nativelink_mac.json5")
        .replace("@DIR@", &dir.display().to_string())
        .replace("@CAS_PORT@", &config.mac_cas_port.to_string())
        .replace("@SCHEDULER_PORT@", &config.mac_scheduler_port.to_string())
}

/// A request body that marks the Mac's worker as heard from with every
/// frame and, for its `ConnectWorker` stream, as gone when it ends.
struct Heard {
    inner: Incoming,
    presence: Arc<Presence>,
    connect: bool,
}

impl Body for Heard {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, hyper::Error>>> {
        let polled = Pin::new(&mut self.inner).poll_frame(cx);
        if let Poll::Ready(Some(Ok(_))) = &polled {
            self.presence.heard();
        }
        polled
    }
}

impl Drop for Heard {
    fn drop(&mut self) {
        if self.connect {
            let left = self.presence.streams.fetch_sub(1, Ordering::SeqCst) - 1;
            // A stream from before the worker connected again ends late,
            // when its connection is torn down: it is not a second drop
            // (2026-12-01, 07:18:39Z, 13 s after the worker was back).
            if left > 0 {
                crate::log(&format!("mac: an earlier stream of the Mac's worker ended; {left} still open, {}", self.presence.last()));
            } else {
                crate::log(&format!("mac: the Mac's worker's stream ended; {}", self.presence.last()));
            }
        }
    }
}

type Relayed = BoxBody<Bytes, hyper::Error>;

/// Relays the Mac's worker's calls to the scheduler, each connection to a
/// connection of its own, and follows its `ConnectWorker` stream.
async fn relay_worker(listener: TcpListener, scheduler: u16, presence: Arc<Presence>) {
    loop {
        let Ok((stream, _)) = listener.accept().await else { continue };
        let _ = stream.set_nodelay(true);
        let presence = presence.clone();
        tokio::spawn(async move {
            let Ok(upstream) = TcpStream::connect(("127.0.0.1", scheduler)).await else {
                crate::log("mac: the Mac's worker called, and the scheduler does not answer");
                return;
            };
            let _ = upstream.set_nodelay(true);
            let Ok((sender, connection)) =
                hyper::client::conn::http2::handshake::<_, _, Heard>(TokioExecutor::new(), TokioIo::new(upstream)).await
            else {
                return;
            };
            let driving = tokio::spawn(connection);
            let service = hyper::service::service_fn(move |request: Request<Incoming>| {
                let (mut sender, presence) = (sender.clone(), presence.clone());
                async move {
                    let connect = request.uri().path() == CONNECT_WORKER;
                    let (mut parts, body) = request.into_parts();
                    if connect {
                        presence.streams.fetch_add(1, Ordering::SeqCst);
                        presence.heard();
                        crate::log("mac: the Mac's worker connected");
                    }
                    let path = parts.uri.path_and_query().map_or("/", |path| path.as_str()).to_string();
                    parts.uri = format!("http://127.0.0.1:{scheduler}{path}").parse().expect("a URI");
                    let body = Heard { inner: body, presence: presence.clone(), connect };
                    let answer = async {
                        sender.ready().await?;
                        sender.send_request(Request::from_parts(parts, body)).await
                    }
                    .await;
                    match answer {
                        Ok(response) => Ok::<Response<Relayed>, Infallible>(response.map(BodyExt::boxed)),
                        Err(e) => {
                            crate::log(&format!("mac: relaying the Mac's worker's call {path}: {e}"));
                            let mut response = Response::new(Empty::new().map_err(|never| match never {}).boxed());
                            let headers = response.headers_mut();
                            headers.insert(hyper::header::CONTENT_TYPE, hyper::header::HeaderValue::from_static("application/grpc"));
                            headers.insert("grpc-status", hyper::header::HeaderValue::from(crate::proxy::UNAVAILABLE));
                            Ok(response)
                        }
                    }
                }
            });
            let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                .serve_connection(TokioIo::new(stream), service)
                .await;
            driving.abort();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use tokio::sync::mpsc;

    /// A request body fed from a channel: the Mac's worker's stream.
    struct Channel(mpsc::UnboundedReceiver<Frame<Bytes>>);

    impl Body for Channel {
        type Data = Bytes;
        type Error = Infallible;

        fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
            self.0.poll_recv(cx).map(|frame| frame.map(Ok))
        }
    }

    /// A scheduler that answers every call with an empty gRPC response.
    async fn scheduler() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let port = listener.local_addr().expect("an address").port();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { continue };
                tokio::spawn(async move {
                    let service = hyper::service::service_fn(|request: Request<Incoming>| async move {
                        // Read the worker's stream to its end, as the
                        // scheduler does.
                        let _ = request.into_body().collect().await;
                        Ok::<_, Infallible>(Response::new(Empty::<Bytes>::new()))
                    });
                    let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        port
    }

    async fn until(what: impl Fn() -> bool) -> bool {
        for _ in 0..100 {
            if what() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        false
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_mac_is_there_while_its_worker_is_connected() {
        let scheduler = scheduler().await;
        let relay = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let relay_port = relay.local_addr().expect("an address").port();
        let presence = Arc::new(Presence::default());
        tokio::spawn(relay_worker(relay, scheduler, presence.clone()));
        assert!(!presence.connected());

        let stream = TcpStream::connect(("127.0.0.1", relay_port)).await.expect("the relay");
        let (mut sender, connection) =
            hyper::client::conn::http2::handshake::<_, _, Channel>(TokioExecutor::new(), TokioIo::new(stream)).await.expect("HTTP/2");
        tokio::spawn(connection);
        let (tx, rx) = mpsc::unbounded_channel();
        let request = Request::post(format!("http://127.0.0.1:{relay_port}{CONNECT_WORKER}")).body(Channel(rx)).expect("a request");
        let call = tokio::spawn(async move { sender.send_request(request).await });
        tx.send(Frame::data(Bytes::from_static(b"keepalive"))).expect("sent");
        assert!(until(|| presence.connected()).await, "connected once its stream speaks");
        // The worker goes: its stream ends.
        drop(tx);
        assert!(until(|| !presence.connected()).await, "gone once its stream has ended");
        let _ = call.await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_call_for_the_mac_fails_at_once_when_it_is_not_there() {
        let config = crate::Cli::parse_from(["keeper", "status"]).config;
        let settings = config.settings(crate::pool::Kind::Mac);
        let backend = MacBackend {
            config,
            presence: Arc::new(Presence::default()),
            tasks: Mutex::new(Vec::new()),
            released: AtomicBool::new(false),
            // Long started: no grace.
            started: Instant::now() - GRACE_AFTER_START,
            handing_over: AtomicBool::new(false),
        };
        assert_eq!(backend.idle().as_deref(), Some("the Mac's worker is not connected (not heard from since the keeper started)"));
        backend.handing_over.store(true, Ordering::SeqCst);
        assert!(backend.idle().expect("said").contains("keeper before this one"));
        backend.handing_over.store(false, Ordering::SeqCst);
        let began = Instant::now();
        let Err(why) = backend.rent(&settings).await else { panic!("the Mac is not there") };
        assert!(began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
        assert!(why.contains("the Mac's worker is not connected"), "{why}");
        assert!(why.contains("flightsim-mac-worker on"), "{why}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_call_waits_for_a_worker_gone_a_moment_ago() {
        let config = crate::Cli::parse_from(["keeper", "status"]).config;
        let settings = config.settings(crate::pool::Kind::Mac);
        let backend = MacBackend {
            config,
            presence: Arc::new(Presence::default()),
            tasks: Mutex::new(Vec::new()),
            released: AtomicBool::new(false),
            started: Instant::now() - GRACE_AFTER_START,
            handing_over: AtomicBool::new(false),
        };
        // Last heard from a second short of `RECENT` ago: the call waits
        // that second for it, then fails as it would have at once.
        *backend.presence.heard.lock().unwrap() = Some(Instant::now() - RECENT + Duration::from_secs(1));
        let began = Instant::now();
        let Err(why) = backend.rent(&settings).await else { panic!("the Mac did not come back") };
        assert!((Duration::from_millis(800)..Duration::from_secs(3)).contains(&began.elapsed()), "{:?}", began.elapsed());
        assert!(why.contains("the Mac's worker is not connected"), "{why}");
        // Back within it: the call goes to it.
        *backend.presence.heard.lock().unwrap() = Some(Instant::now() - Duration::from_secs(60));
        let presence = backend.presence.clone();
        let back = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            presence.streams.fetch_add(1, Ordering::SeqCst);
            presence.heard();
            presence.serving.store(true, Ordering::SeqCst);
        });
        assert!(backend.rent(&settings).await.is_ok(), "the worker came back");
        back.await.unwrap();
    }

    #[test]
    fn the_scheduler_listens_on_the_loopback_interface_alone() {
        let config = crate::Cli::parse_from(["keeper", "status"]).config;
        let text = nativelink_config(&config, Path::new("/state/mac"));
        let addresses: Vec<&str> = text.lines().filter(|line| line.contains("socket_address")).collect();
        assert_eq!(addresses.len(), 2, "{text}");
        assert!(addresses.iter().all(|line| line.contains("\"127.0.0.1:")), "{addresses:?}");
        for placeholder in ["@DIR@", "@CAS_PORT@", "@SCHEDULER_PORT@"] {
            assert!(!text.contains(placeholder), "{placeholder} filled in: {text}");
        }
    }

    #[test]
    fn the_mac_worker_is_the_same_nativelink() {
        let pins: serde_json::Value =
            serde_json::from_str(include_str!("../../../third_party/nativelink/nativelink.json")).expect("JSON");
        let version = pins["version"].as_str().expect("a version");
        assert!(NATIVELINK_URL.contains(&format!("/v{version}/")), "{NATIVELINK_URL} is not of {version}");
    }
}
