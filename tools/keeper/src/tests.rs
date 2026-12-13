//! The keeper from end to end against fake workers: a fake NativeLink
//! on the loopback interface for each "rented" worker, and Bazel's calls
//! made by hand. What vast.ai and SSH would do is the fake backend's.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use clap::Parser;
use http_body_util::{BodyExt, Full};
use hyper::body::{Body, Frame};
use hyper::header::{CONTENT_TYPE, HeaderValue};
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::capabilities::frame;
use crate::pool::{Backend, BoxFuture, Disk, Journal, Kind, Lease, Probe, Settings};
use crate::track::tests::encode_operation;
use crate::track::{self, Outcome, Stage};
use crate::{Cli, Keeper, worker};

/// What a fake worker does with an `Execute`.
#[derive(Clone, Copy, Debug)]
enum Behaviour {
    /// Report the action as queued indefinitely.
    Stall,
    /// Queues it, runs it for this long, and says it exited 0.
    Work(Duration),
}

/// A response body fed from a channel.
struct Channel(mpsc::UnboundedReceiver<Frame<Bytes>>);

impl Body for Channel {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        self.0.poll_recv(cx).map(|frame| frame.map(Ok))
    }
}

struct FakeWorker {
    name: String,
    port: u16,
    tasks: Arc<Mutex<Vec<JoinHandle<()>>>>,
    running: Arc<AtomicUsize>,
    destroyed: Arc<AtomicUsize>,
    since: Instant,
    gone: bool,
    /// Its disk's free bytes, of 40 GB.
    free: u64,
}

async fn fake_worker(name: String, behaviour: Behaviour, destroyed: Arc<AtomicUsize>) -> FakeWorker {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let tasks: Arc<Mutex<Vec<JoinHandle<()>>>> = Default::default();
    let running = Arc::new(AtomicUsize::new(0));
    let accept = {
        let (tasks, running, name) = (tasks.clone(), running.clone(), name.clone());
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { continue };
                let (running, name) = (running.clone(), name.clone());
                let service = hyper::service::service_fn(move |request: Request<hyper::body::Incoming>| {
                    let (running, name) = (running.clone(), name.clone());
                    async move {
                        let (tx, rx) = mpsc::unbounded_channel();
                        let operation = |stage, done| Frame::data(Bytes::from(frame(&encode_operation(stage, "a1b2c3d4e5f6a7b8", done))));
                        let path = request.uri().path().to_string();
                        if path.ends_with("/Execute") {
                            let _ = tx.send(operation(2, None));
                            if let Behaviour::Work(delay) = behaviour {
                                // Count the action as running until the client receives the response. NativeLink includes response delivery in its count.
                                running.fetch_add(1, Ordering::SeqCst);
                                tokio::spawn(async move {
                                    let _ = tx.send(operation(3, None));
                                    tokio::time::sleep(delay).await;
                                    let _ = tx.send(operation(4, Some(Outcome::Exit(0))));
                                    let mut trailers = hyper::HeaderMap::new();
                                    trailers.insert("grpc-status", HeaderValue::from_static("0"));
                                    let _ = tx.send(Frame::trailers(trailers));
                                    tx.closed().await;
                                    running.fetch_sub(1, Ordering::SeqCst);
                                });
                            } else {
                                // Held open, saying nothing more.
                                std::mem::forget(tx);
                            }
                        }
                        let mut response = Response::new(Channel(rx));
                        response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("application/grpc"));
                        response.headers_mut().insert("x-fake-worker", HeaderValue::from_str(&name).expect("a name"));
                        Ok::<_, Infallible>(response)
                    }
                });
                tasks.lock().expect("not poisoned").push(tokio::spawn(async move {
                    let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                }));
            }
        })
    };
    tasks.lock().expect("not poisoned").push(accept);
    FakeWorker { name, port, tasks, running, destroyed, since: Instant::now(), gone: false, free: 20_000_000_000 }
}

impl Lease for FakeWorker {
    fn instance(&self) -> u64 {
        0
    }

    fn price(&self) -> f64 {
        0.1
    }

    fn describe(&self) -> String {
        self.name.clone()
    }

    fn since(&self) -> Instant {
        self.since
    }

    fn ports(&self) -> Vec<u16> {
        vec![self.port]
    }

    fn alive(&mut self) -> bool {
        !self.gone
    }

