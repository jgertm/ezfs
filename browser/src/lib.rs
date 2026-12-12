//! Drives the pinned headless Chrome over the DevTools protocol.
//!
//! Chrome and every library it links against come from the `chrome`
//! module, so this works on a machine with no browser or display. It
//! draws with one of two renderers (`Renderer`): SwiftShader, a
//! software Vulkan shipped inside Chrome, on any machine, the real
//! WebGPU implementation drawn slowly on the CPU; or the machine's GPU,
//! on the GPU worker that the gallery rents (README, "Testing in a
//! browser").
//!
//! The protocol is JSON over a WebSocket:
//! https://chromedevtools.github.io/devtools-protocol/

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader};
use std::net::TcpStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use base64::Engine;
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

#[cfg(target_os = "linux")]
pub mod firefox;
pub mod mac;
#[cfg(target_os = "linux")]
mod strain;

#[cfg(target_os = "linux")]
pub use firefox::Firefox;

/// A page open in a browser: what a test that runs in more than one
/// browser engine asks of it (app/tests/engines.rs).
pub trait Page {
    /// The browser's name: "Chrome", "Firefox".
    fn browser(&self) -> &'static str;
    /// Starts loading `url` in the page.
    fn open(&mut self, url: &str) -> io::Result<()>;
    /// The value of a JavaScript expression in the page, as JSON. A
    /// promise is awaited.
    fn evaluate(&mut self, expression: &str) -> io::Result<Value>;
    /// Presses or releases a key, by its `KeyboardEvent.code`.
    fn key(&mut self, code: &str, down: bool) -> io::Result<()>;
    /// The page as it is drawn now, as a PNG file.
    fn screenshot(&mut self) -> io::Result<Vec<u8>>;
    /// What the page wrote to the console and the errors it did not
    /// catch ("uncaught: ..."), oldest first.
    fn console(&self) -> &[String];
    /// How long to wait for the page to load or draw.
    fn patience(&self) -> Duration;

    /// Evaluates `expression` until it is truthy, and returns that value.
    /// Fails at once if the page shows that it could not start, and
    /// after `limit` with what the page logged.
    fn wait_for(&mut self, expression: &str, limit: Duration) -> io::Result<Value> {
        let start = Instant::now();
        loop {
            let value = self.evaluate(expression)?;
            if !matches!(&value, Value::Null | Value::Bool(false)) && value != json!("") && value != json!(0) {
                return Ok(value);
            }
            let fatal = self.evaluate("document.querySelector('#status.fatal')?.textContent ?? ''")?;
            if let Some(message) = fatal.as_str().filter(|m| !m.is_empty()) {
                return Err(other(format!("the page could not start in {}: {message}\nConsole:\n{}", self.browser(), self.console().join("\n"))));
            }
            if start.elapsed() > limit {
                let shown = self.evaluate("(document.body?.innerText ?? '').trim().slice(0, 600)").unwrap_or_default();
                return Err(other(format!(
                    "{expression} still not true after {limit:?} in {}. The page shows:\n{}\nConsole:\n{}",
                    self.browser(),
                    shown.as_str().unwrap_or(""),
                    self.console().join("\n")
                )));
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Page for Chrome {
    fn browser(&self) -> &'static str {
        "Chrome"
    }
    fn open(&mut self, url: &str) -> io::Result<()> {
        Chrome::open(self, url)
    }
    fn evaluate(&mut self, expression: &str) -> io::Result<Value> {
        Chrome::evaluate(self, expression)
    }
    fn key(&mut self, code: &str, down: bool) -> io::Result<()> {
        Chrome::key(self, code, down)
    }
    fn screenshot(&mut self) -> io::Result<Vec<u8>> {
        Chrome::screenshot(self)
    }
    fn console(&self) -> &[String] {
        &self.console
    }
    fn patience(&self) -> Duration {
        Chrome::patience(self)
    }
    fn wait_for(&mut self, expression: &str, limit: Duration) -> io::Result<Value> {
        Chrome::wait_for(self, expression, limit)
    }
}

/// What makes Chrome offer a WebGPU adapter without a GPU. SwiftShader
/// stands in for the GPU three times: under ANGLE for drawing the page,
/// as Chrome's own Vulkan for sharing the canvas with the page, and
/// under Dawn for WebGPU itself.
const SOFTWARE_WEBGPU: &[&str] = &[
    "--enable-unsafe-webgpu",
    "--enable-features=Vulkan",
    "--use-angle=swiftshader",
    "--use-vulkan=swiftshader",
    "--use-webgpu-adapter=swiftshader",
];

/// Use the native Vulkan adapter for headless Chrome, ANGLE, and Dawn. Headless operation requires no Vulkan window surface.
/// Enable WebGPU developer features for unrounded GPU timestamps in `gallery::Speed`.
/// Disable Dawn resource suballocation so each resource can release its allocation independently.
/// See `disable_resource_suballocation` in Dawn’s Toggles.cpp and `kMaxSizeForSubAllocation` in ResourceMemoryAllocatorVk.cpp.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const GPU_WEBGPU: &[&str] = &[
    "--enable-unsafe-webgpu",
    "--enable-features=Vulkan,VulkanFromANGLE,DefaultANGLEVulkan",
    "--use-angle=vulkan",
    "--use-vulkan=native",
    "--ignore-gpu-blocklist",
    "--disable-vulkan-surface",
    "--enable-webgpu-developer-features",
    "--enable-dawn-features=disable_resource_suballocation",
];

/// What makes headless Chrome draw on the Mac's GPU: ANGLE on Metal for
/// the page, and Dawn on Metal, its only backend there, for WebGPU. With
/// WebGPU's developer features for timestamp queries as the GPU writes
/// them, as on the rented workers.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MAC_WEBGPU: &[&str] = &[
    "--enable-unsafe-webgpu",
    "--use-angle=metal",
    "--ignore-gpu-blocklist",
    "--enable-webgpu-developer-features",
];

/// The most CPUs one Chrome on the GPU worker is given. Chrome sizes its
/// thread pools by the CPUs it may run on (the renderer's by one less
/// than that), and the worker's container counts threads against a
/// limit: on a host of 48 cores one Chrome started 120 threads, 47 of
/// them in its renderer's pool, inside a container whose CPU quota was
/// 7.7 cores. Given CPUs no more than the quota, and at most this many,
/// it starts about 80 whatever the host (tools/keeper/src/setup.sh
/// counts on that).
const WORKER_CPUS: usize = 8;

/// Set in the environment of every action on the GPU worker by its
/// configuration (`tools/keeper/src/nativelink.json5`), and nowhere else.
pub const WORKER_MARK: &str = "EZFS_GPU_WORKER";

/// The pool of the GPU worker an action runs on, set beside
/// `WORKER_MARK`: `shared` or `bench` (`tools/keeper/src/pool.rs`), or
/// `mac`, the user's Mac (`tools/mac_worker/worker.json5`).
pub const POOL: &str = "EZFS_POOL";

/// More switches for Chrome, as a JSON array of strings, for a
/// diagnostic run on the Mac only (`//gallery:mac -- time --chrome-arg`):
/// Dawn's toggles, say. Refused in any other pool, and for anything
/// touching the sandbox or how the test drives Chrome.
pub const EXTRA_ARGS: &str = "EZFS_CHROME_ARGS";

/// The switches of `EXTRA_ARGS` in `pool`, checked: none where it is
/// unset or empty.
pub fn extra_args(given: Option<&str>, pool: &str) -> io::Result<Vec<String>> {
    let Some(given) = given.filter(|g| !g.trim().is_empty()) else { return Ok(Vec::new()) };
    let args: Vec<String> = serde_json::from_str(given).map_err(|e| other(format!("{EXTRA_ARGS}: a JSON array of strings: {e}")))?;
    if pool != "mac" {
        return Err(other(format!("{EXTRA_ARGS} is for the mac pool only, not {pool}")));
    }
    for arg in &args {
        let refused = ["sandbox", "remote-debugging", "user-data-dir", "headless", "remote-allow-origins"];
        if !arg.starts_with("--") || refused.iter().any(|r| arg.contains(r)) {
            return Err(other(format!("{EXTRA_ARGS}: {arg} is not a switch a diagnostic run may give Chrome")));
        }
    }
    Ok(args)
}

/// The pool a test is for, which `browser_test(pool = ...)` sets:
/// `bench` for timing runs, which run alone on a worker of their own;
/// `shared`, when not set, for everything else.
pub const POOL_WANTED: &str = "EZFS_POOL_WANTED";

/// Whether an action on the GPU worker is on the pool it is for, from
/// the two variables: a timing run on the shared worker would time other
/// checkouts' work as well, and anything else on the bench worker would
/// spoil a timing run's.
pub fn check_pool(on: Option<&str>, wanted: Option<&str>) -> io::Result<()> {
    let on = on.unwrap_or("shared");
    match wanted.unwrap_or("shared") {
        wanted if wanted == on => Ok(()),
        "mac" => Err(other(
            "this test is built for the Mac and runs only on the Mac worker: add --config=mac \
             (README, \"The Mac worker\")",
        )),
        _ if on == "mac" => Err(other(
            "only tests built for the Mac (tools/mac_worker/defs.bzl) go to the Mac worker, and this is not one: \
             build it without --config=mac",
        )),
        "bench" => Err(other(
            "this test times the GPU, and runs only on the bench worker, alone: add --config=bench \
             (README, \"The GPU worker\", Timing runs)",
        )),
        _ => Err(other(format!(
            "only timing runs go to the bench worker, and this is not one (it runs on the {on} pool): \
             build it without --config=bench"
        ))),
    }
}

/// Whether Chrome on the worker of `pool` runs without its sandbox. Only
/// on the rented workers, `shared` and `bench`: containers that cannot
/// make the namespaces the sandbox needs, on a stranger's machine that
/// holds nothing but our page. Never on the Mac, the user's own machine,
/// where the sandbox works; and never for a pool not named here.
pub fn sandboxless(pool: &str) -> bool {
    match pool {
        "shared" | "bench" => true,
        "mac" => false,
        _ => false,
    }
}

/// What draws the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Renderer {
    /// SwiftShader, on the CPU, on any machine.
    Software,
    /// The machine's GPU. Only on the GPU worker: see `Chrome::launch`.
    Gpu,
}

