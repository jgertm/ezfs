//! Renting the GPU worker, reaching it, and giving it back.
//!
//! The worker is a vast.ai instance of the stock `ubuntu:24.04` image.
//! Its on-start script (`onstart.sh`) installs what Chrome needs on the
//! GPU and fetches the pinned NativeLink; over SSH the keeper then starts
//! NativeLink on the instance's loopback interface (`setup.sh`) and
//! forwards a local port to it. Nothing on the instance listens on a
//! public port but SSH.

use std::collections::BTreeMap;
use std::io;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use tokio::process::{Child, Command};

use crate::Config;
use crate::pool::{self, Backend, BoxFuture, Disk, Kind, Lease, Load, Probe, Settings};
use crate::vast::{Instance, Offer, Ssh, Vast, Wanted};

/// NativeLink, pinned: https://github.com/TraceMachina/nativelink/releases/tag/v1.9.0
/// The musl build is static, so it runs on any Linux.
pub const NATIVELINK_URL: &str =
    "https://github.com/TraceMachina/nativelink/releases/download/v1.9.0/nativelink-1.9.0-x86_64-unknown-linux-musl.tar.gz";
pub const NATIVELINK_SHA256: &str = "8ddf5f4de8c4488e8507c9f7b760a03f67902dbafea7a5bbaaac720e29e0be0f";
/// SSH connections to the worker, each with its own tunnel. One TCP
/// connection carries a window per round trip; several, more.
const TUNNELS: usize = 4;
/// The port NativeLink listens on, on the instance's loopback interface.
const NATIVELINK_PORT: u16 = 50051;
/// Docker Hub's Ubuntu 24.04. Its glibc is 2.39; Chrome's libraries want
/// 2.36 or later.
const IMAGE: &str = "ubuntu:24.04";

/// A rented worker with an open tunnel.
pub struct Worker {
    pub instance: u64,
    pub offer: Offer,
    pub ssh: Ssh,
    /// The local ends of the tunnels to NativeLink, one SSH connection
    /// each.
    pub ports: Vec<u16>,
    tunnels: Vec<Child>,
    pub since: Instant,
    /// How many actions it runs at a time, as setup.sh said.
    pub slots: Option<u32>,
    /// What the kit's scene page took on it.
    pub page: Page,
}

/// What the kit's scene page took on a machine from the start of Chrome
/// to its settled picture, ms: with no shader compiled before, and the
/// shortest of the runs after that one (kit/probe.sh).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    pub cold_ms: f64,
    pub warm_ms: f64,
}

impl Worker {
    /// Whether the tunnels are still up.
    pub fn alive(&mut self) -> bool {
        self.tunnels.iter_mut().all(|tunnel| matches!(tunnel.try_wait(), Ok(None)))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        for tunnel in &mut self.tunnels {
            let _ = tunnel.start_kill();
        }
    }
}

/// What load.sh said, as a `Load`: the GPU's readings as their mean use
/// and most memory, the CPU time spent between the two clock readings
/// as CPUs kept busy.
pub fn load_said(said: &str) -> Option<Load> {
    let numbers = |line: &str| line.split([' ', ',']).filter_map(|word| word.parse::<f64>().ok()).collect::<Vec<_>>();
    let gpu: Vec<Vec<f64>> = said.lines().filter(|line| line.contains(',')).map(numbers).collect();
    if gpu.is_empty() || gpu.iter().any(|reading| reading.len() != 2) {
        return None;
    }
    let cpu = numbers(said.lines().find(|line| line.starts_with("cpu "))?);
    let [used_before, used_after, at_before, at_after] = cpu[..] else { return None };
    if at_after <= at_before {
        return None;
    }
    Some(Load {
        busy: (used_after - used_before) * 1e3 / (at_after - at_before),
        gpu: gpu.iter().map(|reading| reading[0]).sum::<f64>() / gpu.len() as f64,
        gpu_mib: gpu.iter().map(|reading| reading[1]).fold(0.0, f64::max),
        host: said.lines().last()?.trim().parse().ok()?,
    })
}

/// The keeper's SSH key, made on first use. It never leaves `state`.
pub fn ssh_key(state: &Path) -> io::Result<(PathBuf, String)> {
    let key = state.join("ssh/id_ed25519");
    if !key.exists() {
        std::fs::create_dir_all(key.parent().expect("a directory"))?;
        let status = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "ezfs-gpu-worker", "-f"])
            .arg(&key)
            .status()?;
        if !status.success() {
            return Err(io::Error::other("ssh-keygen failed"));
        }
    }
    let public = std::fs::read_to_string(key.with_extension("pub"))?;
    Ok((key, public))
}