    fn disk(&self) -> BoxFuture<'_, std::io::Result<Option<Disk>>> {
        let free = self.free;
        Box::pin(async move { Ok(Some(Disk { free, total: 40_000_000_000 })) })
    }

    fn load(&self) -> BoxFuture<'static, std::io::Result<Option<crate::pool::Load>>> {
        Box::pin(async { Ok(crate::worker::load_said(LOAD_SAID)) })
    }

    fn probe(&self) -> BoxFuture<'_, std::io::Result<Probe>> {
        let running = self.running.load(Ordering::SeqCst);
        Box::pin(async move { Ok(Probe { running, nativelink: true, said: String::new() }) })
    }

    fn destroy<'a>(&'a mut self, _reject: Option<&'a str>) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            // The machine and every connection to it go. It is counted
            // first: a call in flight ends as its connection goes, and
            // its test then reads the count on another thread.
            self.gone = true;
            self.destroyed.fetch_add(1, Ordering::SeqCst);
            for task in self.tasks.lock().expect("not poisoned").drain(..) {
                task.abort();
            }
        })
    }
}

#[derive(Default)]
struct FakeBackend {
    /// What each worker rented, in turn, does; then `Work` of a moment.
    script: Mutex<VecDeque<Behaviour>>,
    rented: Mutex<Vec<String>>,
    destroyed: Arc<AtomicUsize>,
    /// How many of the workers rented next have a full disk.
    full: AtomicUsize,
}

impl Backend for FakeBackend {
    fn rent<'a>(&'a self, settings: &'a Settings) -> BoxFuture<'a, Result<Box<dyn Lease>, String>> {
        Box::pin(async move {
            let behaviour = self.script.lock().expect("not poisoned").pop_front().unwrap_or(Behaviour::Work(Duration::from_millis(50)));
            let name = {
                let mut rented = self.rented.lock().expect("not poisoned");
                let name = format!("{}-{}", settings.kind.name(), rented.len() + 1);
                rented.push(name.clone());
                name
            };
            let mut worker = fake_worker(name, behaviour, self.destroyed.clone()).await;
            if self.full.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() {
                worker.free = 500_000_000;
            }
            Ok(Box::new(worker) as Box<dyn Lease>)
        })
    }
}

struct Running {
    keeper: Arc<Keeper>,
    backend: Arc<FakeBackend>,
    port: u16,
    journal: std::path::PathBuf,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    done: JoinHandle<()>,
}

/// A keeper on a port of its own, with fake workers doing `script` and
/// patience of `floor` for a stall.
async fn keeper(script: Vec<Behaviour>, floor: Duration) -> Running {
    let state = std::env::temp_dir().join(format!("keeper-test-{}", rand_suffix()));
    std::fs::create_dir_all(&state).expect("a directory");
    let floor = format!("{}", floor.as_secs_f64() / 60.0);
    let state_text = state.to_str().expect("a path").to_string();
    let cli = Cli::parse_from([
        "keeper", "--state", &state_text, "--stall-floor-minutes", &floor, "--tick-seconds", "0.1", "--disk-check-seconds", "0.2", "--load-check-seconds", "0.5", "status",
    ]);
    let backend = Arc::new(FakeBackend { script: Mutex::new(script.into()), ..Default::default() });
    let journal = state.join("journal");
    let keeper = Keeper::new(cli.config, backend.clone(), backend.clone(), Arc::new(Journal::open(&journal)));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let done = tokio::spawn(crate::run(
        keeper.clone(),
        listener,
        async move {
            let _ = stopped.await;
        },
        std::future::pending(),
        Duration::from_secs(30),
    ));
    Running { keeper, backend, port, journal, stop: Some(stop), done }
}

fn rand_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst))
}

/// What came back from an `Execute`: the worker that answered, the
/// stages in order, and the gRPC status.
#[derive(Debug)]
struct Answer {
    worker: String,
    stages: Vec<Stage>,
    outcome: Option<Outcome>,
    status: String,
}

