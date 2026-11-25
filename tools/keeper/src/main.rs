//! The keeper: Bazel's remote executor on this machine, which rents a
//! GPU worker from vast.ai when there is remote work and gives it back
//! when there has been none for a while.
//!
//! `tools/bazel` starts it before every build under the `gpu` renderer
//! and points Bazel at it (`.bazelrc`, `--config=gpu_worker`). It
//! listens on the loopback interface only. Bazel asks it for its
//! capabilities at the start of every build, and it answers that itself;
//! the first real call (a scene to draw, a browser test to run) makes it
//! rent the cheapest acceptable offer of one GPU model, start NativeLink
//! there and open an SSH tunnel to it, and every call after that goes
//! through. After `--idle-minutes` with no call, it destroys the
//! instance. On start it destroys any instance carrying its label, and
//! each instance destroys itself if it hears nothing from the keeper for
//! `--deadman-minutes`. README, "The GPU worker", says more.

mod capabilities;
mod proxy;
mod vast;
mod worker;

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use std::{env, fs, io};

use clap::{Args, Parser, Subcommand};

use crate::proxy::Connections;
use crate::vast::Vast;
use crate::worker::{Worker, blocking};

#[derive(Parser)]
#[command(about = "Rents a GPU worker for Bazel's remote execution, and gives it back")]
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
        /// sources. Written to the state directory, beside the pid.
        #[arg(long, default_value = "")]
        version: String,
    },
    /// Show the keeper's instances on vast.ai, and the credit left.
    Status,
    /// Destroy every instance carrying the keeper's label, now.
    Down,
    /// List the offers the keeper would rent, cheapest first.
    Offers,
}

/// What to rent and how long to keep it. `tools/bazel` passes what is in
/// `$FLIGHTSIM_KEEPER_FLAGS` on to the keeper.
#[derive(Args, Clone)]
pub struct Config {
    /// The port to serve Bazel on, on the loopback interface. .bazelrc
    /// names the same one.
    #[arg(long, global = true, default_value_t = 47811)]
    port: u16,

    /// The vast.ai API key, alone in a file. Default:
    /// ~/.config/flightsim/vast_api_key.
    #[arg(long, global = true)]
    key_file: Option<PathBuf>,

    /// Where the keeper keeps its SSH key, log and state. Default:
    /// ~/.local/state/flightsim/keeper.
    #[arg(long, global = true)]
    state: Option<PathBuf>,

    /// The GPU model to rent, as vast.ai names it. Pictures differ
    /// between models, so there is one, and its references are
    /// gallery/reference/gpu/.
    #[arg(long, global = true, default_value = "RTX 3060")]
    gpu: String,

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
    /// about 2, Chrome 1, and NativeLink keeps what it is sent.
    #[arg(long, global = true, default_value_t = 40)]
    disk_gb: u32,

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
    /// once it is up. The first upload to a worker is 1.5 GB.
    #[arg(long, global = true, default_value_t = 20.0)]
    min_upload_mb_per_s: f64,

    /// Minutes without remote work after which the instance is destroyed.
    #[arg(long, global = true, default_value_t = 15.0)]
    idle_minutes: f64,

    /// Seconds a host has to come up, from renting until NativeLink
    /// answers, before the keeper gives up on it and tries another.
    #[arg(long, global = true, default_value_t = 420)]
    start_deadline: u64,

    /// How many hosts to try before failing the build's remote work. A
    /// host turned down is not tried again for a week.
    #[arg(long, global = true, default_value_t = 5)]
    attempts: u32,

    /// Minutes an instance runs on without hearing from the keeper
    /// before it destroys itself.
    #[arg(long, global = true, default_value_t = 25)]
    deadman_minutes: u64,

    /// The label of the keeper's instances. Generic: the host sees it.
    #[arg(long, global = true, default_value = "flightsim-gpu-worker")]
    label: String,
}

impl Config {
    fn home() -> PathBuf {
        env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
    }

    pub fn key_file(&self) -> PathBuf {
        self.key_file.clone().unwrap_or_else(|| Config::home().join(".config/flightsim/vast_api_key"))
    }

    pub fn state_dir(&self) -> PathBuf {
        self.state.clone().unwrap_or_else(|| Config::home().join(".local/state/flightsim/keeper"))
    }
}

/// Appends a line to the keeper's log, its standard error.
pub fn log(line: &str) {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
    eprintln!("[{now}] {line}");
}

/// Writes what the keeper is doing to `status` in the state directory.
pub fn status(config: &Config, line: &str) {
    let _ = fs::write(config.state_dir().join("status"), format!("{line}\n"));
}

/// The worker, as far as the keeper knows.
enum State {
    None,
    Up { worker: Worker, connections: Arc<Connections> },
    /// Renting failed; requests until `until` fail at once with `why`
    /// rather than each trying again.
    Failed { why: String, until: Instant },
}

