//! The keeper's pools, each one rented worker at most:
//!
//! - `shared`, which runs the gallery's scenes and the browser tests of
//!   every checkout, several at a time;
//! - `bench`, which runs timing runs, one at a time and nothing else, so
//!   that what they time is the GPU alone. A build asks for it with
//!   `--config=bench` (`.bazelrc`), which sends every remote call with
//!   the header `x-ezfs-pool: bench`.
//! - `mac`, the user's MacBook (`mac.rs`), with `--config=mac`: not
//!   rented but there while its worker is connected, one action at a
//!   time.
//!
//! Each of the first two is rented when the first call for it comes and
//! destroyed after its idle minutes. The keeper follows every action from the stream of
//! `Operation`s NativeLink sends back (`track.rs`): queued, running,
//! finished, with its result, its wait and its run, in the journal and in
//! `status`. From the same record it sees a worker that has stopped
//! working, actions waiting and none running or finishing for longer than
//! the actions it has seen take, and replaces it.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use hyper::body::{Body, Frame, Incoming};
use hyper::header::HeaderValue;

use crate::proxy::Connections;
use crate::track::{self, Frames, Metadata, Stage};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The header that names the pool a call is for. Without it, `shared`.
pub const HEADER: &str = "x-ezfs-pool";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, clap::ValueEnum)]
pub enum Kind {
    Shared,
    Bench,
    Mac,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Shared, Kind::Bench, Kind::Mac];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Shared => "shared",
            Kind::Bench => "bench",
            Kind::Mac => "mac",
        }
    }

    pub fn named(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// What a pool rents and how it runs it.
#[derive(Clone, Debug)]
pub struct Settings {
    pub kind: Kind,
    pub gpu: String,
    /// A driver branch to prefer, or with `require_driver` to insist on:
    /// "580" takes 580.82.09 and 580.65.06.
    pub driver: Option<String>,
    pub require_driver: bool,
    /// The most actions at a time; 0 for as many as the host has room for.
    pub max_inflight: u32,
    /// The fewest actions at a time a host must have room for.
    pub min_inflight: u32,
    /// How long NativeLink lets one action run before it kills it.
    pub max_action: Duration,
    pub idle: Duration,
    /// Stall detection: the least time without progress that counts as a
    /// stall, and how many times the longest run seen.
    pub stall_floor: Duration,
    pub stall_factor: f64,
    /// The span over which `status` gives medians, and stall detection
    /// looks at run times.
    pub window: Duration,
    /// How often the pool looks at its worker.
    pub tick: Duration,
    /// Free disk under which a worker is replaced, bytes; and how often
    /// the pool asks.
    pub disk_floor: u64,
    pub disk_every: Duration,
    /// How often the pool asks a worker with actions running what its
    /// machine does.
    pub load_every: Duration,
}

/// A driver version is of a branch if the branch's numbers begin its
/// numbers: "580" holds "580.82.09", "580.82" holds "580.82.09", and
/// "615.71.09" holds Chrome's "NVIDIA 615.71.9.0".
pub fn of_branch(driver: &str, branch: &str) -> bool {
    match (version(driver), version(branch)) {
        (Some(driver), Some(branch)) => driver.starts_with(&branch),
        _ => false,
    }
}

/// The numbers of a driver version, from its last word: vast.ai's
/// "580.82.09", or Chrome's "NVIDIA 580.82.9.0".
pub fn version(driver: &str) -> Option<Vec<u32>> {
    driver.split_whitespace().last()?.split('.').map(|n| n.parse().ok()).collect()
}

/// A worker's disk, where NativeLink keeps its store and work, bytes.
#[derive(Clone, Copy, Debug)]
pub struct Disk {
    pub free: u64,
    pub total: u64,
}

/// What a worker's machine does, over about a second: the CPUs its
/// container keeps busy, the GPU's use, %, and memory, MiB, and the
/// host's load average.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    pub busy: f64,
    pub gpu: f64,
    pub gpu_mib: f64,
    pub host: f64,
}

impl std::fmt::Display for Load {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:.1} CPUs busy, GPU {:.0} % and {:.0} MiB, host load {:.1}", self.busy, self.gpu, self.gpu_mib, self.host)
    }
}

fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

/// What a worker says it is running.
#[derive(Debug)]
pub struct Probe {
    /// Actions in NativeLink's work directory.
    pub running: usize,
    pub nativelink: bool,
    /// The last lines of NativeLink's log, for the keeper's.
    pub said: String,
}

/// Where workers come from: vast.ai (`worker::Vast`), or in the tests a
/// fake.
pub trait Backend: Send + Sync + 'static {
    fn rent<'a>(&'a self, settings: &'a Settings) -> BoxFuture<'a, Result<Box<dyn Lease>, String>>;
    /// The keeper is done with the pool: stop what serves it here.
    fn release(&self) {}
    /// What the pool is doing while it has no worker up, for `status`, if
    /// the backend can say better than the last call did (the Mac: whether
    /// its worker is connected now).
    fn idle(&self) -> Option<String> {
        None
    }
}

/// A rented worker.
pub trait Lease: Send + Sync {
    fn instance(&self) -> u64;
    /// Dollars an hour.
    fn price(&self) -> f64;
    /// For `status`: where it is and what it runs.
    fn describe(&self) -> String;
    fn since(&self) -> Instant;
    /// The local ends of the tunnels to its NativeLink.
    fn ports(&self) -> Vec<u16>;
    /// Whether the tunnels are up.
    fn alive(&mut self) -> bool;
    /// Its disk, if it can say: the keeper looks every `disk_every`.
    fn disk(&self) -> BoxFuture<'_, io::Result<Option<Disk>>> {
        Box::pin(async { Ok(None) })
    }
    /// What its machine does now, if it can say: the keeper asks every
    /// `load_every` while actions run. The answer does not hold the
    /// lease: the pool waits for it beside its other work.
    fn load(&self) -> BoxFuture<'static, io::Result<Option<Load>>> {
        Box::pin(async { Ok(None) })
    }
    /// Whether the worker may go away by itself (the Mac, which sleeps),
    /// so that the pool looks at `alive` every tick and ends the calls in
    /// flight when it has gone, rather than at the next call.
    fn goes_away(&self) -> bool {
        false
    }
    fn probe(&self) -> BoxFuture<'_, io::Result<Probe>>;
    /// Destroys it; with `reject`, the host is not rented again for a
    /// while, for that reason.
    fn destroy<'a>(&'a mut self, reject: Option<&'a str>) -> BoxFuture<'a, ()>;
}

/// The worker, as far as the pool knows.
enum State {
    None,
    Up { lease: Box<dyn Lease>, connections: Arc<Connections> },
    /// Renting failed; calls until `until` fail at once with `why`
    /// rather than each trying again.
    Failed { why: String, until: Instant },
}

/// How long a failure to rent stands before the next call tries again.
const FAILURE_STANDS: Duration = Duration::from_secs(120);

/// An action in flight: an `Execute` or `WaitExecution` call.
struct Live {
    since: Instant,
    started: Option<Instant>,
    action: String,
    target: String,
    checkout: String,
}

struct Done {
    at: Instant,
    wait: Duration,
    run: Option<Duration>,
}

#[derive(Default)]
struct Actions {
    next: u64,
    live: HashMap<u64, Live>,
    done: VecDeque<Done>,
    /// The last time an action started or finished, or the first came.
    progress: Option<Instant>,
}

/// The keeper's journal: every call Bazel made, and every action's
/// course. One line each, the Unix time first.
pub struct Journal {
    file: Mutex<Option<std::fs::File>>,
}

impl Journal {
    pub fn open(path: &std::path::Path) -> Journal {
        Journal { file: Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(path).ok()) }
    }

    pub fn none() -> Journal {
        Journal { file: Mutex::new(None) }
    }

    pub fn write(&self, line: &str) {
        use std::io::Write;
        if let Some(file) = self.file.lock().expect("not poisoned").as_mut() {
            let _ = writeln!(file, "{} {line}", unix());
        }
    }
}

pub fn unix() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs()
}