fn ssh_command(config: &Config, key: &Path, ssh: &Ssh) -> Command {
    let mut command = Command::new("ssh");
    command
        .arg("-i")
        .arg(key)
        .args(["-o", "IdentitiesOnly=yes", "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=accept-new"])
        .arg("-o")
        .arg(format!("UserKnownHostsFile={}", config.state_dir().join("ssh/known_hosts").display()))
        .args(["-o", "ConnectTimeout=15", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=4"])
        .args(["-p", &ssh.port.to_string()])
        .arg(format!("root@{}", ssh.host))
        .stdin(Stdio::null())
        .kill_on_drop(true);
    command
}

/// Runs `script` on the instance; its output, or why it failed.
async fn run(config: &Config, key: &Path, ssh: &Ssh, script: &str) -> io::Result<String> {
    let mut command = ssh_command(config, key, ssh);
    command.arg(script).stdout(Stdio::piped()).stderr(Stdio::piped());
    let output = tokio::time::timeout(Duration::from_secs(120), command.output())
        .await
        .map_err(|_| io::Error::other("ssh: no answer in two minutes"))??;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(io::Error::other(format!(
            "ssh: {}{}",
            String::from_utf8_lossy(&output.stdout).trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

fn onstart(config: &Config) -> String {
    include_str!("onstart.sh")
        .replace("@DEADMAN@", &(config.deadman_minutes * 60).to_string())
        .replace("@NATIVELINK_URL@", NATIVELINK_URL)
        .replace("@NATIVELINK_SHA256@", NATIVELINK_SHA256)
}

/// What one action on the worker takes at most, threads: a test, its
/// server and two Chromes at once. Measured at 190 on the worker, two
/// Chromes of 79 threads each given 8 CPUs, the server 22 and the test;
/// a scene, one Chrome, at about 105. README, "The GPU worker".
const ACTION_THREADS: u32 = 220;
/// What the container takes besides the actions and NativeLink's two
/// thread pools, which setup.sh adds by the CPUs: NativeLink's own
/// threads (about 15), sshd, the dead man's switch and the keeper's
/// shells (about 20), measured.
const RESERVED_THREADS: u32 = 40;

/// What the worker's disk holds besides NativeLink's store, GB: the
/// image and what onstart.sh installs (3), the actions' work directories,
/// whose inputs are hard links into the store but whose outputs and
/// Chrome profiles are not (a gallery batch's was 4 GB), Chrome's and the
/// driver's caches in /var/cache/ezfs (1), NativeLink's temp_path
/// for uploads in flight (2), and a floor of free space (2, `--disk-floor-gb`).
pub const DISK_RESERVED_GB: u32 = 12;

/// The least store worth renting a disk for, GB: a build of the page and
/// its tiles is about 2.
const LEAST_STORE_GB: u32 = 5;

/// NativeLink stores executable copies beside the content store. The disk limit must allow space for both.
/// The executable copies have mode 0555. NativeLink removes them with their blobs but excludes them from `max_bytes`.
/// See `EXECUTABLE_DIR_SUFFIX` in NativeLink v1.9.0, `nativelink-store/src/filesystem_store.rs`.
pub fn store_bytes(disk_gb: u32) -> Result<u64, String> {
    let left = disk_gb.saturating_sub(DISK_RESERVED_GB) / 2;
    if left < LEAST_STORE_GB {
        return Err(format!(
            "a disk of {disk_gb} GB leaves NativeLink's store {left} GB, and its twin cas.exec as much: \
             rent at least {} GB (--disk-gb)",
            DISK_RESERVED_GB + 2 * LEAST_STORE_GB
        ));
    }
    Ok(u64::from(left) * 1_000_000_000)
}

pub(crate) fn setup(settings: &Settings, disk_gb: u32) -> Result<String, String> {
    let config = include_str!("nativelink.json5")
        .replace("@MAX_ACTION_TIMEOUT@", &settings.max_action.as_secs().to_string())
        .replace("@STORE_BYTES@", &store_bytes(disk_gb)?.to_string())
        .replace("@POOL@", settings.kind.name());
    Ok(include_str!("setup.sh")
        .replace("@CONFIG@", &config)
        .replace("@ACTION@", &ACTION_THREADS.to_string())
        .replace("@RESERVED@", &RESERVED_THREADS.to_string())
        .replace("@MIN_INFLIGHT@", &settings.min_inflight.to_string())
        .replace("@MAX_INFLIGHT@", &settings.max_inflight.to_string()))
}

/// The label of this keeper's instances in a pool: the keeper's label,
/// the pool and the keeper's process, so that a keeper starting while
/// another finishes its work leaves the other's instances alone.
pub fn label(config: &Config, kind: Kind) -> String {
    format!("{}:{}:{}", config.label, kind.name(), std::process::id())
}

/// Recognize these instance labels when checking ownership. Remove an instance only after its keeper has stopped.
pub const FORMER_LABELS: [&str; 1] = ["flightsim-gpu-worker"];

/// Whose an instance is, by its label: `None` if not a keeper's,
/// `Some(None)` if a keeper's from before labels named their keeper,
/// else the keeper's process.
pub fn owner(config: &Config, label: &str) -> Option<Option<u32>> {
    std::iter::once(config.label.as_str()).chain(FORMER_LABELS).find_map(|ours| {
        if label == ours {
            return Some(None);
        }
        let rest = label.strip_prefix(ours)?.strip_prefix(':')?;
        let (_pool, pid) = rest.split_once(':')?;
        Some(pid.parse().ok())
    })
}

/// Whether `pid` is a keeper serving.
fn keeper_alive(pid: u32) -> bool {
    std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|line| {
        let line = String::from_utf8_lossy(&line);
        line.contains("keeper") && line.contains("serve")
    })
}

/// Which instances `clean` destroys.
#[derive(Clone, Copy, PartialEq)]
pub enum Clean {
    /// Every keeper's: `keeper down`.
    All,
    /// Those whose keeper is gone: at start.
    Stale,
    /// This keeper's: when it stops.
    Mine,
}

/// Destroys the keeper's instances `which` says. Failing is logged: the
/// instances' own switches are the next line.
pub fn clean(config: &Config, vast: &Vast, which: Clean) {
    let found = match blocking(|| vast.instances()) {
        Ok(found) => found,
        Err(e) => return crate::log(&format!("could not list instances: {e}")),
    };
    let me = std::process::id();
    for instance in found {
        let Some(owner) = owner(config, &instance.label) else { continue };
        let destroy = match which {
            Clean::All => true,
            Clean::Mine => owner == Some(me),
            Clean::Stale => owner.is_none_or(|pid| pid != me && !keeper_alive(pid)),
        };
        if !destroy {
            continue;
        }
        crate::log(&format!("destroying instance {} {} ({})", instance.id, instance.label, instance.status));
        if let Err(e) = blocking(|| vast.destroy(instance.id)) {
            crate::log(&format!("could not destroy instance {}: {e}", instance.id));
        }
    }
}

/// What the worker's container says of its threads: the limit, how many
/// there were at most where the kernel counts that (`pids.peak`; "not
/// counted" where it does not, as Linux 5.15 does not), and how many times a thread or
/// process could not be started for the limit (`pids.events`).
pub async fn threads(config: &Config, worker: &Worker) -> io::Result<String> {
    let (key, _) = ssh_key(&config.state_dir())?;
    let said = run(
        config,
        &key,
        &worker.ssh,
        "cd /sys/fs/cgroup; [ -e pids.max ] || cd pids; echo \"threads: $(cat pids.peak 2>/dev/null || echo not counted) at most of $(cat pids.max) allowed; \
         the limit was hit $(sed -n 's/^max //p' pids.events) times\"",
    )
    .await?;
    Ok(said.trim().to_string())
}

fn free_port() -> io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// How fast the machine takes data from here, MB/s: 64 MB of noise,
/// which nothing compresses, through four SSH connections at once, as the
/// first upload goes. What vast.ai lists for a machine's bandwidth is no
/// guide: one listed at 572 Mbit/s took 40.
async fn upload_rate(config: &Config, key: &Path, ssh: &Ssh) -> io::Result<f64> {
    use tokio::io::AsyncWriteExt;
    const EACH: usize = 16 << 20;
    // Noise from a small generator: xorshift, seeded from the clock.
    let mut state = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64 | 1;
    let noise: Vec<u8> = (0..EACH / 8)
        .flat_map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()
        })
        .collect();
    let noise = std::sync::Arc::new(noise);
    let started = Instant::now();
    let mut sends = Vec::new();
    for _ in 0..4 {
        let mut command = ssh_command(config, key, ssh);
        command.arg("cat > /dev/null").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = command.spawn()?;
        let mut stdin = child.stdin.take().expect("piped");
        let noise = noise.clone();
        sends.push(tokio::spawn(async move {
            stdin.write_all(&noise).await?;
            drop(stdin);
            child.wait().await
        }));
    }
    let all = async {
        for send in sends {
            send.await.map_err(io::Error::other)??;
        }
        io::Result::Ok(())
    };
    // Slower than a fifth of the least wanted is no better than nothing.
    let limit = Duration::from_secs_f64((4 * EACH) as f64 / 1e6 / (config.min_upload_mb_per_s / 5.0).max(0.1));
    match tokio::time::timeout(limit, all).await {
        Ok(result) => {
            result?;
            Ok((4 * EACH) as f64 / 1e6 / started.elapsed().as_secs_f64())
        }
        Err(_) => Ok((4 * EACH) as f64 / 1e6 / limit.as_secs_f64()),
    }
}

/// Opens the tunnel: a local port to NativeLink on the instance. The
/// same session keeps the dead man's switch from firing.
async fn tunnel(config: &Config, key: &Path, ssh: &Ssh) -> io::Result<(Child, u16)> {
    let port = free_port()?;
    let mut command = ssh_command(config, key, ssh);
    command
        .args(["-o", "ExitOnForwardFailure=yes", "-L"])
        .arg(format!("127.0.0.1:{port}:127.0.0.1:{NATIVELINK_PORT}"))
        .arg("while touch /run/ezfs/heartbeat; do sleep 30; done")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let child = command.spawn()?;
    Ok((child, port))
}

/// Fails once `deadline` has passed, and otherwise waits a few seconds
/// before the next look.
async fn wait(deadline: Instant, what: &str) -> io::Result<()> {
    if Instant::now() > deadline {
        return Err(io::Error::other(format!("{what}: not done by the deadline")));
    }
    tokio::time::sleep(Duration::from_secs(5)).await;
    Ok(())
}

/// Brings one rented instance up to a worker, by `deadline`.
async fn start(config: &Config, settings: &Settings, vast: &Vast, instance: u64, offer: &Offer, deadline: Instant) -> io::Result<Worker> {
    let (key, public) = ssh_key(&config.state_dir())?;
    let started = Instant::now();
    blocking(|| vast.attach_key(instance, &public))?;
    let ssh = loop {
        let shown: Instance = blocking(|| vast.show(instance))?;
        if ["exited", "offline", "unknown"].contains(&shown.status.as_str()) {
            return Err(io::Error::other(format!("the instance is {}: {}", shown.status, shown.message)));
        }
        if let Some(ssh) = shown.ssh.filter(|_| shown.status == "running") {
            break ssh;
        }
        wait(deadline, "waiting for the instance to run").await?;
    };
    crate::log(&format!("  running after {:.0} s, SSH at {}:{}", started.elapsed().as_secs_f64(), ssh.host, ssh.port));
    loop {
        // SSH may not answer yet, or the directory not be there yet.
        if let Ok(answer) = run(config, &key, &ssh, "cat /run/ezfs/failed 2>/dev/null || ls /run/ezfs").await {
            if answer.lines().any(|line| line == "ready") {
                break;
            }
            if !answer.contains("heartbeat") && !answer.trim().is_empty() {
                return Err(io::Error::other(format!("the on-start script failed: {}", answer.trim())));
            }
        }
        wait(deadline, "waiting for the on-start script").await?;
    }
    crate::log(&format!("  set up after {:.0} s", started.elapsed().as_secs_f64()));
    let rate = upload_rate(config, &key, &ssh).await?;
    crate::log(&format!("  takes uploads at {rate:.0} MB/s"));
    if rate < config.min_upload_mb_per_s {
        return Err(io::Error::other(format!(
            "takes uploads at {rate:.1} MB/s, less than --min-upload-mb-per-s {}",
            config.min_upload_mb_per_s
        )));
    }
    let said = run(config, &key, &ssh, &setup(settings, config.disk_gb).map_err(io::Error::other)?).await?;
    crate::log(&format!("  {}", said.trim()));
    // What the host really gives, for the next choice among offers.
    let slots = slots_said(&said);
    let page = page_time(config, &key, &ssh).await?;
    if let Some(slots) = slots {
        remember_host(config, offer.machine, slots, page, &offer.cpu);
    }
    // A host that takes too long over the page is turned down: every
    // action on it would take as much longer.
    if page.warm_ms > config.max_page_ms {
        return Err(io::Error::other(format!(
            "the page takes {:.1} s ({:.1} s with no shader compiled), more than --max-page-ms {}",
            page.warm_ms / 1000.0,
            page.cold_ms / 1000.0,
            config.max_page_ms
        )));
    }
    let (mut tunnels, mut ports) = (Vec::new(), Vec::new());
    for _ in 0..TUNNELS {
        let (child, port) = tunnel(config, &key, &ssh).await?;
        tunnels.push(child);
        ports.push(port);
    }
    let mut worker = Worker { instance, offer: offer.clone(), ssh, ports, tunnels, since: Instant::now(), slots, page };
    loop {
        if !worker.alive() {
            return Err(io::Error::other("an SSH tunnel closed"));
        }
        let mut all = true;
        for &port in &worker.ports {
            all &= crate::proxy::answers(port).await;
        }
        if all {
            break;
        }
        wait(deadline, "waiting for NativeLink").await?;
    }
    crate::log(&format!("  NativeLink answers after {:.0} s", started.elapsed().as_secs_f64()));
    Ok(worker)
}

/// Round trip to `ip`, ms: the quicker of an ICMP echo and a TCP
/// handshake with port 22, where the machine's own SSH usually answers,
/// or refuses, at once. `None` if neither answers within a second.
fn round_trip(ip: &str) -> Option<f64> {
    let tcp = std::net::SocketAddr::new(ip.parse().ok()?, 22);
    let started = Instant::now();
    let by_tcp = match std::net::TcpStream::connect_timeout(&tcp, Duration::from_secs(1)) {
        Ok(_) => Some(started.elapsed()),
        Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => Some(started.elapsed()),
        Err(_) => None,
    };
    let by_ping = std::process::Command::new("ping")
        .args(["-c", "2", "-W", "1", "-q", ip])
        .output()
        .ok()
        .and_then(|output| {
            let text = String::from_utf8_lossy(&output.stdout).into_owned();
            // rtt min/avg/max/mdev = 12.0/12.1/12.2/0.1 ms
            let numbers = text.lines().find(|line| line.contains("min/avg"))?.split('=').nth(1)?.trim().to_string();
            numbers.split('/').next()?.parse::<f64>().ok()
        });
    let by_tcp = by_tcp.map(|elapsed| elapsed.as_secs_f64() * 1000.0);
    match (by_tcp, by_ping) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// Measures the round trip to every offer, all at once, and puts them in
/// the order to try: among those within `max_rtt_ms` the one that does
/// the most work at once first (`work`), the cheaper of two that do the
/// same; then the ones that could not be measured, likewise; those
/// measured further away are dropped. Every offer is within the price
/// limit already (`Wanted::max_price`): the builds wait for the worker
/// more than for anything else, and a host of twice the CPUs costs a
/// cent or two an hour more. Where a machine is matters more
/// than vast.ai says: the first upload is 1.5 GB in 56,000 files, and
/// each connection carries a window per round trip. (Its country labels
/// are not to be trusted either: "China" answered in 12 ms from the US.)
pub fn measure(offers: Vec<Offer>, max_rtt_ms: f64, known: &Known) -> Vec<Offer> {
    let mut offers: Vec<Offer> = std::thread::scope(|scope| {
        let handles: Vec<_> = offers
            .into_iter()
            .map(|offer| scope.spawn(move || Offer { rtt_ms: round_trip(&offer.ip), ..offer }))
            .collect();
        handles.into_iter().filter_map(|handle| handle.join().ok()).collect()
    });
    offers.retain(|offer| offer.rtt_ms.is_none_or(|rtt| rtt <= max_rtt_ms));
    let order = |offer: &Offer| (offer.rtt_ms.is_none(), -work(offer, known), offer.price);
    offers.sort_by(|a, b| order(a).partial_cmp(&order(b)).expect("prices are numbers"));
    offers
}

/// The CPUs an action has (setup.sh).
const CPUS_AN_ACTION: f64 = 3.0;
const REFERENCE_GHZ: f64 = 3.0;

/// How many actions an offer's machine runs at once. A machine rented
/// before gives what its setup.sh said then (`known`). Another machine
/// gives what setup.sh would work out, an action for every three CPUs
/// and for every 220 threads of the container's limit beside the 560
/// the rest takes, at most twelve; and no more than one for every
/// 2 GiB of the GPU's memory, about what an action says it holds
/// (gallery/renderer.bzl, `gpu_properties`).
/// That limit is not in the offer; the hosts rented so far allowed 256
/// threads for each CPU but one (1,280 on 6 CPUs, 1,792 on 8, 2,560 on
/// 11, 3,328 on 14, 4,352 on 18).
pub fn slots(offer: &Offer, known: &Known) -> f64 {
    match known.get(&offer.machine) {
        Some(&(slots, _)) => f64::from(slots.max(1)),
        None => {
            let threads = (256.0 * (offer.cpus - 1.0) - 560.0) / 220.0;
            (offer.cpus / CPUS_AN_ACTION).min(offer.gpu_mib / 2048.0).min(threads).floor().clamp(0.0, 12.0)
        }
    }
}

/// What the kit's scene page takes on the reference, ms (`Page::warm_ms`):
/// a host on which the tests hold their budgets, a Ryzen 5 3600 with an
/// RTX 3070, which took 4.5 to 4.7 s, and 6.5 s with no shader compiled.
pub const REFERENCE_PAGE_MS: f64 = 4500.0;

/// Where the kit is unpacked on a machine.
const KIT: &str = "/opt/ezfs-kit";

/// Times the kit's scene page on a machine: the kit unpacked there, and
/// its script run (kit/probe.sh), which starts the page three times.
/// A page that does not settle, or draws in software, is an error, and
/// the machine is turned down.
async fn page_time(config: &Config, key: &Path, ssh: &Ssh) -> io::Result<Page> {
    let kit = config.kit.as_ref().ok_or_else(|| io::Error::other("no --kit: the page is not timed, and no machine is taken untimed"))?;
    let file = std::fs::File::open(kit).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", kit.display())))?;
    let mb = file.metadata()?.len() as f64 / 1e6;
    let started = Instant::now();
    let mut command = ssh_command(config, key, ssh);
    command.arg(format!("rm -rf {KIT} && mkdir -p {KIT} && tar xzf - -C {KIT}")).stdin(Stdio::from(file)).stdout(Stdio::null()).stderr(Stdio::piped());
    // At the slowest upload taken, and as long again to unpack.
    let limit = Duration::from_secs_f64(30.0 + 2.0 * mb / config.min_upload_mb_per_s.max(0.1));
    let output = tokio::time::timeout(limit, command.output())
        .await
        .map_err(|_| io::Error::other(format!("the kit of {mb:.0} MB was not unpacked in {:.0} s", limit.as_secs_f64())))??;
    if !output.status.success() {
        return Err(io::Error::other(format!("the kit was not unpacked: {}", String::from_utf8_lossy(&output.stderr).trim())));
    }
    crate::log(&format!("  the kit of {mb:.0} MB unpacked after {:.0} s", started.elapsed().as_secs_f64()));
    let started = Instant::now();
    let said = run(config, key, ssh, &format!("sh {KIT}/probe.sh")).await.map_err(|e| io::Error::other(format!("the page was not timed: {e}")))?;
    let (page, adapter) = page_said(&said).ok_or_else(|| io::Error::other(format!("the page was not timed: {}", said.trim())))?;
    crate::log(&format!("  {}, after {:.0} s", said.trim().replace('\n', "; "), started.elapsed().as_secs_f64()));
    let lower = adapter.to_lowercase();
    if ["swiftshader", "llvmpipe", "lavapipe"].iter().any(|software| lower.contains(software)) {
        return Err(io::Error::other(format!("Chrome draws in software there: {adapter}")));
    }
    Ok(page)
}

/// The page's times and what drew it, in what kit/probe.sh says at its
/// end: "page: cold 6599 ms, warm 4529 ms, on nvidia ampere".
pub fn page_said(said: &str) -> Option<(Page, String)> {
    let line = said.lines().rev().find_map(|line| line.trim().strip_prefix("page: cold "))?;
    let (cold, rest) = line.split_once(" ms, warm ")?;
    let (warm, adapter) = rest.split_once(" ms, on ")?;
    Some((Page { cold_ms: cold.parse().ok()?, warm_ms: warm.parse().ok()? }, adapter.trim().to_string()))
}

/// The actions an offer's machine runs at once, each in the time it
/// takes on the reference. A machine rented before gives its slots by
/// what the kit's page took on it then against the reference: measured,
/// and what the tests' times follow. Another machine gives an estimate:
/// its slots by its CPU's clock against the reference's. The clock is
/// all an offer says of a CPU's speed, and the highest it reaches at
/// that: a host of 3.6 GHz did its work at 2 GHz, four times slower
/// than the reference. One that says none counts as the reference.
pub fn work(offer: &Offer, known: &Known) -> f64 {
    if let Some(&(_, Some(page))) = known.get(&offer.machine) {
        return slots(offer, known) * REFERENCE_PAGE_MS / page.warm_ms.max(1.0);
    }
    let speed = if offer.ghz > 0.0 { (offer.ghz / REFERENCE_GHZ).clamp(0.5, 1.5) } else { 1.0 };
    slots(offer, known) * speed
}

/// The number of actions at a time in what setup.sh says at its end:
/// "NativeLink, 8 actions at a time, on ...".
pub fn slots_said(said: &str) -> Option<u32> {
    said.lines().rev().find_map(|line| line.trim().strip_prefix("NativeLink, ")?.split_whitespace().next()?.parse().ok())
}

/// What the machines rented in the last week gave: the actions at a
/// time and what the kit's page took.
pub type Known = BTreeMap<u64, (u32, Option<Page>)>;

/// `Known`, from `hosts` in the state directory: a line
/// `<machine> <unix time> <slots> <warm ms> <cold ms> <CPU>` for each rental,
/// the last of a machine's lines its numbers.
pub fn known_hosts(config: &Config) -> Known {
    let text = std::fs::read_to_string(config.state_dir().join("hosts")).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let machine = words.next()?.parse().ok()?;
            let when: u64 = words.next()?.parse().ok()?;
            let slots = words.next()?.parse().ok()?;
            let mut ms = || words.next().and_then(|ms| ms.parse::<f64>().ok());
            let page = ms().zip(ms()).map(|(warm_ms, cold_ms)| Page { cold_ms, warm_ms });
            (now().saturating_sub(when) < REMEMBERED.as_secs()).then_some((machine, (slots, page)))
        })
        .collect()
}

/// The CPUs whose machines all took longer over the kit's page than
/// `--max-page-ms`, of those timed in the last week: by the name an
/// offer gives, the rest of a line of `hosts` after its numbers.
pub fn slow_cpus(config: &Config) -> std::collections::BTreeSet<String> {
    let text = std::fs::read_to_string(config.state_dir().join("hosts")).unwrap_or_default();
    slow_cpus_of(&text, config.max_page_ms, now())
}

pub fn slow_cpus_of(hosts: &str, max_page_ms: f64, now: u64) -> std::collections::BTreeSet<String> {
    let mut fastest: BTreeMap<String, f64> = BTreeMap::new();
    for line in hosts.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (Some(when), Some(warm)) = (words.get(1).and_then(|w| w.parse::<u64>().ok()), words.get(3).and_then(|w| w.parse::<f64>().ok())) else { continue };
        let cpu = words.get(5..).unwrap_or_default().join(" ");
        if cpu.is_empty() || now.saturating_sub(when) >= REMEMBERED.as_secs() {
            continue;
        }
        let known = fastest.entry(cpu).or_insert(f64::INFINITY);
        *known = known.min(warm);
    }
    fastest.into_iter().filter(|&(_, warm)| warm > max_page_ms).map(|(cpu, _)| cpu).collect()
}

fn remember_host(config: &Config, machine: u64, slots: u32, page: Page, cpu: &str) {
    use std::io::Write;
    let file = std::fs::OpenOptions::new().create(true).append(true).open(config.state_dir().join("hosts"));
    if let Ok(mut file) = file {
        let _ = writeln!(file, "{machine} {} {slots} {:.0} {:.0} {}", now(), page.warm_ms, page.cold_ms, cpu.split_whitespace().collect::<Vec<_>>().join(" "));
    }
}

/// Applies a pool's driver branch to offers in the order to try: with
/// `require_driver`, only offers of the branch are left; otherwise they
/// go first, in the same order among themselves.
pub fn by_driver(mut offers: Vec<Offer>, settings: &Settings) -> Vec<Offer> {
    if let Some(branch) = &settings.driver {
        if settings.require_driver {
            offers.retain(|offer| pool::of_branch(&offer.driver, branch));
        } else {
            offers.sort_by_key(|offer| !pool::of_branch(&offer.driver, branch));
        }
    }
    offers
}

pub fn wanted<'a>(config: &'a Config, settings: &'a Settings) -> Wanted<'a> {
    Wanted {
        gpu: &settings.gpu,
        min_reliability: config.min_reliability,
        verified: config.verified,
        on_demand: config.on_demand,
        max_price: config.max_price,
        disk_gb: config.disk_gb,
        min_cpus: config.min_cpus,
        min_ram_gb: config.min_ram_gb,
        avoid: &config.avoid_countries,
    }
}

/// How long a machine that was turned down stays turned down.
const REMEMBERED: Duration = Duration::from_secs(7 * 24 * 3600);

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// The machines turned down in the last week, from `rejected` in the
/// state directory: a line `<machine> <unix time> <why>` for each. A host
/// that was slow or never came up is likely to be so again.
fn rejected(config: &Config) -> Vec<u64> {
    let text = std::fs::read_to_string(config.state_dir().join("rejected")).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let machine = words.next()?.parse().ok()?;
            let when: u64 = words.next()?.parse().ok()?;
            (now().saturating_sub(when) < REMEMBERED.as_secs()).then_some(machine)
        })
        .collect()
}