pub struct Keeper {
    config: Config,
    state: tokio::sync::Mutex<State>,
    /// Calls in flight to the worker.
    busy: Arc<AtomicUsize>,
    /// When the last call to the worker ended.
    last: Arc<Mutex<Instant>>,
    /// Whether instances from before this keeper started are gone: the
    /// first rental waits for that.
    cleaned: tokio::sync::Mutex<bool>,
    journal: Mutex<Option<fs::File>>,
}

/// Marks the worker busy while held.
pub struct Busy {
    busy: Arc<AtomicUsize>,
    last: Arc<Mutex<Instant>>,
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.busy.fetch_sub(1, Ordering::SeqCst);
        *self.last.lock().expect("not poisoned") = Instant::now();
    }
}

/// How long a failure to rent stands before the next call tries again.
const FAILURE_STANDS: Duration = Duration::from_secs(120);

fn no_worker(why: &str) -> String {
    format!(
        "flightsim keeper: no GPU worker could be had: {why}. The gpu renderer draws only on a rented \
         GPU worker (README, \"The GPU worker\"; the keeper's log is ~/.local/state/flightsim/keeper/log). \
         To draw on this machine instead, with the software renderer: add --//gallery:renderer=software"
    )
}

impl Keeper {
    /// Records a call's method in the journal: which calls Bazel made,
    /// to check that a build drawing nothing sends nothing.
    pub fn journal(&self, method: &str) {
        if let Some(file) = self.journal.lock().expect("not poisoned").as_mut() {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
            let _ = writeln!(file, "{now} {method}");
        }
    }

    pub fn busy(&self) -> Busy {
        self.busy.fetch_add(1, Ordering::SeqCst);
        *self.last.lock().expect("not poisoned") = Instant::now();
        Busy { busy: self.busy.clone(), last: self.last.clone() }
    }

    /// The worker's connections, renting it first if there is none.
    pub async fn worker(&self) -> Result<Arc<Connections>, String> {
        let mut state = self.state.lock().await;
        if let State::Up { worker, connections } = &mut *state {
            if worker.alive() {
                return Ok(connections.clone());
            }
            log(&format!("the tunnel to instance {} closed; destroying it", worker.instance));
            self.destroy(&mut state).await;
        }
        if let State::Failed { why, until } = &*state {
            if Instant::now() < *until {
                return Err(no_worker(why));
            }
        }
        let vast = Vast::new(&self.config.key_file()).map_err(|e| no_worker(&e.to_string()))?;
        self.clean_once(&vast).await;
        let started = Instant::now();
        status(&self.config, "renting");
        match worker::rent(&self.config, &vast).await {
            Ok(worker) => {
                log(&format!(
                    "instance {} is the worker, after {:.0} s, at ${:.3}/h",
                    worker.instance,
                    started.elapsed().as_secs_f64(),
                    worker.offer.price
                ));
                status(&self.config, &format!("up: instance {} at ${:.3}/h, SSH at {}:{}", worker.instance, worker.offer.price, worker.ssh.host, worker.ssh.port));
                let connections = Arc::new(Connections::new(worker.ports.clone()));
                *state = State::Up { worker, connections: connections.clone() };
                Ok(connections)
            }
            Err(why) => {
                log(&format!("no worker: {why}"));
                status(&self.config, &format!("failed: {why}"));
                *state = State::Failed { why: why.clone(), until: Instant::now() + FAILURE_STANDS };
                Err(no_worker(&why))
            }
        }
    }

    async fn clean_once(&self, vast: &Vast) {
        let mut cleaned = self.cleaned.lock().await;
        if !*cleaned {
            clean(&self.config, vast);
            *cleaned = true;
        }
    }

    /// A call through the tunnels failed: the next call checks them.
    pub fn lost(&self, why: &str) {
        log(&format!("a call through the tunnel failed: {why}"));
    }

    async fn destroy(&self, state: &mut State) {
        if let State::Up { worker, .. } = state {
            let instance = worker.instance;
            match worker::threads(&self.config, worker).await {
                Ok(said) => log(&format!("  {said}")),
                Err(e) => log(&format!("  threads: could not ask: {e}")),
            }
            let cost = worker.since.elapsed().as_secs_f64() / 3600.0 * worker.offer.price;
            match blocking(|| Vast::new(&self.config.key_file()).and_then(|vast| vast.destroy(instance))) {
                Ok(()) => log(&format!("destroyed instance {instance}, up {:.0} min, about ${cost:.3}", worker.since.elapsed().as_secs_f64() / 60.0)),
                Err(e) => log(&format!("could not destroy instance {instance}: {e}")),
            }
        }
        *state = State::None;
        status(&self.config, "idle: no instance");
    }