pub struct Pool {
    pub settings: Settings,
    backend: Arc<dyn Backend>,
    /// The keeper's: set once it has been told to stop.
    stopping: Arc<AtomicBool>,
    journal: Arc<Journal>,
    state: tokio::sync::Mutex<State>,
    /// Calls in flight to the worker.
    busy: AtomicUsize,
    /// When the last call to the worker ended.
    last: Mutex<Instant>,
    actions: Mutex<Actions>,
    /// What the pool is doing, for `status`.
    phase: Mutex<String>,
    /// Dollars spent on instances given back, and how many.
    spent: Mutex<(f64, u32)>,
    /// Workers replaced for stalling.
    pub stalls: AtomicUsize,
    /// The worker's disk as last seen, for `status`.
    disk: Mutex<Option<Disk>>,
    /// Workers replaced for running out of disk.
    pub full: AtomicUsize,
    /// What the worker's machine did when last asked.
    load: Mutex<Option<(Instant, Load)>>,
}

/// Marks the pool's worker busy while held.
pub struct Busy {
    pool: Arc<Pool>,
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.pool.busy.fetch_sub(1, Ordering::SeqCst);
        *self.pool.last.lock().expect("not poisoned") = Instant::now();
    }
}

fn no_worker(kind: Kind, why: &str) -> String {
    if kind == Kind::Mac {
        // The Mac's own message says what to do (mac.rs).
        return why.to_string();
    }
    format!(
        "ezfs keeper: no {} GPU worker could be had: {why}. The gpu renderer draws only on a rented \
         GPU worker (README, \"The GPU worker\"; the keeper's log is ~/.local/state/ezfs/keeper/log). \
         To draw on this machine instead, with the software renderer: add --//gallery:renderer=software",
        kind.name()
    )
}

fn minutes(duration: Duration) -> String {
    format!("{:.1} min", duration.as_secs_f64() / 60.0)
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    (!values.is_empty()).then(|| values[values.len() / 2])
}

impl Pool {
    pub fn new(settings: Settings, backend: Arc<dyn Backend>, journal: Arc<Journal>, stopping: Arc<AtomicBool>) -> Arc<Pool> {
        Arc::new(Pool {
            settings,
            backend,
            stopping,
            journal,
            state: tokio::sync::Mutex::new(State::None),
            busy: AtomicUsize::new(0),
            last: Mutex::new(Instant::now()),
            actions: Mutex::new(Actions::default()),
            phase: Mutex::new("idle: no instance".into()),
            spent: Mutex::new((0.0, 0)),
            stalls: AtomicUsize::new(0),
            disk: Mutex::new(None),
            load: Mutex::new(None),
            full: AtomicUsize::new(0),
        })
    }

