//! The keeper: Bazel's remote executor on this machine, which rents GPU
//! workers from vast.ai when there is remote work and gives them back
//! when there has been none for a while.
//!
//! `tools/bazel` starts it before every build under the `gpu` renderer,
//! as a systemd user service of its own where there is one, and points
//! Bazel at it (`.bazelrc`, `--config=gpu_worker`). It listens on the
//! loopback interface only. Bazel asks it for its capabilities at the
//! start of every build, and it answers that itself; the first real call
//! (a scene to draw, a browser test to run) makes it rent a worker for
//! the call's pool (`pool.rs`: `shared`, or `bench` for timing runs),
//! start NativeLink there and open SSH tunnels to it, and every call
//! after that goes through. It follows every action, replaces a worker
//! that has stalled, and after a pool's idle minutes destroys its
//! instance. On start it destroys any instance of a keeper that is gone,
//! and each instance destroys itself if it hears nothing from the keeper
//! for `--deadman-minutes`. Told to stop, it takes no new calls, finishes
//! the ones in flight, then gives its workers back. README, "The GPU
//! worker", says more.

mod capabilities;
mod mac;
mod pool;
mod proxy;
mod track;
mod vast;
mod worker;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs, io};

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::pool::{Backend, Journal, Kind, Pool, Settings};
use crate::vast::Vast;
use crate::worker::{Clean, blocking};

/// The keeper's generation. `tools/bazel` replaces a running keeper only
/// with one of a later generation, so that checkouts whose keepers
/// differ do not replace each other's, and one that is behind never
/// replaces one that is ahead. Raise it with a change to the keeper that
/// should replace the one running; `tools/bazel` reads it from here.
pub const GENERATION: u32 = 23;

/// The models the shared pool rents: the RTX 30 series.
pub const GPUS: &str = "RTX 3060,RTX 3060 Ti,RTX 3070,RTX 3070 Ti,RTX 3080,RTX 3080 Ti,RTX 3090,RTX 3090 Ti";

/// The NVIDIA driver of the shared pool: the driver that drew the
/// references in gallery/reference/gpu/ (`drawn_on`). Another driver
/// changes the settled exposure of a still by up to 0.02 EV in some
/// scenes, which the gallery's tests see. The gallery's test refuses a
/// picture of another driver (gallery/compare_test.rs). `keeper_test`
/// checks this against the references.
pub const DRIVER: &str = "615.71.09";

#[derive(Parser)]
#[command(about = "Rents GPU workers for Bazel's remote execution, and gives them back")]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    #[command(flatten)]
    config: Config,
}

#[derive(Subcommand)]
enum Commands {
    /// Serve Bazel's remote execution on the loopback interface.
    Serve {
        /// What `tools/bazel` knows this keeper by: the hash of its
        /// sources. Written to `serving` in the state directory, with
        /// the generation and the pid.
        #[arg(long, default_value = "")]
        version: String,
    },
    /// Show what the keeper is doing, its instances on vast.ai and what
    /// they cost, and the credit left.
    Status,
    /// Destroy every instance carrying the keeper's label, now. Refused
    /// while a keeper is serving, which replaces a stalled worker itself.
    Down {
        /// Destroy them even so, and every build's remote actions with them.
        #[arg(long)]
        force: bool,
    },
    /// List the offers a pool would rent, in the order it would try them,
    /// and how many are of each driver branch.
    Offers {
        #[arg(long, value_enum, default_value_t = Kind::Shared)]
        pool: Kind,
    },
}

/// What to do with `--driver`.
#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
pub enum DriverPolicy {
    /// Try hosts of the branch first, then the rest.
    Prefer,
    /// Rent only hosts of the branch.
    Require,
}

/// What to rent and how long to keep it. `tools/bazel` passes what is in
/// `$EZFS_KEEPER_FLAGS` on to the keeper.
#[derive(Args, Clone, Debug)]
pub struct Config {
    /// The port to serve Bazel on, on the loopback interface. .bazelrc
    /// names the same one.
    #[arg(long, global = true, default_value_t = 47811)]
    port: u16,