fn reject(config: &Config, machine: u64, why: &str) {
    use std::io::Write;
    let file = std::fs::OpenOptions::new().create(true).append(true).open(config.state_dir().join("rejected"));
    if let Ok(mut file) = file {
        let _ = writeln!(file, "{machine} {} {}", now(), why.replace('\n', " "));
    }
}

pub fn blocking<T>(work: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    // The vast.ai client is blocking: curl, a request at a time.
    tokio::task::block_in_place(work)
}

/// Rents a worker: the cheapest acceptable offer, and the next one if a
/// host does not come up in time, `config.attempts` times. Every
/// instance that does not become the worker is destroyed.
pub async fn rent(config: &Config, settings: &Settings, vast: &Vast) -> Result<Worker, String> {
    // A disk too small for the store is refused before anything is rented.
    store_bytes(config.disk_gb)?;
    let wanted = wanted(config, settings);
    let label = label(config, settings.kind);
    let mut tried = rejected(config);
    let mut why = Vec::new();
    for attempt in 1..=config.attempts {
        let offers = blocking(|| vast.offers(&wanted)).map_err(|e| format!("looking for offers: {e}"))?;
        let known = known_hosts(config);
        let offers = blocking(|| Ok(measure(offers, config.max_rtt_ms, &known))).expect("measuring does not fail");
        let offers = by_driver(offers, settings);
        // Nor a machine whose CPU took too long over the page on every
        // machine that had it: five machines of one CPU in one place
        // were each rented, timed and turned down for the same 7.4 s.
        let slow = slow_cpus(config);
        let Some(offer) = offers.into_iter().find(|offer| !tried.contains(&offer.machine) && !slow.contains(&offer.cpu.split_whitespace().collect::<Vec<_>>().join(" "))) else {
            why.push(format!(
                "no {} offer is left that is verified, at most ${:.3}/h, at least {} reliable and at most {} ms away{}",
                settings.gpu,
                config.max_price,
                config.min_reliability,
                config.max_rtt_ms,
                match (&settings.driver, settings.require_driver) {
                    (Some(branch), true) => format!(", with driver {branch}"),
                    _ => String::new(),
                }
            ));
            break;
        };
        tried.push(offer.machine);
        if crate::stopping() {
            return Err("the keeper is stopping".into());
        }
        crate::log(&format!(
            "{}: renting {} on machine {} in {} ({}), {}, ${:.3}/h, {:.0} CPUs, reliability {:.3}, driver {} (attempt {attempt})",
            settings.kind.name(),
            settings.gpu,
            offer.machine,
            offer.place,
            offer.ip,
            offer.rtt_ms.map_or("round trip unknown".to_string(), |rtt| format!("{rtt:.0} ms away")),
            offer.price,
            offer.cpus,
            offer.reliability,
            offer.driver
        ));
        let bid = (!config.on_demand).then_some(config.max_price);
        let onstart = onstart(config);
        let instance = match blocking(|| vast.create(&offer, IMAGE, &label, config.disk_gb, &onstart, bid)) {
            Ok(instance) => instance,
            Err(e) => {
                why.push(format!("offer {}: {e}", offer.id));
                continue;
            }
        };
        // Stopping began while it was being rented: the keeper's last
        // clean may already have run.
        if crate::stopping() {
            let _ = blocking(|| vast.destroy(instance));
            return Err("the keeper is stopping".into());
        }
        let deadline = Instant::now() + Duration::from_secs(config.start_deadline);
        match start(config, settings, vast, instance, &offer, deadline).await {
            Ok(worker) => return Ok(worker),
            Err(e) => {
                crate::log(&format!("  instance {instance} on machine {}: {e}; destroying it", offer.machine));
                why.push(format!("machine {}: {e}", offer.machine));
                reject(config, offer.machine, &e.to_string());
                if let Err(e) = blocking(|| vast.destroy(instance)) {
                    crate::log(&format!("  could not destroy instance {instance}: {e}"));
                }
            }
        }
    }
    Err(why.join("; "))
}