    fn name(&self) -> &'static str {
        self.settings.kind.name()
    }

    fn log(&self, line: &str) {
        crate::log(&format!("{}: {line}", self.name()));
    }

    fn set_phase(&self, phase: String) {
        *self.phase.lock().expect("not poisoned") = phase;
    }

    pub fn busy(self: &Arc<Pool>) -> Busy {
        self.busy.fetch_add(1, Ordering::SeqCst);
        *self.last.lock().expect("not poisoned") = Instant::now();
        Busy { pool: self.clone() }
    }

    pub fn in_flight(&self) -> usize {
        self.busy.load(Ordering::SeqCst)
    }

    /// The worker's connections, renting it first if there is none.
    pub async fn worker(&self) -> Result<Arc<Connections>, String> {
        let kind = self.settings.kind;
        let mut state = self.state.lock().await;
        if let State::Up { lease, connections } = &mut *state {
            if lease.alive() {
                return Ok(connections.clone());
            }
            self.log(&format!("the tunnel to instance {} closed; destroying it", lease.instance()));
            self.give_back(&mut state, None).await;
        }
        if let State::Failed { why, until } = &*state
            && Instant::now() < *until
        {
            return Err(no_worker(kind, why));
        }
        if self.stopping.load(Ordering::SeqCst) {
            return Err(no_worker(kind, "the keeper is stopping; the next build starts another"));
        }
        let started = Instant::now();
        self.set_phase("renting".into());
        match self.backend.rent(&self.settings).await {
            Ok(lease) => {
                self.log(&format!(
                    "instance {} is the worker, after {:.0} s, at ${:.3}/h",
                    lease.instance(),
                    started.elapsed().as_secs_f64(),
                    lease.price()
                ));
                // What the worker is, for a later look at a change in the
                // pictures or in the speed.
                self.journal.write(&format!("worker {} up: {}", self.name(), lease.describe()));
                let connections = Arc::new(Connections::new(lease.ports()));
                *state = State::Up { lease, connections: connections.clone() };
                // A new worker starts with a clean slate.
                self.actions.lock().expect("not poisoned").progress = Some(Instant::now());
                Ok(connections)
            }
            Err(why) => {
                self.log(&format!("no worker: {why}"));
                self.set_phase(format!("failed: {why}"));
                // The Mac comes back when it wakes: every call asks again.
                let stands = if kind == Kind::Mac { Duration::ZERO } else { FAILURE_STANDS };
                *state = State::Failed { why: why.clone(), until: Instant::now() + stands };
                Err(no_worker(kind, &why))
            }
        }
    }

    /// A call through the tunnels failed: the next call checks them.
    pub fn lost(&self, why: &str) {
        self.log(&format!("a call through the tunnel failed: {why}"));
    }

    async fn give_back(&self, state: &mut State, reject: Option<&str>) {
        if let State::Up { connections, .. } = state {
            // The calls in flight to it end now, with UNAVAILABLE.
            connections.close();
        }
        if let State::Up { lease, .. } = state {
            let up = lease.since().elapsed();
            let cost = up.as_secs_f64() / 3600.0 * lease.price();
            let instance = lease.instance();
            lease.destroy(reject).await;
            self.log(&format!("gave back instance {instance}, up {}, about ${cost:.3}", minutes(up)));
            let mut spent = self.spent.lock().expect("not poisoned");
            spent.0 += cost;
            spent.1 += 1;
        }
        *state = State::None;
        *self.disk.lock().expect("not poisoned") = None;
        self.set_phase("idle: no instance".into());
    }

    /// Gives back the worker, whatever it is doing: the keeper is stopping.
    pub async fn shut(&self) {
        let mut state = self.state.lock().await;
        self.give_back(&mut state, None).await;
        self.backend.release();
    }

    /// An `Execute` or `WaitExecution` call has been passed on.
    pub fn begin(self: &Arc<Pool>, metadata: &Metadata) -> Tracked {
        let mut actions = self.actions.lock().expect("not poisoned");
        if actions.live.is_empty() {
            actions.progress = Some(Instant::now());
        }
        actions.next += 1;
        let id = actions.next;
        let action: String = metadata.action.chars().take(12).collect();
        let target = if metadata.target.is_empty() { "?".to_string() } else { metadata.target.clone() };
        self.journal.write(&format!(
            "action {} queued {} {} by {} {target}",
            self.name(),
            if action.is_empty() { "?" } else { &action },
            if metadata.mnemonic.is_empty() { "?" } else { &metadata.mnemonic },
            if metadata.checkout.is_empty() { "?" } else { &metadata.checkout },
        ));
        let checkout = if metadata.checkout.is_empty() { "?".to_string() } else { metadata.checkout.clone() };
        actions.live.insert(id, Live { since: Instant::now(), started: None, action, target, checkout });
        Tracked { pool: self.clone(), id, frames: Frames::default(), finished: false }
    }

    fn update(&self, id: u64, update: track::Update) {
        let mut actions = self.actions.lock().expect("not poisoned");
        let now = Instant::now();
        let Some(live) = actions.live.get_mut(&id) else { return };
        if live.action.is_empty()
            && let Some(action) = &update.action
        {
            live.action = action.chars().take(12).collect();
        }
        if live.started.is_none() && update.stage == Stage::Executing {
            live.started = Some(now);
            let line = format!(
                "action {} started {} after {:.1} s queued",
                self.name(),
                live.action,
                (now - live.since).as_secs_f64()
            );
            actions.progress = Some(now);
            self.journal.write(&line);
        }
        if let Some(outcome) = update.outcome {
            let live = actions.live.remove(&id).expect("there");
            // Without a word of its start, all of it counts as waiting.
            let wait = live.started.unwrap_or(now) - live.since;
            let run = live.started.map(|started| now - started);
            // What the worker says it spent: fetching the inputs, running,
            // uploading the outputs; and who asked.
            let phases = update.phases.map_or(String::new(), |p| {
                format!(" fetch {:.1} s execute {:.1} s upload {:.1} s", p.fetch, p.execute, p.upload)
            });
            // And what the machine did near its end, if lately asked.
            let load = self.load.lock().expect("not poisoned").filter(|(at, _)| at.elapsed() <= 2 * self.settings.load_every);
            let load = load.map_or(String::new(), |(_, load)| format!("; {load}"));
            self.journal.write(&format!(
                "action {} finished {} {outcome} queued {:.1} s ran {}{phases} by {} {}{load}",
                self.name(),
                live.action,
                wait.as_secs_f64(),
                run.map_or("?".to_string(), |run| format!("{:.1} s", run.as_secs_f64())),
                live.checkout,
                live.target
            ));
            actions.done.push_back(Done { at: now, wait, run });
            actions.progress = Some(now);
            let window = self.settings.window;
            while actions.done.front().is_some_and(|done| now - done.at > window) {
                actions.done.pop_front();
            }
        }
    }

    fn end(&self, id: u64) {
        let mut actions = self.actions.lock().expect("not poisoned");
        if let Some(live) = actions.live.remove(&id) {
            self.journal.write(&format!(
                "action {} lost {} after {:.1} s, {} {}",
                self.name(),
                live.action,
                live.since.elapsed().as_secs_f64(),
                if live.started.is_some() { "running" } else { "queued" },
                live.target
            ));
        }
    }

    /// How long a worker may go without an action starting or finishing,
    /// while actions wait or run, before the keeper asks it what it is
    /// doing: `stall_factor` times the longest run in the window, and at
    /// least `stall_floor`.
    fn patience(&self, actions: &Actions) -> Duration {
        let longest = actions.done.iter().filter_map(|done| done.run).max().unwrap_or_default();
        longest.mul_f64(self.settings.stall_factor).max(self.settings.stall_floor)
    }

    /// The line for `status`: the worker, the actions, and the cost.
    pub fn status(&self) -> String {
        let phase = self.phase.lock().expect("not poisoned").clone();
        let (queued, running, finished, wait, run) = {
            let actions = self.actions.lock().expect("not poisoned");
            let now = Instant::now();
            let recent: Vec<&Done> = actions.done.iter().filter(|done| now - done.at <= self.settings.window).collect();
            (
                actions.live.values().filter(|live| live.started.is_none()).count(),
                actions.live.values().filter(|live| live.started.is_some()).count(),
                recent.len(),
                median(recent.iter().map(|done| done.wait.as_secs_f64()).collect()),
                median(recent.iter().filter_map(|done| done.run).map(|run| run.as_secs_f64()).collect()),
            )
        };
        let (spent, instances) = *self.spent.lock().expect("not poisoned");
        let disk = match *self.disk.lock().expect("not poisoned") {
            Some(disk) => format!("; disk {} free of {}", gb(disk.free), gb(disk.total)),
            None => String::new(),
        };
        let seconds = |value: Option<f64>| value.map_or("-".to_string(), |s| format!("{s:.0} s"));
        format!(
            "{}: {phase}{disk}; {queued} queued, {running} running; last {:.0} min: {finished} finished, median wait {}, median run {}; \
             given back {instances} instance(s), about ${spent:.3}",
            self.name(),
            self.settings.window.as_secs_f64() / 60.0,
            seconds(wait),
            seconds(run),
        )
    }

    /// Looks at the worker every `tick`: gives it back once idle long
    /// enough, and replaces it if it has stalled.
    pub async fn watch(self: Arc<Pool>) {
        let mut last_probe: Option<Instant> = None;
        let mut last_disk: Option<Instant> = None;
        let mut last_load: Option<Instant> = None;
        loop {
            tokio::time::sleep(self.settings.tick).await;
            // Not while a worker is being rented: that holds the lock.
            let Ok(mut state) = self.state.try_lock() else { continue };
            if let State::Up { lease, .. } = &*state {
                self.set_phase(format!("up: {}, up {}", lease.describe(), minutes(lease.since().elapsed())));
            } else if let Some(now) = self.backend.idle() {
                // Not the last call's failure when the backend can say
                // what is so now.
                self.set_phase(now);
            }
            if let State::Up { lease, .. } = &mut *state
                && lease.goes_away()
                && !lease.alive()
            {
                self.log("the worker has gone away; the calls in flight to it end");
                self.give_back(&mut state, None).await;
                continue;
            }
            // A worker whose disk is full fails its actions in ways that
            // say nothing of it (Chrome dies of SIGBUS): it is replaced,
            // as a stalled one is. Its host is not turned down: the store
            // that filled it was ours.
            if let State::Up { lease, .. } = &mut *state
                && last_disk.is_none_or(|at| at.elapsed() >= self.settings.disk_every)
            {
                last_disk = Some(Instant::now());
                if let Ok(Some(disk)) = lease.disk().await {
                    *self.disk.lock().expect("not poisoned") = Some(disk);
                    if disk.free < self.settings.disk_floor {
                        let instance = lease.instance();
                        self.log(&format!(
                            "instance {instance} has run out of disk: {} free of {}, under the floor of {}; replacing it, \
                             and the actions in flight go to the next",
                            gb(disk.free),
                            gb(disk.total),
                            gb(self.settings.disk_floor)
                        ));
                        self.full.fetch_add(1, Ordering::SeqCst);
                        self.give_back(&mut state, None).await;
                        self.actions.lock().expect("not poisoned").progress = Some(Instant::now());
                        last_disk = None;
                        continue;
                    }
                }
            }
            let quiet = self.busy.load(Ordering::SeqCst) == 0 && self.last.lock().expect("not poisoned").elapsed() >= self.settings.idle;
            if quiet && matches!(*state, State::Up { .. }) {
                self.log(&format!("no remote work for {}", minutes(self.settings.idle)));
                self.give_back(&mut state, None).await;
                continue;
            }
            let State::Up { lease, .. } = &mut *state else { continue };
            let (waiting, running, still, patience) = {
                let actions = self.actions.lock().expect("not poisoned");
                let since = actions.progress.unwrap_or_else(Instant::now).max(lease.since());
                (
                    actions.live.values().filter(|live| live.started.is_none()).count(),
                    actions.live.values().filter(|live| live.started.is_some()).count(),
                    since.elapsed(),
                    self.patience(&actions),
                )
            };
            // What the machine does while it runs actions, in the journal
            // and on each action's last line: whether the CPUs or the GPU
            // are what its actions wait for. Not of a worker that times
            // one action alone.
            if matches!(self.settings.kind, Kind::Shared) && running > 0 && last_load.is_none_or(|at: Instant| at.elapsed() >= self.settings.load_every) {
                last_load = Some(Instant::now());
                let (asked, pool) = (lease.load(), self.clone());
                tokio::spawn(async move {
                    if let Ok(Some(load)) = asked.await {
                        *pool.load.lock().expect("not poisoned") = Some((Instant::now(), load));
                        let (waiting, running) = {
                            let actions = pool.actions.lock().expect("not poisoned");
                            (actions.live.values().filter(|live| live.started.is_none()).count(), actions.live.len())
                        };
                        pool.journal.write(&format!("load {} {load}; {} running, {waiting} queued", pool.name(), running - waiting));
                    }
                });
            }
            if waiting + running == 0 || still < patience {
                last_probe = None;
                continue;
            }
            // No action runs longer than NativeLink lets it: past that,
            // with actions in flight and none finishing, it has stopped
            // whatever the worker says.
            let limit = self.settings.max_action + Duration::from_secs(120);
            let why = if still >= limit {
                Some(format!("longer than an action may run ({})", minutes(self.settings.max_action)))
            } else if last_probe.is_some_and(|at| at.elapsed() < patience.min(Duration::from_secs(60))) {
                None
            } else {
                last_probe = Some(Instant::now());
                match lease.probe().await {
                    Ok(probe) if probe.running == 0 || !probe.nativelink => Some(format!(
                        "and it runs none of them ({}){}",
                        if probe.nativelink { "NativeLink is up" } else { "NativeLink is not running" },
                        if probe.said.is_empty() { String::new() } else { format!("; NativeLink's log ends: {}", probe.said) }
                    )),
                    Ok(probe) => {
                        self.log(&format!(
                            "{waiting} queued, {running} running, nothing started or finished for {}, but the worker runs {}: waiting",
                            minutes(still),
                            probe.running
                        ));
                        None
                    }
                    Err(e) => Some(format!("and it cannot be asked: {e}")),
                }
            };
            let Some(why) = why else { continue };
            let instance = lease.instance();
            self.log(&format!(
                "instance {instance} has stalled: {waiting} queued, {running} running, nothing started or finished for {} \
                 (patience {}, from the runs seen), {why}; replacing it, and the actions in flight go to the next",
                minutes(still),
                minutes(patience)
            ));
            self.stalls.fetch_add(1, Ordering::SeqCst);
            self.give_back(&mut state, Some("stalled")).await;
            self.actions.lock().expect("not poisoned").progress = Some(Instant::now());
            last_probe = None;
        }
    }
}