    /// The mac pool (mac.rs): the port of its content store and
    /// scheduler here, for Bazel's calls through the keeper and for the
    /// Mac's worker's downloads and uploads, through its SSH connection.
    /// tools/mac_worker/ names the same.
    #[arg(long, global = true, default_value_t = 47812)]
    mac_cas_port: u16,

    /// The mac pool: the port the Mac's worker reaches the scheduler on,
    /// through the keeper, which sees it there. tools/mac_worker/ names
    /// the same.
    #[arg(long, global = true, default_value_t = 47813)]
    mac_worker_port: u16,

    /// The mac pool: the scheduler's own port for workers, which only the
    /// keeper calls.
    #[arg(long, global = true, default_value_t = 47814)]
    mac_scheduler_port: u16,

    /// The mac pool: how long an action may run on the Mac. The Mac's
    /// worker holds actions to the same (tools/mac_worker/).
    #[arg(long, global = true, default_value_t = 180)]
    mac_max_action_minutes: u64,

    /// The vast.ai API key, alone in a file. Default:
    /// ~/.config/ezfs/vast_api_key.
    #[arg(long, global = true)]
    key_file: Option<PathBuf>,

    /// Where the keeper keeps its SSH key, log and state. Default:
    /// ~/.local/state/ezfs/keeper.
    #[arg(long, global = true)]
    state: Option<PathBuf>,

    /// The GPU models to rent, as vast.ai names them, comma-separated:
    /// the RTX 30 series, one architecture and one driver, so that a
    /// worker can be had. The references in gallery/reference/gpu/ were
    /// drawn on an RTX 3060.
    #[arg(long, global = true, default_value = GPUS)]
    gpu: String,

    /// The NVIDIA driver branch to rent, or with --driver-policy prefer
    /// to try first: "580" takes 580.82.09 and 580.65.06; "any" takes
    /// every driver. The default is the references' driver, `DRIVER`.
    /// `keeper offers` counts the offers of each branch.
    #[arg(long, global = true, default_value = DRIVER)]
    driver: String,

    /// Allow other driver branches when a preferred offer is unavailable.
    /// The default rents only `--driver`: the gallery's tests refuse a
    /// picture of another driver.
    #[arg(long, global = true, value_enum, default_value_t = DriverPolicy::Require)]
    driver_policy: DriverPolicy,

    /// The most actions the shared worker runs at once; 0 for one for
    /// every three CPUs of the container, two to twelve. Either way no more
    /// than its thread limit has room for.
    #[arg(long, global = true, default_value_t = 0)]
    max_inflight: u32,

    /// Minutes an action on the shared worker may run before NativeLink
    /// kills it: a hung Chrome dies after this.
    #[arg(long, global = true, default_value_t = 20)]
    max_action_minutes: u64,

    /// The GPU model of the bench pool: one, so that timings compare.
    #[arg(long, global = true, default_value = "RTX 3060")]
    bench_gpu: Option<String>,

    /// The driver branch of the bench pool, or "any". The bench pool
    /// times scenes and compares no pictures.
    #[arg(long, global = true, default_value = "any")]
    bench_driver: String,

    /// What to do with --bench-driver.
    #[arg(long, global = true, value_enum, default_value_t = DriverPolicy::Prefer)]
    bench_driver_policy: DriverPolicy,

    /// Minutes a timing run on the bench worker may run.
    #[arg(long, global = true, default_value_t = 180)]
    bench_max_action_minutes: u64,

    /// Minutes without timing runs after which the bench instance is
    /// destroyed.
    #[arg(long, global = true, default_value_t = 10.0)]
    bench_idle_minutes: f64,

    /// The least time, minutes, that a worker with actions waiting or
    /// running may go without one starting or finishing before the keeper
    /// asks it whether it runs any. One that runs none has stalled and is
    /// replaced.
    #[arg(long, global = true, default_value_t = 3.0)]
    stall_floor_minutes: f64,