/// Workers from vast.ai.
pub struct VastBackend {
    config: Config,
    /// Whether instances of keepers that are gone have been destroyed:
    /// the first rental waits for that.
    cleaned: tokio::sync::Mutex<bool>,
}

impl VastBackend {
    pub fn new(config: Config) -> VastBackend {
        VastBackend { config, cleaned: tokio::sync::Mutex::new(false) }
    }

    /// Destroys the instances of keepers that are gone, once.
    pub async fn clean_once(&self) {
        let mut cleaned = self.cleaned.lock().await;
        if !*cleaned {
            if let Ok(vast) = Vast::new(&self.config.key_file()) {
                clean(&self.config, &vast, Clean::Stale);
            }
            *cleaned = true;
        }
    }
}

impl Backend for VastBackend {
    fn rent<'a>(&'a self, settings: &'a Settings) -> BoxFuture<'a, Result<Box<dyn Lease>, String>> {
        Box::pin(async move {
            let vast = Vast::new(&self.config.key_file()).map_err(|e| e.to_string())?;
            self.clean_once().await;
            let worker = rent(&self.config, settings, &vast).await?;
            Ok(Box::new(VastLease { worker, config: self.config.clone() }) as Box<dyn Lease>)
        })
    }
}

struct VastLease {
    worker: Worker,
    config: Config,
}