impl Renderer {
    /// The renderer by its name in the build, `--//gallery:renderer`.
    pub fn named(name: &str) -> io::Result<Renderer> {
        match name {
            "software" => Ok(Renderer::Software),
            "gpu" => Ok(Renderer::Gpu),
            _ => Err(other(format!("no renderer is called {name:?}: gpu or software"))),
        }
    }

    /// The renderer a test is built for: `RENDERER` in its environment,
    /// which the build sets from `--//gallery:renderer`.
    pub fn of_test() -> io::Result<Renderer> {
        Renderer::named(&env::var("RENDERER").map_err(|_| other("RENDERER is set by the build"))?)
    }

    pub fn name(self) -> &'static str {
        match self {
            Renderer::Software => "software",
            Renderer::Gpu => "gpu",
        }
    }
}

/// How many of the last lines of Chrome's standard error are kept, for
/// when it dies.
const STDERR_LINES: usize = 200;

/// The CPUs a Chrome on the GPU worker runs on: as many as the
/// container's CPU quota allows (`available_parallelism` reads it from
/// the cgroup), at most `WORKER_CPUS`, a run of them among those this
/// process may use, starting at a place that differs from one Chrome to
/// the next so that the Chromes of several actions spread out.
#[cfg(target_os = "linux")]
fn worker_cpus() -> io::Result<libc::cpu_set_t> {
    // SAFETY: a cpu_set_t is plain bits, and the calls are given its size.
    unsafe {
        let mut allowed: libc::cpu_set_t = std::mem::zeroed();
        if libc::sched_getaffinity(0, size_of::<libc::cpu_set_t>(), &mut allowed) != 0 {
            return Err(io::Error::last_os_error());
        }
        let usable: Vec<usize> =
            (0..libc::CPU_SETSIZE as usize).filter(|&cpu| libc::CPU_ISSET(cpu, &allowed)).collect();
        let quota = thread::available_parallelism().map_or(1, |n| n.get());
        let count = quota.min(WORKER_CPUS).min(usable.len()).max(1);
        let start = std::process::id() as usize * count;
        let mut chosen: libc::cpu_set_t = std::mem::zeroed();
        for i in 0..count {
            libc::CPU_SET(usable[(start + i) % usable.len()], &mut chosen);
        }
        Ok(chosen)
    }
}