    /// That time is at least this many times the longest run seen in
    /// the window.
    #[arg(long, global = true, default_value_t = 3.0)]
    stall_factor: f64,

    /// The window, minutes, of the medians in `status` and of the runs
    /// stall detection looks at.
    #[arg(long, global = true, default_value_t = 30.0)]
    window_minutes: f64,

    /// The least reliability to accept, of 1.
    #[arg(long, global = true, default_value_t = 0.98)]
    min_reliability: f64,

    /// Whether to rent only from hosts vast.ai has verified.
    #[arg(long, global = true, default_value_t = true, action = clap::ArgAction::Set)]
    verified: bool,

    /// Rent on demand, not as an interruptible bid. An interrupted
    /// worker fails the build's remote actions.
    #[arg(long, global = true, default_value_t = true, action = clap::ArgAction::Set)]
    on_demand: bool,

    /// The most to pay, dollars an hour, storage included.
    #[arg(long, global = true, default_value_t = 0.15)]
    max_price: f64,

    /// Disk to rent with the instance, GB: the site and terrain are
    /// about 2, Chrome 1, and NativeLink keeps what it is sent, in a store
    /// sized from this (worker.rs, store_bytes): (disk - 12) / 2.
    #[arg(long, global = true, default_value_t = 40)]
    disk_gb: u32,

    /// Free disk under which a rented worker is replaced, GB: what
    /// worker.rs, DISK_RESERVED_GB, keeps free.
    #[arg(long, global = true, default_value_t = 2.0)]
    disk_floor_gb: f64,

    /// How often the keeper asks a rented worker how much disk is free.
    #[arg(long, global = true, default_value_t = 60.0)]
    disk_check_seconds: f64,

    /// How often the keeper asks a rented worker with actions running
    /// what its CPUs and GPU do.
    #[arg(long, global = true, default_value_t = 10.0)]
    load_check_seconds: f64,

    /// The fewest CPU cores to accept.
    #[arg(long, global = true, default_value_t = 4.0)]
    min_cpus: f64,

    /// The least memory to accept, GB.
    #[arg(long, global = true, default_value_t = 12.0)]
    min_ram_gb: f64,

    /// Countries not to rent in, by ISO code, comma-separated, as vast.ai
    /// labels them (not always where the machine is).
    #[arg(long, global = true, value_delimiter = ',')]
    avoid_countries: Vec<String>,

    /// The longest round trip to a machine to accept, ms. Machines that
    /// answer neither ping nor a TCP handshake are tried after those
    /// within it. The first upload to a worker is 1.5 GB in 56,000
    /// files, and far machines take many times longer over it.
    #[arg(long, global = true, default_value_t = 80.0)]
    max_rtt_ms: f64,

    /// The slowest a machine may take uploads from here, MB/s, measured
    /// once it is up. The first upload to a worker is 2.4 GB, the scene
    /// site: four minutes at the least, once for a rental. Machines
    /// across the Atlantic take 12 to 15 MB/s from here, two in three of
    /// those on offer.
    #[arg(long, global = true, default_value_t = 10.0)]
    min_upload_mb_per_s: f64,

    /// The kit that times the scene page on a rented machine
    /// (`//tools/keeper:kit`), which tools/bazel gives. Without it no
    /// machine is taken.
    #[arg(long, global = true)]
    kit: Option<PathBuf>,

    /// The longest the kit's scene page may take from the start of
    /// Chrome to its settled picture on a rented machine, ms, alone and
    /// with its shaders compiled before: a host that takes longer is
    /// turned down for a week. The tests' budgets are of a host that
    /// takes `worker::REFERENCE_PAGE_MS`; on one that took 6.9 s the
    /// tests took half as long again, and one went over its budget.
    #[arg(long, global = true, default_value_t = 5500.0)]
    max_page_ms: f64,