    /// Destroys the worker once it has been idle long enough.
    async fn watch_idle(self: Arc<Keeper>) {
        let idle = Duration::from_secs_f64(self.config.idle_minutes * 60.0);
        loop {
            tokio::time::sleep(Duration::from_secs(10).min(idle)).await;
            let quiet = self.busy.load(Ordering::SeqCst) == 0 && self.last.lock().expect("not poisoned").elapsed() >= idle;
            if !quiet {
                continue;
            }
            // Not while a worker is being rented: that holds the lock.
            let Ok(mut state) = self.state.try_lock() else { continue };
            if matches!(*state, State::Up { .. }) && self.busy.load(Ordering::SeqCst) == 0 {
                log(&format!("no remote work for {} min", self.config.idle_minutes));
                self.destroy(&mut state).await;
            }
        }
    }
}

/// Destroys every instance carrying the keeper's label: left by a keeper
/// that died, or by a host that never came up. Failing that is logged:
/// the instances' own switches are the next line.
fn clean(config: &Config, vast: &Vast) {
    let found = match blocking(|| vast.instances()) {
        Ok(found) => found,
        Err(e) => return log(&format!("could not list instances: {e}")),
    };
    for instance in found.iter().filter(|instance| instance.label == config.label) {
        log(&format!("destroying instance {} from before ({})", instance.id, instance.status));
        if let Err(e) = blocking(|| vast.destroy(instance.id)) {
            log(&format!("could not destroy instance {}: {e}", instance.id));
        }
    }
}

async fn serve(config: Config, version: String) -> io::Result<()> {
    let state = config.state_dir();
    fs::create_dir_all(&state)?;
    // Only one keeper: the second cannot listen.
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", config.port))
        .await
        .map_err(|e| io::Error::new(e.kind(), format!("cannot listen on 127.0.0.1:{}: {e}", config.port)))?;
    fs::write(state.join("running"), format!("{version} {}\n", std::process::id()))?;
    log(&format!("keeper {version} serving on 127.0.0.1:{}", config.port));
    status(&config, "idle: no instance");
    let journal = fs::OpenOptions::new().create(true).append(true).open(state.join("journal")).ok();
    let keeper = Arc::new(Keeper {
        config: config.clone(),
        state: tokio::sync::Mutex::new(State::None),
        busy: Arc::new(AtomicUsize::new(0)),
        last: Arc::new(Mutex::new(Instant::now())),
        cleaned: tokio::sync::Mutex::new(false),
        journal: Mutex::new(journal),
    });
    // Instances a crashed keeper left behind go now, not at the first
    // remote call.
    {
        let keeper = keeper.clone();
        tokio::spawn(async move {
            if let Ok(vast) = Vast::new(&keeper.config.key_file()) {
                keeper.clean_once(&vast).await;
            }
        });
    }
    tokio::spawn(keeper.clone().watch_idle());
    tokio::spawn(proxy::serve(listener, keeper.clone()));
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
    log("stopping");
    // Not waiting for the state: a rental in progress holds it, and its
    // instance must go too. Everything with the label goes.
    match Vast::new(&config.key_file()) {
        Ok(vast) => clean(&config, &vast),
        Err(e) => log(&format!("could not destroy the instances: {e}")),
    }
    status(&config, "stopped");
    let _ = fs::remove_file(state_file(&config));
    Ok(())
}

fn state_file(config: &Config) -> PathBuf {
    config.state_dir().join("running")
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let config = cli.config;
    match cli.command {
        Commands::Serve { version } => serve(config, version).await,
        Commands::Status => {
            let vast = Vast::new(&config.key_file())?;
            if let Ok(line) = fs::read_to_string(config.state_dir().join("status")) {
                println!("keeper: {}", line.trim());
            }
            let all = blocking(|| vast.instances())?;
            let ours: Vec<_> = all.iter().filter(|instance| instance.label == config.label).collect();
            println!("{} instance(s) labelled {}, {} in the account", ours.len(), config.label, all.len());
            for instance in ours {
                println!("  {} {} {}", instance.id, instance.status, instance.message);
            }
            println!("credit: ${:.2}", blocking(|| vast.credit())?);
            Ok(())
        }
        Commands::Down => {
            let vast = Vast::new(&config.key_file())?;
            clean(&config, &vast);
            Ok(())
        }
        Commands::Offers => {
            let vast = Vast::new(&config.key_file())?;
            let wanted = vast::Wanted {
                gpu: &config.gpu,
                min_reliability: config.min_reliability,
                verified: config.verified,
                on_demand: config.on_demand,
                max_price: config.max_price,
                disk_gb: config.disk_gb,
                min_cpus: config.min_cpus,
                min_ram_gb: config.min_ram_gb,
                avoid: &config.avoid_countries,
            };
            for offer in worker::measure(blocking(|| vast.offers(&wanted))?, config.max_rtt_ms) {
                println!(
                    "{:>10} machine {:>7} ${:.3}/h reliability {:.3} driver {:<12} {:>8} {}",
                    offer.id,
                    offer.machine,
                    offer.price,
                    offer.reliability,
                    offer.driver,
                    offer.rtt_ms.map_or("?".to_string(), |rtt| format!("{rtt:.0} ms")),
                    offer.place
                );
            }
            Ok(())
        }
    }
}