/// How a process ended, in words: its exit code, or the signal that
/// ended it.
fn ended_how(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("exited with code {code}"),
        (None, Some(signal)) => {
            let name = match signal {
                4 => " (SIGILL)",
                5 => " (SIGTRAP: a CHECK failed)",
                6 => " (SIGABRT)",
                9 => " (SIGKILL: killed, the out-of-memory killer perhaps)",
                11 => " (SIGSEGV)",
                15 => " (SIGTERM)",
                _ => "",
            };
            format!("was killed by signal {signal}{name}{}", if status.core_dumped() { ", core dumped" } else { "" })
        }
        (None, None) => format!("ended: {status}"),
    }
}

/// How long Chrome may take to answer one command. Generous, because a
/// frame drawn on the CPU takes seconds, and many times longer when the
/// machine is busy with other builds.
const PATIENCE: Duration = Duration::from_secs(900);

/// A GPU as Chrome names it: see `Chrome::gpu`.
#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    pub device: String,
    pub vendor: String,
    pub driver: String,
}

/// A running Chrome with one page open.
pub struct Chrome {
    child: Child,
    /// The last `STDERR_LINES` lines Chrome wrote to its standard error,
    /// which say why it went away when it does.
    stderr: Arc<Mutex<VecDeque<String>>>,
    socket: WebSocket<TcpStream>,
    session: String,
    sent: u64,
    scratch: PathBuf,
    renderer: Renderer,
    /// On the worker, how much of the GPU's caches this Chrome was
    /// given from the store, bytes: see `kept`.
    given: Option<u64>,
    /// What the page wrote to the console and the exceptions it threw,
    /// oldest first.
    pub console: Vec<String>,
    /// With `PEAK_MARK` set on the worker, the most GPU memory this
    /// Chrome's GPU process has held, MiB: see `watch_gpu`.
    peak: Option<Arc<AtomicU64>>,
    /// On the worker, what its container is short of while this Chrome
    /// runs (`strain`).
    #[cfg(target_os = "linux")]
    strain: Option<strain::Watch>,
    /// On the worker, this Chrome's GPU process.
    gpu: Option<u64>,
    /// On the Mac, the machine held awake while this Chrome runs.
    _awake: Option<mac::Awake>,
}

/// Set in a test's environment (`--test_env=EZFS_GPU_PEAK=1`), each
/// Chrome on the worker follows its GPU process's memory as it runs and
/// says the most it held as it ends: what the worker's rule of memory
/// for an action (tools/keeper/src/setup.sh) is measured by. Off
/// otherwise: it runs `nvidia-smi` ten times a second.
pub const PEAK_MARK: &str = "EZFS_GPU_PEAK";

/// The GPU memory an action on the worker said it holds at most, MiB:
/// `gpu_mib` of its rule (gallery/renderer.bzl, `gpu_properties`). The
/// worker starts as many actions as the GPU's memory holds by what they
/// said, so an action that holds more takes it from the others.
pub const GPU_MIB: &str = "EZFS_GPU_MIB";

/// The GPU processes of this action's Chromes on the worker.
static GPU_PROCESSES: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

/// What `processes` hold together, MiB, in what `nvidia-smi
/// --query-compute-apps=pid,used_memory --format=csv,noheader,nounits`
/// said.
pub fn held(said: &str, processes: &[u64]) -> u64 {
    said.lines()
        .filter_map(|line| {
            let (pid, mib) = line.split_once(", ")?;
            processes.contains(&pid.trim().parse().ok()?).then(|| mib.trim().parse::<u64>().ok()).flatten()
        })
        .sum()
}

/// Follows the GPU memory of process `pid`, as `nvidia-smi` gives it,
/// from a thread of its own, until the counter returned is dropped.
fn watch_gpu(pid: u64) -> Arc<AtomicU64> {
    let peak = Arc::new(AtomicU64::new(0));
    let most = Arc::downgrade(&peak);
    thread::spawn(move || {
        while let Some(most) = most.upgrade() {
            let said = Command::new("nvidia-smi").args(["--query-compute-apps=pid,used_memory", "--format=csv,noheader,nounits"]).output();
            let used = said.ok().and_then(|said| {
                String::from_utf8_lossy(&said.stdout).lines().find_map(|line| {
                    let (p, mib) = line.split_once(", ")?;
                    (p.trim() == pid.to_string()).then(|| mib.trim().parse::<u64>().ok()).flatten()
                })
            });
            if let Some(used) = used {
                most.fetch_max(used, Ordering::Relaxed);
            }
            drop(most);
            thread::sleep(Duration::from_millis(100));
        }
    });
    peak
}