    /// Minutes without remote work after which the shared instance is
    /// destroyed. A day: a good worker is hard to find (few offers of
    /// the driver, slow uploads, minutes to come up) and cheap to keep,
    /// about $2 a day.
    #[arg(long, global = true, default_value_t = 1440.0)]
    idle_minutes: f64,

    /// Maximum time in seconds from rental to a NativeLink response. After this interval, try another host.
    #[arg(long, global = true, default_value_t = 180)]
    start_deadline: u64,

    /// How many hosts to try before failing the build's remote work. A
    /// host turned down is not tried again for a week.
    #[arg(long, global = true, default_value_t = 5)]
    attempts: u32,

    /// Minutes an instance runs on without hearing from the keeper
    /// before it destroys itself.
    #[arg(long, global = true, default_value_t = 25)]
    deadman_minutes: u64,

    /// Minutes a keeper told to stop waits for the calls in flight to
    /// finish before it gives its workers back anyway. Default: as long
    /// as a timing run may take, and ten minutes more.
    #[arg(long, global = true)]
    drain_minutes: Option<f64>,

    /// Seconds between the pools' looks at their workers.
    #[arg(long, global = true, default_value_t = 10.0, hide = true)]
    tick_seconds: f64,

    /// The label of the keeper's instances, which each gets with its pool
    /// and the keeper's process after it. Generic: the host sees it.
    #[arg(long, global = true, default_value = "ezfs-gpu-worker")]
    label: String,
}

impl Config {
    fn home() -> PathBuf {
        env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
    }

    pub fn key_file(&self) -> PathBuf {
        self.key_file.clone().unwrap_or_else(|| Config::home().join(".config/ezfs/vast_api_key"))
    }

    pub fn state_dir(&self) -> PathBuf {
        self.state.clone().unwrap_or_else(|| Config::home().join(".local/state/ezfs/keeper"))
    }

    /// What each pool rents and how it runs it.
    pub fn settings(&self, kind: Kind) -> Settings {
        let minutes = |m: f64| Duration::from_secs_f64(m * 60.0);
        let common = Settings {
            kind,
            gpu: self.gpu.clone(),
            driver: Some(self.driver.clone()).filter(|branch| branch != "any"),
            require_driver: self.driver_policy == DriverPolicy::Require,
            max_inflight: self.max_inflight,
            min_inflight: 2,
            max_action: Duration::from_secs(self.max_action_minutes * 60),
            idle: minutes(self.idle_minutes),
            stall_floor: minutes(self.stall_floor_minutes),
            stall_factor: self.stall_factor,
            window: minutes(self.window_minutes),
            tick: Duration::from_secs_f64(self.tick_seconds),
            disk_floor: (self.disk_floor_gb * 1e9) as u64,
            disk_every: Duration::from_secs_f64(self.disk_check_seconds),
            load_every: Duration::from_secs_f64(self.load_check_seconds),
        };
        match kind {
            Kind::Shared => common,
            Kind::Bench => Settings {
                gpu: self.bench_gpu.clone().unwrap_or(common.gpu.clone()),
                driver: Some(self.bench_driver.clone()).filter(|branch| branch != "any"),
                require_driver: self.bench_driver_policy == DriverPolicy::Require,
                // One at a time: what it times is the GPU alone.
                max_inflight: 1,
                min_inflight: 1,
                max_action: Duration::from_secs(self.bench_max_action_minutes * 60),
                idle: minutes(self.bench_idle_minutes),
                ..common
            },
            // The Mac is not rented: "idle" only forgets that it was seen.
            Kind::Mac => Settings {
                max_inflight: 1,
                min_inflight: 1,
                max_action: Duration::from_secs(self.mac_max_action_minutes * 60),
                idle: minutes(10.0),
                ..common
            },
        }
    }

    fn drain(&self) -> Duration {
        Duration::from_secs_f64(self.drain_minutes.unwrap_or(self.bench_max_action_minutes as f64 + 10.0) * 60.0)
    }
}

/// Appends a line to the keeper's log, its standard error.
pub fn log(line: &str) {
    eprintln!("[{}] {line}", pool::unix());
}