/// Follows one `Execute` or `WaitExecution` call's stream of operations.
pub struct Tracked {
    pool: Arc<Pool>,
    id: u64,
    frames: Frames,
    finished: bool,
}

impl Tracked {
    fn chunk(&mut self, data: &[u8]) {
        for message in self.frames.push(data) {
            let update = track::operation(&message);
            self.finished |= update.outcome.is_some();
            self.pool.update(self.id, update);
        }
    }
}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.pool.end(self.id);
    }
}

/// A response from the worker, passed on to Bazel: held busy until it
/// has been sent in full, read for the operations it carries, and ended
/// with `UNAVAILABLE` rather than reset if the worker goes away under
/// it, which Bazel retries.
pub struct Watched {
    inner: Incoming,
    _busy: Busy,
    tracked: Option<Tracked>,
    ended: bool,
    /// Resolves when the pool gives the worker back with the call in
    /// flight: the Mac gone away, or a worker replaced.
    /// In a mutex only to be `Sync`, as a body must be: it is reached
    /// through `&mut`, and never locked.
    closed: Mutex<Pin<Box<dyn Future<Output = ()> + Send>>>,
}

impl Watched {
    pub fn new(inner: Incoming, busy: Busy, tracked: Option<Tracked>, closed: Pin<Box<dyn Future<Output = ()> + Send>>) -> Watched {
        Watched { inner, _busy: busy, tracked, ended: false, closed: Mutex::new(closed) }
    }
}