fn other(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

/// A fontconfig file naming the packaged fonts, so that text is drawn
/// the same on every machine.
fn fonts(scratch: &Path, fonts: &Path) -> io::Result<PathBuf> {
    let file = scratch.join("fonts.conf");
    fs::write(
        &file,
        format!(
            "<?xml version=\"1.0\"?>\n<fontconfig>\n  <dir>{}</dir>\n  <cachedir>{}</cachedir>\n</fontconfig>\n",
            fonts.display(),
            scratch.join("fontconfig").display(),
        ),
    )?;
    Ok(file)
}

/// One line of a console event or exception, as text.
fn console_line(method: &str, params: &Value) -> Option<String> {
    match method {
        "Runtime.consoleAPICalled" => Some(
            params["args"]
                .as_array()?
                .iter()
                .map(|arg| match &arg["value"] {
                    Value::String(text) => text.clone(),
                    Value::Null => arg["description"].as_str().unwrap_or("").to_string(),
                    value => value.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" "),
        ),
        "Runtime.exceptionThrown" => {
            let details = &params["exceptionDetails"];
            Some(format!(
                "uncaught: {}",
                details["exception"]["description"]
                    .as_str()
                    .or(details["text"].as_str())
                    .unwrap_or("?")
            ))
        }
        _ => None,
    }
}

impl Chrome {
    /// Starts Chrome with a window of `width` by `height` pixels and a
    /// blank page, drawing with `renderer`.
    ///
    /// The GPU renderer runs only where `WORKER_MARK` is set, which is on
    /// the rented GPU worker. Chrome's sandbox needs user namespaces,
    /// which the worker's container does not have, so there and only
    /// there Chrome runs without it. Anywhere else the GPU renderer is
    /// refused rather than started unsandboxed.
    pub fn launch(width: u32, height: u32, renderer: Renderer) -> io::Result<Chrome> {
        let on_worker = env::var_os(WORKER_MARK).is_some();
        if renderer == Renderer::Gpu && !on_worker {
            return Err(other(format!(
                "the gpu renderer draws only on the GPU worker ({WORKER_MARK} is not set here). \
                 Build through bazelisk, which starts the keeper (tools/bazel), or draw on this \
                 machine with --//gallery:renderer=software"
            )));
        }
        if on_worker {
            check_pool(env::var(POOL).ok().as_deref(), env::var(POOL_WANTED).ok().as_deref())?;
        }
        let runfiles = runfiles::Runfiles::create().map_err(io::Error::other)?;
        let find = |path: &str| {
            runfiles::rlocation!(runfiles, path)
                .ok_or_else(|| other(format!("{path}: not in runfiles")))
        };
        let chrome = find(env!("CHROME"))?;
        let pool = env::var(POOL).unwrap_or_else(|_| "shared".into());
        let no_sandbox = renderer == Renderer::Gpu && sandboxless(&pool);
        let extra = extra_args(env::var(EXTRA_ARGS).ok().as_deref(), &pool)?;
        // The Mac is the user's own: Chrome there keeps its sandbox,
        // whatever any variable says.
        assert!(!(cfg!(target_os = "macos") && no_sandbox), "Chrome on a Mac runs with its sandbox");
        // On the Mac a test is timed only when the machine is fit to time
        // (`mac::check`), and is held awake while it runs.
        let awake = if cfg!(target_os = "macos") && on_worker {
            mac::check("at start")?;
            Some(mac::Awake::hold()?)
        } else {
            None
        };

        let scratch = env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(env::temp_dir)
            .join(format!("ezfs-chrome-{}-{}", std::process::id(), LAUNCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        fs::create_dir_all(scratch.join("profile"))?;
        // On the worker a new Chrome starts with what Chromes before it
        // compiled for the GPU.
        let given = if renderer == Renderer::Gpu && cfg!(target_os = "linux") { Some(kept::give(&scratch.join("profile"))) } else { None };

        let mut command = Command::new(chrome);
        // Chrome's libraries and fonts are the chrome module's on Linux,
        // and the system's on a Mac.
        if let Some(libs_root) = option_env!("LIBS_ROOT") {
            let libs = find(libs_root)?.parent().expect("a file has a directory").to_path_buf();
            let library_path = env::join_paths(
                [libs.join("usr/lib/x86_64-linux-gnu"), libs.join("lib/x86_64-linux-gnu")]
                    .into_iter()
                    .chain(env::split_paths(&env::var_os("LD_LIBRARY_PATH").unwrap_or_default())),
            )
            .map_err(io::Error::other)?;
            command
                .env("LD_LIBRARY_PATH", library_path)
                .env("FONTCONFIG_FILE", fonts(&scratch, &libs.join("usr/share/fonts"))?);
        }
        #[cfg(target_os = "linux")]
        if renderer == Renderer::Gpu {
            // The driver keeps the pipelines it has compiled, by what
            // they were compiled from, in a directory that outlives the
            // action: compiling the page's pipelines is seconds of every
            // Chrome that starts with none, and each starts with a new
            // home directory. A cache changes no picture.
            fs::create_dir_all(DRIVER_CACHE)?;
            command
                .env("__GL_SHADER_DISK_CACHE", "1")
                .env("__GL_SHADER_DISK_CACHE_PATH", DRIVER_CACHE)
                .env("__GL_SHADER_DISK_CACHE_SKIP_CLEANUP", "1");
            let cpus = worker_cpus()?;
            // SAFETY: between fork and exec only the system call is made,
            // on a set built before the fork.
            unsafe {
                command.pre_exec(move || {
                    if libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &cpus) == 0 {
                        Ok(())
                    } else {
                        Err(io::Error::last_os_error())
                    }
                });
            }
        }
        // Keep Chrome and its children in one process group. A surviving child can keep the test output open.
        // SAFETY: Only the system call runs between fork and exec.
        unsafe {
            command.pre_exec(|| if libc::setpgid(0, 0) == 0 { Ok(()) } else { Err(io::Error::last_os_error()) });
        }
        let mut child = command
            .args(match renderer {
                Renderer::Software => SOFTWARE_WEBGPU,
                Renderer::Gpu if cfg!(target_os = "macos") => MAC_WEBGPU,
                Renderer::Gpu => GPU_WEBGPU,
            })
            // No sandbox on the rented workers, deliberately: Chrome runs
            // there only in the worker's container, as root, on our own
            // page and data, and the container cannot make the namespaces
            // the sandbox needs (`sandboxless`). Chrome on this machine
            // (`software`) and on the Mac keeps it.
            .args(if no_sandbox { &["--no-sandbox"][..] } else { &[] })
            // A diagnostic run's own switches, after ours: the last of a
            // switch given twice is the one Chrome takes.
            .args(&extra)
            // Set CHROME_TRACE_SECONDS to write a startup trace to chrome-trace.json in the test outputs.
            // The browser process records the trace even if the page stops responding.
            .args(env::var("CHROME_TRACE_SECONDS").ok().filter(|s| s.parse::<u32>().is_ok()).map(|seconds| {
                let out = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map(PathBuf::from).unwrap_or_else(env::temp_dir);
                vec![
                    // The main threads' tasks, the GPU process's and
                    // WebGPU's: what a stall is made of. With blink and
                    // v8 a trace of 4 minutes was 228 MB, and 139 s to
                    // bring back from the Mac.
                    "--trace-startup=toplevel,gpu,webgpu,disabled-by-default-webgpu".to_string(),
                    "--trace-startup-format=json".to_string(),
                    format!("--trace-startup-file={}", out.join("chrome-trace.json").display()),
                    format!("--trace-startup-duration={seconds}"),
                ]
            }).unwrap_or_default())
            .arg("--remote-debugging-port=0")
            .arg(format!("--window-size={width},{height}"))
            .arg(format!(
                "--user-data-dir={}",
                scratch.join("profile").display()
            ))
            .arg("about:blank")
            .env("HOME", &scratch)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;

        // Chrome announces its DevTools address on stderr.
        let mut stderr = BufReader::new(child.stderr.take().expect("stderr is piped"));
        let mut seen = String::new();
        let address = loop {
            let mut line = String::new();
            if stderr.read_line(&mut line)? == 0 {
                let ended = child.wait().map_or_else(|e| e.to_string(), ended_how);
                return Err(other(format!("Chrome {ended} before listening. Its standard error:\n{seen}")));
            }
            if let Some(address) = line.trim().strip_prefix("DevTools listening on ") {
                break address.to_string();
            }
            seen.push_str(&line);
        };
        // Keep the pipe drained, or Chrome blocks once it fills, and the
        // last of it for when Chrome dies.
        let kept = Arc::new(Mutex::new(VecDeque::new()));
        thread::spawn({
            let kept = kept.clone();
            move || {
                for line in stderr.lines().map_while(Result::ok) {
                    if env::var_os("CHROME_LOG").is_some() {
                        eprintln!("chrome: {line}");
                    }
                    let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
                    if kept.len() == STDERR_LINES {
                        kept.pop_front();
                    }
                    kept.push_back(line);
                }
            }
        });

        let host = address
            .strip_prefix("ws://")
            .and_then(|rest| rest.split('/').next())
            .ok_or_else(|| other(format!("unexpected DevTools address {address}")))?;
        let stream = TcpStream::connect(host)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        let (socket, _) = tungstenite::client(address.as_str(), stream)
            .map_err(|e| other(format!("DevTools handshake: {e}")))?;

        let mut chrome = Chrome {
            child,
            stderr: kept,
            socket,
            session: String::new(),
            sent: 0,
            scratch,
            renderer,
            given,
            console: Vec::new(),
            peak: None,
            #[cfg(target_os = "linux")]
            strain: if on_worker { strain::Watch::start() } else { None },
            gpu: None,
            _awake: awake,
        };
        let targets = chrome.call("Target.getTargets", json!({}))?;
        let page = targets["targetInfos"]
            .as_array()
            .and_then(|all| all.iter().find(|target| target["type"] == "page"))
            .ok_or_else(|| other("Chrome has no page"))?["targetId"]
            .clone();
        let attached = chrome.call(
            "Target.attachToTarget",
            json!({"targetId": page, "flatten": true}),
        )?;
        chrome.session = attached["sessionId"]
            .as_str()
            .ok_or_else(|| other("no session"))?
            .to_string();
        chrome.call("Runtime.enable", json!({}))?;
        chrome.call("Page.enable", json!({}))?;
        if renderer == Renderer::Gpu && cfg!(target_os = "linux") {
            let info = chrome.browser_devtools("SystemInfo.getProcessInfo", json!({}))?;
            let gpu = info["processInfo"].as_array().into_iter().flatten().find(|p| p["type"] == "GPU").and_then(|p| p["id"].as_u64());
            let gpu = gpu.ok_or_else(|| other(format!("Chrome has no GPU process: {info}")))?;
            GPU_PROCESSES.lock().unwrap_or_else(|e| e.into_inner()).push(gpu);
            chrome.gpu = Some(gpu);
            if env::var_os(PEAK_MARK).is_some() {
                chrome.peak = Some(watch_gpu(gpu));
            }
        }
        Ok(chrome)
    }

    /// Sends one command and returns its result, recording console
    /// output that arrives in the meantime.
    fn call(&mut self, method: &str, params: Value) -> io::Result<Value> {
        self.sent += 1;
        let id = self.sent;
        let mut request = json!({"id": id, "method": method, "params": params});
        if !self.session.is_empty() {
            request["sessionId"] = json!(self.session);
        }
        if let Err(e) = self.socket.send(Message::text(request.to_string())) {
            return Err(self.lost(method, e));
        }
        loop {
            let message = match self.socket.read() {
                Ok(message) => message,
                Err(e) => return Err(self.lost(method, e)),
            };
            let Message::Text(text) = message else {
                continue;
            };
            let reply: Value = serde_json::from_str(text.as_str())?;
            if let Some(line) = reply["method"]
                .as_str()
                .and_then(|event| console_line(event, &reply["params"]))
            {
                self.console.push(line);
            }
            if reply["id"] == id {
                return match reply.get("error") {
                    Some(error) => Err(other(format!("{method}: {error}"))),
                    None => Ok(reply["result"].clone()),
                };
            }
        }
    }

    /// The error for a DevTools connection that failed under `method`:
    /// with whether and how Chrome ended, and the last it wrote to its
    /// standard error.
    fn lost(&mut self, method: &str, error: tungstenite::Error) -> io::Error {
        // A Chrome that is going away takes a moment to be gone.
        let start = Instant::now();
        let ended = loop {
            match self.child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if start.elapsed() < Duration::from_secs(5) => thread::sleep(Duration::from_millis(50)),
                _ => break None,
            }
        };
        let ended = ended.map_or("Chrome is still running".to_string(), |status| format!("Chrome {}", ended_how(status)));
        // What the pipe still holds comes through the reader in a moment.
        thread::sleep(Duration::from_millis(200));
        let stderr = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
        let said: Vec<&str> = stderr.iter().map(String::as_str).collect();
        other(format!(
            "{method}: {error}\n{ended}. The last {} lines of its standard error:\n{}",
            said.len(),
            said.join("\n")
        ))
    }

    /// Presses or releases a key in the page, as a keyboard would: `code`
    /// is the `KeyboardEvent.code` of the physical key ("KeyR", "Space").
    /// A key stays down until it is released.
    pub fn key(&mut self, code: &str, down: bool) -> io::Result<()> {
        let kind = if down { "rawKeyDown" } else { "keyUp" };
        self.call("Input.dispatchKeyEvent", json!({"type": kind, "code": code, "key": code}))
            .map(|_| ())
    }

    /// Types one character with a key, as a keyboard would: pressed and
    /// released, `code` the physical key, `key` the character it gives
    /// ("?" from "Slash" with Shift on a US keyboard), with Shift held if
    /// `shift`.
    pub fn type_key(&mut self, code: &str, key: &str, shift: bool) -> io::Result<()> {
        let modifiers = if shift { 8 } else { 0 };
        let event = |kind: &str| json!({"type": kind, "code": code, "key": key, "text": key, "modifiers": modifiers});
        self.call("Input.dispatchKeyEvent", event("keyDown"))?;
        self.call("Input.dispatchKeyEvent", event("keyUp")).map(|_| ())
    }

    /// Clicks the left mouse button at a point of the page, in CSS pixels.
    pub fn click(&mut self, x: f64, y: f64) -> io::Result<()> {
        for kind in ["mousePressed", "mouseReleased"] {
            self.call(
                "Input.dispatchMouseEvent",
                json!({"type": kind, "x": x, "y": y, "button": "left", "clickCount": 1}),
            )?;
        }
        Ok(())
    }

    /// Types text into whatever has the focus, as a keyboard would.
    pub fn insert_text(&mut self, text: &str) -> io::Result<()> {
        self.call("Input.insertText", json!({"text": text})).map(|_| ())
    }

    /// A DevTools command by name, for what has no method here: its result.
    pub fn devtools(&mut self, method: &str, params: Value) -> io::Result<Value> {
        self.call(method, params)
    }

    /// A DevTools command to the browser rather than to the page
    /// (`SystemInfo`, `Tracing`): its result.
    pub fn browser_devtools(&mut self, method: &str, params: Value) -> io::Result<Value> {
        let session = std::mem::take(&mut self.session);
        let result = self.call(method, params);
        self.session = session;
        result
    }

    /// Runs `script` in every page loaded from now on, before the page's
    /// own scripts.
    pub fn before_every_page(&mut self, script: &str) -> io::Result<()> {
        self.call("Page.addScriptToEvaluateOnNewDocument", json!({"source": script})).map(|_| ())
    }

    /// Starts loading `url` in the page.
    pub fn open(&mut self, url: &str) -> io::Result<()> {
        let result = self.call("Page.navigate", json!({"url": url}))?;
        match result["errorText"].as_str() {
            Some(error) => Err(other(format!("{url}: {error}"))),
            None => Ok(()),
        }
    }

    /// The value of a JavaScript expression in the page. A promise is
    /// awaited.
    pub fn evaluate(&mut self, expression: &str) -> io::Result<Value> {
        let result = self.call(
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
        )?;
        match result.get("exceptionDetails") {
            Some(details) => Err(other(format!(
                "{expression}: {}",
                // An Error's description, or what else was thrown or
                // rejected with (a string, from the page's own code).
                details["exception"]["description"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| details["exception"].get("value").map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)))
                    .unwrap_or_else(|| "threw".to_string())
            ))),
            None => Ok(result["result"]["value"].clone()),
        }
    }

    /// Evaluates `expression` until it is truthy, and returns that value.
    /// Fails after `limit`, with what the page logged.
    /// How long to wait for a page to load or to draw before taking it
    /// for broken. On the GPU a page loads in ten seconds and two
    /// minutes is a failure found out quickly; drawn on the CPU of a
    /// busy machine it can take many minutes.
    pub fn patience(&self) -> Duration {
        match self.renderer {
            Renderer::Gpu => Duration::from_secs(120),
            Renderer::Software => PATIENCE,
        }
    }

    /// Maximum time to wait for one Chrome command.
    pub fn answer_within(&mut self, limit: Duration) -> io::Result<()> {
        self.socket.get_mut().set_read_timeout(Some(limit))
    }

    pub fn wait_for(&mut self, expression: &str, limit: Duration) -> io::Result<Value> {
        let start = Instant::now();
        let mut polls = 0u32;
        loop {
            let value = self.evaluate(expression)?;
            let falsy = matches!(&value, Value::Null | Value::Bool(false))
                || value == json!("")
                || value == json!(0);
            if !falsy {
                // A test's output says where its time went.
                if start.elapsed() > Duration::from_secs(1) {
                    let short: String = expression.chars().take(70).collect();
                    // And where the page says its own start went: the
                    // marks it left, seconds after navigation.
                    let marks = self
                        .evaluate(
                            "performance.getEntriesByType('mark').map(m => `${m.name.replace('ezfs:', '')} ${(m.startTime / 1000).toFixed(1)}`).join(', ')",
                        )
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_default();
                    eprintln!("waited {:.1} s for {short} (the page's marks: {marks})", start.elapsed().as_secs_f64());
                }
                return Ok(value);
            }
            // A page that could not start says so and will never be
            // what is waited for: it failed, and at once, not after the
            // limit. (A test of that message itself asks for it.)
            polls += 1;
            if polls % 25 == 0 && !expression.contains("fatal") {
                let fatal = self.evaluate("document.querySelector('#status.fatal')?.textContent ?? ''")?;
                if let Some(message) = fatal.as_str().filter(|m| !m.is_empty()) {
                    return Err(other(format!("the page could not start: {message}")));
                }
            }
            if start.elapsed() > limit {
                // What the page shows says more than a console with
                // nothing in it: an error the page caught is on it.
                let shown = self
                    .evaluate("(document.body?.innerText ?? '').trim().slice(0, 600)")
                    .ok()
                    .and_then(|text| text.as_str().map(str::to_string))
                    .unwrap_or_default();
                // And how far it got: the marks it left since it was last
                // loaded or set, and the body's short flags.
                let state = self
                    .evaluate(
                        "performance.getEntriesByType('mark').map(m => `${m.name.replace('ezfs:', '')} ${(m.startTime / 1000).toFixed(1)}`).join(', ') + \
                         ' | ' + Object.entries(document.body?.dataset ?? {}).filter(([, v]) => v.length < 200).map(([k, v]) => `${k}=${v}`).join(' ')",
                    )
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                return Err(other(format!(
                    "{expression} still not true after {limit:?}. The page's marks and flags: {state}\nThe page shows:\n{shown}\nConsole:\n{}",
                    self.console.join("\n")
                )));
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// The GPU that Chrome draws with, as Chrome reports it to its own
    /// `chrome://gpu` page: the device's name and its driver's version.
    /// SwiftShader reports itself as a device too.
    pub fn gpu(&mut self) -> io::Result<Gpu> {
        // A command to the browser, not to the page.
        let session = std::mem::take(&mut self.session);
        let info = self.call("SystemInfo.getInfo", json!({}));
        self.session = session;
        let info = info?;
        let devices = info["gpu"]["devices"].as_array().cloned().unwrap_or_default();
        // The device in use is the active one, or the only one.
        let device = devices
            .iter()
            .find(|device| device["active"] == true)
            .or(devices.first())
            .ok_or_else(|| other(format!("Chrome reports no GPU: {info}")))?;
        let text = |key: &str| device[key].as_str().unwrap_or("").to_string();
        Ok(Gpu {
            device: text("deviceString"),
            vendor: text("vendorString"),
            driver: format!("{} {}", text("driverVendor"), text("driverVersion")).trim().to_string(),
        })
    }

    /// The browser's name and version as it gives them: "HeadlessChrome/" and its version.
    pub fn version(&mut self) -> io::Result<String> {
        // A command to the browser, not to the page.
        let session = std::mem::take(&mut self.session);
        let version = self.call("Browser.getVersion", json!({}));
        self.session = session;
        Ok(version?["product"].as_str().unwrap_or("").to_string())
    }

    /// Fails if the page is one that started again after its GPU device
    /// was lost (app/src/recover.rs: the body's class `recovering`). Such
    /// a page keeps to half the memory it held, so its picture is not
    /// the scene's: a card with less memory must not pass for a change
    /// in the picture.
    pub fn refuse_recovered(&mut self) -> io::Result<()> {
        match self.evaluate("document.body?.classList.contains('recovering') ?? false")? {
            Value::Bool(true) => Err(io::Error::other(
                "the page lost its GPU device and started again with less memory: its picture is not the scene's",
            )),
            _ => Ok(()),
        }
    }

    /// The page as it is drawn now, as a PNG file. Not of a page that
    /// started again after a lost device (`refuse_recovered`).
    pub fn screenshot(&mut self) -> io::Result<Vec<u8>> {
        self.refuse_recovered()?;
        self.screenshot_after_recovery()
    }

    /// `screenshot`, also of a page that started again after a lost
    /// device: for a test of that start.
    pub fn screenshot_after_recovery(&mut self) -> io::Result<Vec<u8>> {
        let result = self.call("Page.captureScreenshot", json!({"format": "png"}))?;
        base64::engine::general_purpose::STANDARD
            .decode(result["data"].as_str().unwrap_or(""))
            .map_err(io::Error::other)
    }
}

/// Numbers the Chromes a process starts: each has its own directory.
static LAUNCHES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The worker stores GPU shader and pipeline caches across Chrome sessions. Chrome identifies cache entries by their compilation inputs.
/// Each new profile receives a copy. A successful session can replace the cache if it adds entries.
/// Readers and writers lock a file beside the cache. Discard the cache when it exceeds `MOST`.
mod kept {
    use std::fs;
    use std::io;
    use std::os::fd::AsRawFd;
    use std::path::Path;

    /// The store, and the lock beside it.
    const STORE: &str = "/var/cache/ezfs/chrome-gpu";
    const LOCK: &str = "/var/cache/ezfs/chrome-gpu.lock";

    /// The directories of a profile that hold what was compiled for the
    /// GPU: Dawn's own cache of translated shaders and pipelines, and
    /// the compositor's.
    const KEPT: [&str; 6] = [
        "Default/DawnWebGPUCache",
        "Default/DawnGraphiteCache",
        "Default/GPUCache",
        "GraphiteDawnCache",
        "GrShaderCache",
        "ShaderCache",
    ];

    /// How much more than it was given a Chrome must have for its
    /// caches to replace the store, bytes: more than the index files'
    /// churn.
    const MORE: u64 = 64 << 10;

    /// The most the store may be, bytes. Past it, it is started again:
    /// it holds what pages long gone needed.
    const MOST: u64 = 256 << 20;

    fn size(dir: &Path) -> u64 {
        let Ok(entries) = fs::read_dir(dir) else { return 0 };
        entries
            .flatten()
            .map(|entry| match entry.metadata() {
                Ok(data) if data.is_dir() => size(&entry.path()),
                Ok(data) => data.len(),
                Err(_) => 0,
            })
            .sum()
    }

    fn copy(from: &Path, to: &Path) -> io::Result<()> {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            if entry.metadata()?.is_dir() {
                copy(&entry.path(), &target)?;
            } else {
                fs::copy(entry.path(), target)?;
            }
        }
        Ok(())
    }

    /// The lock, held until the file is closed: shared for readers.
    fn locked(shared: bool) -> io::Result<fs::File> {
        if let Some(parent) = Path::new(LOCK).parent() {
            fs::create_dir_all(parent)?;
        }
        let file = fs::OpenOptions::new().create(true).truncate(false).write(true).open(LOCK)?;
        // SAFETY: the descriptor is the open file's.
        if unsafe { libc::flock(file.as_raw_fd(), if shared { libc::LOCK_SH } else { libc::LOCK_EX }) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(file)
    }

    /// How much of the profile's kept directories there is, bytes.
    fn held(profile: &Path) -> u64 {
        KEPT.iter().map(|dir| size(&profile.join(dir))).sum()
    }

    /// Copies the store into a new profile; how much that was, bytes.
    /// A store that cannot be read gives nothing: the Chrome compiles.
    pub fn give(profile: &Path) -> u64 {
        let given = || -> io::Result<u64> {
            let _lock = locked(true)?;
            if !Path::new(STORE).is_dir() {
                return Ok(0);
            }
            copy(Path::new(STORE), profile)?;
            Ok(held(profile))
        };
        given().unwrap_or(0)
    }

    /// Whether the profile has more than the `given` it started with.
    pub fn grew(profile: &Path, given: u64) -> bool {
        held(profile) > given + MORE
    }

    /// Makes the profile's caches the store. Failing to is no failure
    /// of the test: the next Chrome compiles and tries again.
    pub fn keep(profile: &Path) {
        let kept = || -> io::Result<()> {
            let new = format!("{STORE}.new.{}", std::process::id());
            let old = format!("{STORE}.old.{}", std::process::id());
            let _ = fs::remove_dir_all(&new);
            if held(profile) <= MOST {
                for dir in KEPT {
                    if profile.join(dir).is_dir() {
                        copy(&profile.join(dir), &Path::new(&new).join(dir))?;
                    }
                }
            }
            let _lock = locked(false)?;
            let had = fs::rename(STORE, &old).is_ok();
            if Path::new(&new).is_dir() {
                fs::rename(&new, STORE)?;
            }
            if had {
                fs::remove_dir_all(&old)?;
            }
            Ok(())
        };
        if let Err(e) = kept() {
            eprintln!("Chrome's GPU caches were not kept: {e}");
        }
    }
}

/// Where the NVIDIA driver keeps compiled pipelines on the worker.
const DRIVER_CACHE: &str = "/var/cache/ezfs/nvidia";

impl Drop for Chrome {
    fn drop(&mut self) {
        // A failing test says what its page logged.
        if thread::panicking() && !self.console.is_empty() {
            eprintln!("The page's console:\n{}", self.console.join("\n"));
        }
        // On the worker, how full the GPU's memory is as this Chrome
        // ends, and whose it is: the worker runs an action for every GiB
        // of it (tools/keeper/src/setup.sh), and a page told "Out of
        // Memory" says nothing of who had the rest.
        if self.renderer == Renderer::Gpu && cfg!(target_os = "linux") {
            for (what, query) in [
                ("The GPU's memory, used and in all", "--query-gpu=memory.used,memory.total"),
                ("of it, by process", "--query-compute-apps=pid,used_memory"),
            ] {
                match Command::new("nvidia-smi").args([query, "--format=csv,noheader"]).output() {
                    Ok(said) => eprintln!("{what}: {}", String::from_utf8_lossy(&said.stdout).trim().replace('\n', "; ")),
                    Err(e) => eprintln!("{what}: nvidia-smi: {e}"),
                }
            }
            if let Some(peak) = self.peak.take() {
                eprintln!("This Chrome's GPU process held at most {} MiB", peak.load(Ordering::Relaxed));
            }
        }
        // And what the worker was short of while it ran: a page that
        // was slow there says nothing of why.
        #[cfg(target_os = "linux")]
        if let Some(strain) = self.strain.take() {
            eprintln!("The worker while this Chrome ran {}", strain.said());
        }
        // What this action's Chromes hold together as this one ends,
        // against what the action said: more fails the test, which
        // would else fail another action for want of memory.
        if let Some(gpu) = self.gpu.take() {
            let mut all = GPU_PROCESSES.lock().unwrap_or_else(|e| e.into_inner());
            let said = Command::new("nvidia-smi").args(["--query-compute-apps=pid,used_memory", "--format=csv,noheader,nounits"]).output();
            let together = said.map(|said| held(&String::from_utf8_lossy(&said.stdout), &all)).unwrap_or(0);
            all.retain(|&pid| pid != gpu);
            drop(all);
            let allowed = env::var(GPU_MIB).ok().and_then(|mib| mib.parse::<u64>().ok());
            if let Some(allowed) = allowed.filter(|&allowed| together > allowed) {
                let message = format!("this action's Chromes hold {together} MiB of the GPU's memory and it said {allowed}: give its rule gpu_mib = {} (gallery/renderer.bzl)", together * 13 / 10);
                // Kill Chrome first: a panic leaves the rest of this undone.
                // SAFETY: the group is the one this Chrome was started as.
                unsafe {
                    libc::killpg(self.child.id() as libc::pid_t, libc::SIGKILL);
                }
                let _ = self.child.kill();
                let _ = self.child.wait();
                let _ = fs::remove_dir_all(&self.scratch);
                if !thread::panicking() {
                    panic!("{message}");
                }
                eprintln!("{message}");
            }
        }
        // Keep new GPU cache entries only after a successful test. Chrome writes each entry to disk before shutdown.
        let profile = self.scratch.join("profile");
        let leaves = self.given.is_some_and(|given| !thread::panicking() && kept::grew(&profile, given));
        // The whole group: Chrome's other processes with it.
        // SAFETY: the group is the one this Chrome was started as.
        unsafe {
            libc::killpg(self.child.id() as libc::pid_t, libc::SIGKILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if leaves {
            kept::keep(&profile);
        }
        let _ = fs::remove_dir_all(&self.scratch);
    }
}

#[cfg(test)]
mod tests {
    use super::{check_pool, extra_args, held, sandboxless};

    #[test]
    fn the_memory_of_an_action_is_that_of_its_gpu_processes() {
        let said = "44808, 634\n44891, 677\n45032, 509\n";
        assert_eq!(held(said, &[44808, 45032]), 1143);
        assert_eq!(held(said, &[7]), 0);
        assert_eq!(held("", &[44808]), 0);
    }

    #[test]
    fn a_diagnostic_runs_switches_go_to_the_macs_chrome_only() {
        let dawn = r#"["--enable-dawn-features=emulate_store_and_msaa_resolve"]"#;
        assert_eq!(extra_args(Some(dawn), "mac").unwrap(), vec!["--enable-dawn-features=emulate_store_and_msaa_resolve"]);
        assert!(extra_args(None, "shared").unwrap().is_empty());
        assert!(extra_args(Some(dawn), "shared").is_err());
        assert!(extra_args(Some(dawn), "bench").is_err());
        assert!(extra_args(Some(r#"["--no-sandbox"]"#), "mac").is_err());
        assert!(extra_args(Some(r#"["--remote-debugging-port=1"]"#), "mac").is_err());
        assert!(extra_args(Some(r#"["dawn"]"#), "mac").is_err());
    }

    #[test]
    fn chrome_keeps_its_sandbox_but_on_the_rented_workers() {
        assert!(sandboxless("shared"));
        assert!(sandboxless("bench"));
        // The Mac is the user's own machine.
        assert!(!sandboxless("mac"));
        assert!(!sandboxless(""));
        assert!(!sandboxless("anything else"));
    }

    #[test]
    fn the_mac_takes_only_what_is_built_for_it() {
        assert!(check_pool(Some("mac"), Some("mac")).is_ok());
        let elsewhere = check_pool(Some("shared"), Some("mac")).unwrap_err().to_string();
        assert!(elsewhere.contains("--config=mac"), "{elsewhere}");
        let not_for_it = check_pool(Some("mac"), None).unwrap_err().to_string();
        assert!(not_for_it.contains("without --config=mac"), "{not_for_it}");
        assert!(check_pool(Some("mac"), Some("bench")).is_err());
    }

    #[test]
    fn each_action_runs_only_on_its_pool() {
        // What the variables are unset: before pools, and for anything
        // not a timing run.
        assert!(check_pool(None, None).is_ok());
        assert!(check_pool(Some("shared"), None).is_ok());
        assert!(check_pool(Some("bench"), Some("bench")).is_ok());
        let on_shared = check_pool(Some("shared"), Some("bench")).unwrap_err().to_string();
        assert!(on_shared.contains("--config=bench"), "{on_shared}");
        let on_bench = check_pool(Some("bench"), None).unwrap_err().to_string();
        assert!(on_bench.contains("without --config=bench"), "{on_bench}");
    }
}