static STOPPING: AtomicBool = AtomicBool::new(false);

/// Whether the keeper serving here has been told to stop: what it is
/// renting from vast.ai it gives back at once.
pub fn stopping() -> bool {
    STOPPING.load(Ordering::SeqCst)
}

pub struct Keeper {
    pub config: Config,
    pub pools: Vec<Arc<Pool>>,
    pub journal: Arc<Journal>,
    /// Set once the keeper has been told to stop: it rents nothing more.
    pub stopping: Arc<AtomicBool>,
}

impl Keeper {
    /// A keeper whose pools get their workers from `backend`, the Mac's
    /// from `mac`.
    pub fn new(config: Config, backend: Arc<dyn Backend>, mac: Arc<dyn Backend>, journal: Arc<Journal>) -> Arc<Keeper> {
        let stopping = Arc::new(AtomicBool::new(false));
        let pools = Kind::ALL
            .iter()
            .map(|&kind| {
                let backend = if kind == Kind::Mac { mac.clone() } else { backend.clone() };
                Pool::new(config.settings(kind), backend, journal.clone(), stopping.clone())
            })
            .collect();
        Arc::new(Keeper { config, pools, journal, stopping })
    }

    pub fn pool(&self, kind: Kind) -> &Arc<Pool> {
        self.pools.iter().find(|pool| pool.settings.kind == kind).expect("every kind has a pool")
    }

    /// Records a call's method in the journal: which calls Bazel made,
    /// to check that a build drawing nothing sends nothing.
    pub fn journal(&self, method: &str) {
        self.journal.write(method);
    }

    fn in_flight(&self) -> usize {
        self.pools.iter().map(|pool| pool.in_flight()).sum()
    }

    /// `status` in the state directory: a line for each pool. A keeper
    /// finishing its calls while the next one serves writes `draining`
    /// instead, and removes it when it is done.
    fn write_status(&self, state: &str) {
        let dir = self.config.state_dir();
        let path = if self.stopping.load(Ordering::SeqCst) { dir.join("draining") } else { dir.join("status") };
        if state == "stopped" {
            let _ = fs::remove_file(dir.join("draining"));
            return;
        }
        let lines: Vec<String> = self.pools.iter().map(|pool| pool.status()).collect();
        let _ = fs::write(path, format!("keeper {state} (pid {})\n{}\n", std::process::id(), lines.join("\n")));
    }
}

/// `serving` in the state directory, which `tools/bazel` reads:
/// `version=<hash> generation=<n> pid=<pid>`.
fn serving_file(config: &Config) -> PathBuf {
    config.state_dir().join("serving")
}