pub fn unavailable_trailers(message: &str) -> hyper::HeaderMap {
    let mut trailers = hyper::HeaderMap::new();
    trailers.insert("grpc-status", HeaderValue::from(crate::proxy::UNAVAILABLE));
    trailers.insert("grpc-message", crate::proxy::grpc_message(message));
    trailers
}

impl Body for Watched {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, hyper::Error>>> {
        let this = self.get_mut();
        if this.ended {
            return Poll::Ready(None);
        }
        if this.closed.get_mut().expect("not poisoned").as_mut().poll(cx).is_ready() {
            this.ended = true;
            return Poll::Ready(Some(Ok(Frame::trailers(unavailable_trailers(
                "ezfs keeper: the worker went away during the call, and the keeper gave it back",
            )))));
        }
        match Pin::new(&mut this.inner).poll_frame(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Some(Ok(frame))) => {
                if let (Some(data), Some(tracked)) = (frame.data_ref(), this.tracked.as_mut()) {
                    tracked.chunk(data);
                }
                Poll::Ready(Some(Ok(frame)))
            }
            Poll::Ready(Some(Err(e))) => {
                this.ended = true;
                if let Some(tracked) = &this.tracked {
                    tracked.pool.lost(&e.to_string());
                }
                Poll::Ready(Some(Ok(Frame::trailers(unavailable_trailers(&format!(
                    "ezfs keeper: the GPU worker went away during the call ({e}); the keeper rents another"
                ))))))
            }
            Poll::Ready(None) => {
                this.ended = true;
                Poll::Ready(None)
            }
        }
    }
}