async fn execute(port: u16, pool: Option<&str>) -> Answer {
    let stream = TcpStream::connect(("127.0.0.1", port)).await.expect("the keeper");
    let (mut sender, connection) =
        hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(stream)).await.expect("HTTP/2");
    tokio::spawn(connection);
    let mut request = Request::post(format!("http://127.0.0.1:{port}/build.bazel.remote.execution.v2.Execution/Execute"))
        .header(CONTENT_TYPE, "application/grpc")
        .header("te", "trailers");
    if let Some(pool) = pool {
        request = request.header(crate::pool::HEADER, pool);
    }
    let request = request.body(Full::new(Bytes::from(frame(&[])))).expect("a request");
    let response = sender.send_request(request).await.expect("an answer");
    let worker = response.headers().get("x-fake-worker").map_or("", |v| v.to_str().unwrap_or("")).to_string();
    let in_headers = response.headers().get("grpc-status").map(|v| v.to_str().unwrap_or("").to_string());
    let collected = tokio::time::timeout(Duration::from_secs(20), response.into_body().collect())
        .await
        .expect("the call to end")
        .expect("a body");
    let status = in_headers
        .or_else(|| collected.trailers().and_then(|t| t.get("grpc-status")).map(|v| v.to_str().unwrap_or("").to_string()))
        .unwrap_or_default();
    let mut frames = track::Frames::default();
    let updates: Vec<track::Update> = frames.push(&collected.to_bytes()).iter().map(|m| track::operation(m)).collect();
    Answer {
        worker,
        stages: updates.iter().map(|u| u.stage).collect(),
        outcome: updates.into_iter().find_map(|u| u.outcome),
        status,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_that_runs_nothing_is_replaced_and_the_action_runs_on_the_next() {
    let running = keeper(vec![Behaviour::Stall, Behaviour::Work(Duration::from_millis(100))], Duration::from_secs(1)).await;
    let began = Instant::now();
    let first = execute(running.port, None).await;
    // The stalled worker took the action and never ran it; the keeper
    // gave it up, and the call ended in a way Bazel tries again.
    assert_eq!(first.worker, "shared-1");
    assert_eq!(first.stages, vec![Stage::Queued]);
    assert_eq!(first.status, "14", "{first:?}");
    assert!(began.elapsed() < Duration::from_secs(10), "replaced after {:?}", began.elapsed());
    assert_eq!(running.keeper.pool(Kind::Shared).stalls.load(Ordering::SeqCst), 1);
    assert_eq!(running.backend.destroyed.load(Ordering::SeqCst), 1);
    // Bazel's retry goes to a new worker, which runs it.
    let second = execute(running.port, None).await;
    assert_eq!(second.worker, "shared-2");
    assert_eq!(second.stages, vec![Stage::Queued, Stage::Executing, Stage::Completed]);
    assert_eq!(second.outcome, Some(Outcome::Exit(0)));
    assert_eq!(second.status, "0");
    let journal = std::fs::read_to_string(&running.journal).expect("the journal");
    for line in ["action shared queued", "action shared lost", "action shared started", "action shared finished a1b2c3d4e5f6 exit 0"] {
        assert!(journal.contains(line), "{line:?} not in\n{journal}");
    }
    let status = running.keeper.pool(Kind::Shared).status();
    assert!(status.contains("0 queued, 0 running") && status.contains("1 finished"), "{status}");
}

/// What load.sh said on a worker of 6 CPUs with three actions running.
const LOAD_SAID: &str = "100, 5982\n10, 6076\n8, 6128\n95, 6184\ncpu 176884067710 176898088366 1796691659944644035 1796691662377878185\n7.61\n";

#[test]
fn what_the_worker_says_of_its_machine_is_read() {
    let load = crate::worker::load_said(LOAD_SAID).expect("a load");
    assert!((load.busy - 5.76).abs() < 0.01, "{load:?}");
    assert_eq!((load.gpu, load.gpu_mib, load.host), (53.25, 6184.0, 7.61));
    assert_eq!(load.to_string(), "5.8 CPUs busy, GPU 53 % and 6184 MiB, host load 7.6");
    // A worker whose GPU does not answer says nothing the journal takes.
    assert_eq!(crate::worker::load_said("cpu 1 2 3 4\n0.5\n"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_action_is_not_a_stall() {
    let running = keeper(vec![Behaviour::Work(Duration::from_secs(3))], Duration::from_millis(500)).await;
    let answer = execute(running.port, None).await;
    assert_eq!(answer.outcome, Some(Outcome::Exit(0)));
    assert_eq!(running.keeper.pool(Kind::Shared).stalls.load(Ordering::SeqCst), 0);
    assert_eq!(*running.backend.rented.lock().unwrap(), ["shared-1"]);
    // What its machine did while it ran is in the journal, by itself
    // and on the action's last line.
    let journal = std::fs::read_to_string(&running.journal).expect("the journal");
    let load = "5.8 CPUs busy, GPU 53 % and 6184 MiB, host load 7.6";
    assert!(journal.contains(&format!("load shared {load}; 1 running, 0 queued")), "{journal}");
    assert!(journal.lines().any(|line| line.contains("action shared finished") && line.ends_with(&format!("; {load}"))), "{journal}");
}

#[tokio::test(flavor = "multi_thread")]
async fn timing_runs_go_to_a_worker_of_their_own() {
    let running = keeper(vec![], Duration::from_secs(60)).await;
    assert_eq!(execute(running.port, None).await.worker, "shared-1");
    assert_eq!(execute(running.port, Some("bench")).await.worker, "bench-2");
    assert_eq!(execute(running.port, None).await.worker, "shared-1");
    assert_eq!(execute(running.port, Some("nonesuch")).await.status, "3");
}

#[tokio::test(flavor = "multi_thread")]
async fn told_to_stop_the_keeper_finishes_what_it_has_and_takes_nothing_new() {
    let mut running = keeper(vec![Behaviour::Work(Duration::from_secs(2))], Duration::from_secs(60)).await;
    let port = running.port;
    let call = tokio::spawn(async move { execute(port, None).await });
    tokio::time::sleep(Duration::from_millis(500)).await;
    running.stop.take().expect("not yet").send(()).expect("running");
    tokio::time::sleep(Duration::from_millis(300)).await;
    // The port is free for the next keeper while this one finishes.
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err(), "still listening");
    assert_eq!(running.backend.destroyed.load(Ordering::SeqCst), 0, "gave the worker back under an action");
    let answer = call.await.expect("the call");
    assert_eq!(answer.outcome, Some(Outcome::Exit(0)), "{answer:?}");
    tokio::time::timeout(Duration::from_secs(10), running.done).await.expect("stopped").expect("cleanly");
    assert_eq!(running.backend.destroyed.load(Ordering::SeqCst), 1);
}

#[test]
fn a_pool_rents_only_its_driver_branch_unless_told_to_prefer_it() {
    use crate::vast::Offer;
    let offer = |id, driver: &str| Offer {
        id,
        machine: id,
        price: 0.1,
        reliability: 0.99,
        cpus: 8.0,
        ghz: 3.0,
        gpu_mib: 12288.0,
        gpu: String::new(),
        cpu: String::new(),
        driver: driver.into(),
        place: String::new(),
        ip: String::new(),
        rtt_ms: None,
    };
    let offers = || vec![offer(1, "595.84"), offer(2, "580.82.09"), offer(3, "5800.1"), offer(4, "580")];
    let ids = |offers: Vec<Offer>| offers.iter().map(|o| o.id).collect::<Vec<_>>();
    let cli = Cli::parse_from(["keeper", "status"]);
    // The default: the references' driver alone in the shared pool, any
    // driver in the bench pool.
    let settings = cli.config.settings(Kind::Shared);
    assert_eq!(settings.driver.as_deref(), Some(crate::DRIVER));
    assert!(settings.require_driver);
    assert_eq!(cli.config.settings(Kind::Bench).driver, None);
    assert!(!cli.config.settings(Kind::Bench).require_driver);
    let mut settings = Settings { driver: Some("580".into()), require_driver: true, ..settings };
    assert_eq!(ids(crate::worker::by_driver(offers(), &settings)), [2, 4]);
    settings.require_driver = false;
    assert_eq!(ids(crate::worker::by_driver(offers(), &settings)), [2, 4, 1, 3]);
    settings.driver = None;
    assert_eq!(ids(crate::worker::by_driver(offers(), &settings)), [1, 2, 3, 4]);
    let any = Cli::parse_from(["keeper", "--driver", "any", "status"]).config;
    assert_eq!(any.settings(Kind::Shared).driver, None);
    // Numbers, not text: Chrome's form of a version is of vast.ai's.
    assert!(crate::pool::of_branch("NVIDIA 615.71.9.0", "615.71.09"));
    assert!(!crate::pool::of_branch("NVIDIA 615.7.9.0", "615.71"));
    let bench = Cli::parse_from(["keeper", "--bench-driver", "595", "status"]).config;
    assert_eq!(bench.settings(Kind::Bench).driver.as_deref(), Some("595"));
    assert_eq!(bench.settings(Kind::Bench).max_inflight, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_whose_disk_is_full_is_replaced() {
    let running = keeper(vec![], Duration::from_secs(60)).await;
    running.backend.full.store(1, Ordering::SeqCst);
    // The keeper looks at a worker's disk as soon as it is up: the call
    // that rented it is answered by it, or is in flight when it is
    // given back and ends without an answer, for Bazel to send again.
    let first = execute(running.port, None).await.worker;
    assert!(first == "shared-1" || first.is_empty(), "{first}");
    let pool = running.keeper.pool(Kind::Shared);
    let began = Instant::now();
    while pool.full.load(Ordering::SeqCst) == 0 && began.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(pool.full.load(Ordering::SeqCst), 1, "replaced for its disk");
    assert_eq!(running.backend.destroyed.load(Ordering::SeqCst), 1);
    // The next call rents a worker with room, and status says how much.
    assert_eq!(execute(running.port, None).await.worker, "shared-2");
    tokio::time::sleep(Duration::from_millis(400)).await;
    let status = pool.status();
    assert!(status.contains("disk 20.0 GB free of 40.0 GB"), "{status}");
    assert_eq!(pool.full.load(Ordering::SeqCst), 1);
}

#[test]
fn the_store_and_its_twin_fit_the_disk_rented() {
    use crate::worker::{DISK_RESERVED_GB, store_bytes};
    // The default disk: a store of 14 GB, cas.exec as much, and 12 GB
    // for the rest.
    let default = Cli::parse_from(["keeper", "status"]).config.disk_gb;
    assert_eq!(store_bytes(default), Ok(14_000_000_000));
    for disk_gb in 22..400 {
        let store = store_bytes(disk_gb).expect("a disk of 22 GB or more holds a store");
        assert!(2 * store + u64::from(DISK_RESERVED_GB) * 1_000_000_000 <= u64::from(disk_gb) * 1_000_000_000, "{disk_gb} GB");
    }
    // And the configuration the worker is given says so, for each pool.
    let config = Cli::parse_from(["keeper", "status"]).config;
    for kind in Kind::ALL {
        let setup = crate::worker::setup(&config.settings(kind), default).expect("a setup");
        assert!(setup.contains("eviction_policy: { max_bytes: 14000000000 }"), "{kind:?}");
        assert!(!setup.contains("@STORE_BYTES@"));
    }
    let refused = store_bytes(20).unwrap_err();
    assert!(refused.contains("at least 22 GB"), "{refused}");
}

/// An instance labelled as keepers labelled theirs before the rename to
/// ezfs is still a keeper's: one left running by a keeper of an older
/// generation is cleaned up, not left billing.
#[test]
fn former_labels_are_ours() {
    let config = Cli::parse_from(["keeper", "status"]).config;
    assert_eq!(config.label, "ezfs-gpu-worker");
    assert_eq!(worker::owner(&config, "ezfs-gpu-worker:shared:12"), Some(Some(12)));
    assert_eq!(worker::owner(&config, "flightsim-gpu-worker:bench:34"), Some(Some(34)));
    assert_eq!(worker::owner(&config, "flightsim-gpu-worker"), Some(None));
    assert_eq!(worker::owner(&config, "someone-else:shared:12"), None);
    assert_eq!(worker::owner(&config, "flightsim-gpu-workers:shared:12"), None);
}

/// An offer is ranked by the actions its machine runs at once: what
/// setup.sh said at a rental of that machine, else what its CPUs and its
/// GPU's memory allow.
#[test]
fn a_machine_rented_before_counts_the_slots_it_gave() {
    use crate::vast::Offer;
    let offer = |machine, cpus: f64| Offer {
        id: machine,
        machine,
        price: 0.1,
        reliability: 0.99,
        cpus,
        ghz: 3.0,
        gpu_mib: 12288.0,
        gpu: String::new(),
        cpu: String::new(),
        driver: String::new(),
        place: String::new(),
        ip: String::new(),
        rtt_ms: None,
    };
    let known = std::collections::BTreeMap::from([(7, (3, None)), (8, (9, Some(crate::worker::Page { cold_ms: 20000.0, warm_ms: 13500.0 }))), (9, (3, Some(crate::worker::Page { cold_ms: 4000.0, warm_ms: 3000.0 })))]);
    // An action for every three CPUs; the threads of few CPUs allow
    // fewer, and 12 GiB no more than six.
    assert_eq!(crate::worker::slots(&offer(1, 16.0), &known), 5.0);
    assert_eq!(crate::worker::slots(&offer(2, 6.0), &known), 2.0);
    assert_eq!(crate::worker::slots(&offer(4, 8.0), &known), 2.0);
    assert_eq!(crate::worker::slots(&offer(6, 30.0), &known), 6.0);
    assert_eq!(crate::worker::slots(&offer(3, 1.0), &known), 0.0);
    // A slower clock does less work with them, and no clock counts as
    // the reference's.
    assert_eq!(crate::worker::work(&offer(1, 16.0), &known), 5.0);
    assert_eq!(crate::worker::work(&Offer { ghz: 1.5, ..offer(1, 16.0) }, &known), 2.5);
    assert_eq!(crate::worker::work(&Offer { ghz: 0.0, ..offer(1, 16.0) }, &known), 5.0);
    // The most work first, the cheaper of two that do the same.
    let order: Vec<u64> = crate::worker::measure(vec![offer(2, 6.0), Offer { price: 0.12, ..offer(1, 16.0) }, offer(5, 16.0)], 80.0, &known).iter().map(|o| o.machine).collect();
    assert_eq!(order, [5, 1, 2]);
    // Sixteen CPUs, and its thread limit let three actions run.
    assert_eq!(crate::worker::slots(&offer(7, 16.0), &known), 3.0);
    let said = "installed\nNativeLink, 8 actions at a time, on 12 CPUs (24 cores), 11904 MiB of a GPU of 12288 MiB for them, with 4096 threads allowed, 60 an action and 40 besides\n";
    assert_eq!(crate::worker::slots_said(said), Some(8));
    assert_eq!(crate::worker::slots_said("nothing of the kind"), None);
    // A machine measured counts by what the kit's page took on it: nine
    // actions at a third of the reference's speed are three.
    assert_eq!(crate::worker::work(&offer(8, 18.0), &known), 9.0 * crate::worker::REFERENCE_PAGE_MS / 13500.0);
    assert_eq!(crate::worker::work(&offer(9, 6.0), &known), 3.0 * crate::worker::REFERENCE_PAGE_MS / 3000.0);
    let said = "run 1: settled in 6599 ms, renderer in 2966 ms\nrun 2: settled in 4646 ms, renderer in 1112 ms\npage: cold 6599 ms, warm 4529 ms, on nvidia ampere 0x2484 NVIDIA GeForce RTX 3070\n";
    let page = crate::worker::Page { cold_ms: 6599.0, warm_ms: 4529.0 };
    assert_eq!(crate::worker::page_said(said), Some((page, "nvidia ampere 0x2484 NVIDIA GeForce RTX 3070".to_string())));
    assert_eq!(crate::worker::page_said("run 1: no settled picture in 60000 ms"), None);
    // A CPU is slow if every machine of it timed in the last week was.
    let hosts = "1 1000 4 7400 9900 Xeon® E5-2673 v3\n2 1000 4 7500 9900 Xeon® E5-2673 v3\n3 1000 4 4500 6500 AMD Ryzen 5 3600 6-Core Processor\n4 1000 4 6000 6500 AMD Ryzen 5 3600 6-Core Processor\n5 1000 4 7000 9000\n";
    assert_eq!(crate::worker::slow_cpus_of(hosts, 5500.0, 2000).into_iter().collect::<Vec<_>>(), ["Xeon® E5-2673 v3"]);
    assert!(crate::worker::slow_cpus_of(hosts, 5500.0, 1000 + 8 * 86400).is_empty());
}

/// The shared pool rents the driver that drew the gallery's references:
/// a picture of another driver fails gallery/compare_test.rs. After the
/// references are accepted on another driver, set `DRIVER` to it and
/// raise `GENERATION`.
#[test]
fn the_shared_pool_rents_the_references_driver() {
    let records = std::env::var("REFERENCE_RECORDS").expect("set by the build");
    let records: Vec<&str> = records.split_whitespace().collect();
    assert!(records.len() > 100, "{} records", records.len());
    for path in records {
        let record: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).expect("a record")).expect("JSON");
        let driver = record["drawn_on"]["driver"].as_str().unwrap_or_else(|| panic!("{path} says no driver"));
        assert!(
            crate::pool::of_branch(driver, crate::DRIVER),
            "{path} was drawn with driver {driver}, and the keeper rents {}: set DRIVER in tools/keeper/src/main.rs to the references' driver and raise GENERATION",
            crate::DRIVER
        );
    }
}