/// Serves Bazel on `listener` until `stop` resolves, then drains: takes
/// no new calls, lets those in flight finish for at most `drain`, or
/// until `stop_now` resolves, and gives the workers back.
pub async fn run(
    keeper: Arc<Keeper>,
    listener: tokio::net::TcpListener,
    stop: impl std::future::Future<Output = ()>,
    stop_now: impl std::future::Future<Output = ()>,
    drain: Duration,
) {
    for pool in &keeper.pools {
        tokio::spawn(pool.clone().watch());
    }
    let writing = {
        let keeper = keeper.clone();
        tokio::spawn(async move {
            loop {
                keeper.write_status(if keeper.stopping.load(Ordering::SeqCst) { "draining" } else { "serving" });
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        })
    };
    let (drain_tx, drain_rx) = tokio::sync::watch::channel(false);
    let accepting = tokio::spawn(proxy::serve(listener, keeper.clone(), drain_rx));
    stop.await;
    keeper.stopping.store(true, Ordering::SeqCst);
    // The port is free for the next keeper at once.
    accepting.abort();
    let _ = accepting.await;
    let _ = drain_tx.send(true);
    // The Mac's store and scheduler hold ports the next keeper wants:
    // they go now unless the Mac is running something.
    let mac = keeper.pool(Kind::Mac);
    if mac.in_flight() == 0 {
        mac.shut().await;
    }
    let began = Instant::now();
    log(&format!(
        "told to stop: taking no new calls, finishing the {} in flight for at most {:.0} min, then giving the workers back",
        keeper.in_flight(),
        drain.as_secs_f64() / 60.0
    ));
    let finished = async {
        while keeper.in_flight() > 0 && began.elapsed() < drain {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    tokio::select! {
        _ = finished => {}
        _ = stop_now => log("told to stop again: stopping now"),
    }
    if keeper.in_flight() > 0 {
        log(&format!("stopping with {} calls still in flight", keeper.in_flight()));
    }
    for pool in &keeper.pools {
        pool.shut().await;
    }
    writing.abort();
    let _ = writing.await;
    keeper.write_status("stopped");
}

async fn serve(config: Config, version: String) -> io::Result<()> {
    let state = config.state_dir();
    fs::create_dir_all(&state)?;
    // Only one keeper on the port: the second cannot listen.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", config.port))
        .await
        .map_err(|e| io::Error::new(e.kind(), format!("cannot listen on 127.0.0.1:{}: {e}", config.port)))?;
    let me = std::process::id();
    let mine = format!("version={version} generation={GENERATION} pid={me}\n");
    fs::write(serving_file(&config), &mine)?;
    // Keepers before generation 1 wrote `running`; older checkouts'
    // tools/bazel replace the keeper it names, and leave one alone when
    // there is none.
    let _ = fs::remove_file(state.join("running"));
    log(&format!("keeper {version} (generation {GENERATION}) serving on 127.0.0.1:{}, pid {me}", config.port));
    let backend = Arc::new(worker::VastBackend::new(config.clone()));
    // Instances a keeper that is gone left behind go now, not at the
    // first remote call.
    {
        let backend = backend.clone();
        tokio::spawn(async move { backend.clean_once().await });
    }
    let mac = mac::MacBackend::new(config.clone());
    mac.start();
    let keeper = Keeper::new(config.clone(), backend, mac, Arc::new(Journal::open(&state.join("journal"))));
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut interrupt = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = interrupt.recv() => {}
            }
            if tx.send(()).is_err() {
                return;
            }
        }
    });
    let rx = Arc::new(tokio::sync::Mutex::new(rx));
    let once = |rx: Arc<tokio::sync::Mutex<tokio::sync::mpsc::UnboundedReceiver<()>>>| async move {
        rx.lock().await.recv().await;
    };
    let release = || {
        // The next keeper may already have written its own.
        if fs::read_to_string(serving_file(&config)).is_ok_and(|text| text == mine) {
            let _ = fs::remove_file(serving_file(&config));
        }
    };
    let stop = {
        let rx = rx.clone();
        async move {
            once(rx).await;
        }
    };
    let stop_now = {
        let rx = rx.clone();
        async move {
            once(rx).await;
        }
    };
    let drain = config.drain();
    let draining = async {
        stop.await;
        STOPPING.store(true, Ordering::SeqCst);
        release();
    };
    run(keeper, listener, draining, stop_now, drain).await;
    // Anything rented while stopping, whose worker never came up.
    match Vast::new(&config.key_file()) {
        Ok(vast) => worker::clean(&config, &vast, Clean::Mine),
        Err(e) => log(&format!("could not destroy the instances: {e}")),
    }
    release();
    log("stopped");
    // Exit before runtime shutdown interrupts a pending rental. The cleanup here or the next keeper releases its instance.
    std::process::exit(0);
}