impl Lease for VastLease {
    fn instance(&self) -> u64 {
        self.worker.instance
    }

    fn price(&self) -> f64 {
        self.worker.offer.price
    }

    fn describe(&self) -> String {
        let worker = &self.worker;
        format!(
            "instance {} on machine {} in {}, {} actions at a time, the page in {:.1} s ({:.1} s with no shader compiled), ${:.3}/h, {} with {:.0} MiB, driver {}, {:.0} CPUs of {}, SSH at {}:{}",
            worker.instance,
            worker.offer.machine,
            worker.offer.place,
            worker.slots.map_or("?".to_string(), |slots| slots.to_string()),
            worker.page.warm_ms / 1000.0,
            worker.page.cold_ms / 1000.0,
            worker.offer.price,
            worker.offer.gpu,
            worker.offer.gpu_mib,
            worker.offer.driver,
            worker.offer.cpus,
            worker.offer.cpu,
            worker.ssh.host,
            worker.ssh.port
        )
    }

    fn since(&self) -> Instant {
        self.worker.since
    }

    fn ports(&self) -> Vec<u16> {
        self.worker.ports.clone()
    }

    fn alive(&mut self) -> bool {
        self.worker.alive()
    }

    fn probe(&self) -> BoxFuture<'_, io::Result<Probe>> {
        Box::pin(async move {
            let (key, _) = ssh_key(&self.config.state_dir())?;
            // NativeLink runs each action in a directory of its own under
            // its work directory, and removes it when the action is done.
            let said = run(
                &self.config,
                &key,
                &self.worker.ssh,
                "ls /root/nativelink/work 2>/dev/null | wc -l; pgrep -x nativelink >/dev/null && echo up || echo down; \
                 tail -n 3 /var/log/nativelink.log 2>/dev/null | tr '\\n' ' ' | cut -c1-600",
            )
            .await?;
            let mut lines = said.lines();
            let running = lines.next().and_then(|line| line.trim().parse().ok()).ok_or_else(|| io::Error::other(format!("the worker said {said:?}")))?;
            let nativelink = lines.next() == Some("up");
            Ok(Probe { running, nativelink, said: lines.next().unwrap_or("").trim().to_string() })
        })
    }

    fn disk(&self) -> BoxFuture<'_, io::Result<Option<Disk>>> {
        Box::pin(async move {
            let (key, _) = ssh_key(&self.config.state_dir())?;
            let said = run(&self.config, &key, &self.worker.ssh, "df -B1 --output=avail,size /root/nativelink | tail -n 1").await?;
            let numbers: Vec<u64> = said.split_whitespace().filter_map(|word| word.parse().ok()).collect();
            match numbers[..] {
                [free, total] => Ok(Some(Disk { free, total })),
                _ => Err(io::Error::other(format!("df said {said:?}"))),
            }
        })
    }

    fn load(&self) -> BoxFuture<'static, io::Result<Option<Load>>> {
        let (config, ssh) = (self.config.clone(), self.worker.ssh.clone());
        Box::pin(async move {
            let (key, _) = ssh_key(&config.state_dir())?;
            let said = run(&config, &key, &ssh, include_str!("load.sh")).await?;
            load_said(&said).map(Some).ok_or_else(|| io::Error::other(format!("the worker said {said:?}")))
        })
    }

    fn destroy<'a>(&'a mut self, why: Option<&'a str>) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let instance = self.worker.instance;
            match threads(&self.config, &self.worker).await {
                Ok(said) => crate::log(&format!("  {said}")),
                Err(e) => crate::log(&format!("  threads: could not ask: {e}")),
            }
            if let Some(why) = why {
                reject(&self.config, self.worker.offer.machine, why);
            }
            match blocking(|| Vast::new(&self.config.key_file()).and_then(|vast| vast.destroy(instance))) {
                Ok(()) => crate::log(&format!("destroyed instance {instance}")),
                Err(e) => crate::log(&format!("could not destroy instance {instance}: {e}")),
            }
            // The tunnels go with the worker.
            for tunnel in &mut self.worker.tunnels {
                let _ = tunnel.start_kill();
            }
        })
    }
}