/// Whether a keeper is serving, by the pid in `serving`.
fn serving_pid(config: &Config) -> Option<u32> {
    let text = fs::read_to_string(serving_file(config)).ok()?;
    let pid: u32 = text.split_whitespace().find_map(|word| word.strip_prefix("pid="))?.parse().ok()?;
    fs::metadata(format!("/proc/{pid}")).is_ok().then_some(pid)
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let config = cli.config;
    match cli.command {
        Commands::Serve { version } => serve(config, version).await,
        Commands::Status => {
            for file in ["status", "draining"] {
                if let Ok(text) = fs::read_to_string(config.state_dir().join(file)) {
                    print!("{text}");
                }
            }
            let vast = Vast::new(&config.key_file())?;
            let all = blocking(|| vast.instances())?;
            let ours: Vec<_> = all.iter().filter(|instance| worker::owner(&config, &instance.label).is_some()).collect();
            println!("{} instance(s) labelled {}, {} in the account", ours.len(), config.label, all.len());
            let now = pool::unix() as f64;
            let mut hourly = 0.0;
            for instance in ours {
                let hours = if instance.started > 0.0 { (now - instance.started).max(0.0) / 3600.0 } else { 0.0 };
                hourly += instance.price;
                println!(
                    "  {} {} {} {}: ${:.3}/h, up {:.0} min, about ${:.3} so far",
                    instance.id,
                    instance.label,
                    instance.status,
                    instance.message,
                    instance.price,
                    hours * 60.0,
                    hours * instance.price
                );
            }
            println!("now: ${hourly:.3}/h");
            println!("credit: ${:.2}", blocking(|| vast.credit())?);
            Ok(())
        }
        Commands::Down { force } => {
            if let Some(pid) = serving_pid(&config)
                && !force
            {
                let status = fs::read_to_string(config.state_dir().join("status")).unwrap_or_default();
                eprint!(
                    "keeper down: a keeper is serving (pid {pid}), and destroying its workers fails every build's remote \
                     actions. It replaces a worker that has stalled by itself; what it is doing:\n{status}\
                     To destroy every instance anyway: keeper down --force\n"
                );
                std::process::exit(2);
            }
            let vast = Vast::new(&config.key_file())?;
            worker::clean(&config, &vast, Clean::All);
            Ok(())
        }
        Commands::Offers { pool } => {
            let vast = Vast::new(&config.key_file())?;
            let settings = config.settings(pool);
            let wanted = worker::wanted(&config, &settings);
            let known = worker::known_hosts(&config);
            let measured = worker::measure(blocking(|| vast.offers(&wanted))?, config.max_rtt_ms, &known);
            let mut branches: std::collections::BTreeMap<String, usize> = Default::default();
            for offer in &measured {
                *branches.entry(offer.driver.split('.').next().unwrap_or("?").to_string()).or_default() += 1;
            }
            let total = measured.len();
            let offers = worker::by_driver(measured, &settings);
            for offer in &offers {
                println!(
                    "{:>10} machine {:>7} ${:.3}/h work {:>4.1} {:>2.0} actions{}{} {:>4.0} CPUs {:.1} GHz of {} reliability {:.3} driver {:<12} {:>8} {}",
                    offer.id,
                    offer.machine,
                    offer.price,
                    worker::work(offer, &known),
                    worker::slots(offer, &known),
                    // Measured at a rental, or worked out of the offer.
                    if known.contains_key(&offer.machine) { " (measured)" } else { "" },
                    known.get(&offer.machine).and_then(|&(_, page)| page).map_or(String::new(), |page| format!(" the page in {:.1} s", page.warm_ms / 1000.0)),
                    offer.cpus,
                    offer.ghz,
                    offer.cpu,
                    offer.reliability,
                    offer.driver,
                    offer.rtt_ms.map_or("?".to_string(), |rtt| format!("{rtt:.0} ms")),
                    offer.place
                );
            }
            let counts: Vec<String> = branches.iter().rev().map(|(branch, n)| format!("{branch}: {n}")).collect();
            println!("{total} offers of {} within the limits, by driver branch: {}", settings.gpu, counts.join(", "));
            if let Some(branch) = &settings.driver {
                let of = offers.iter().filter(|offer| pool::of_branch(&offer.driver, branch)).count();
                println!(
                    "{of} of driver {branch}; the {} pool would {}",
                    pool.name(),
                    if settings.require_driver { format!("rent only those, {} offers", offers.len()) } else { "try those first".into() }
                );
            }
            Ok(())
        }
    }
}
