//! The Steam Deck bundle's one program (README, "Steam Deck"): starts
//! the bundle's server on this machine alone, waits for it to answer,
//! starts the bundle's Chrome full screen on it, and stops the server
//! when Chrome exits.
//!
//! It finds the bundle beside itself:
//!
//! | Path | What |
//! |---|---|
//! | `flightsim` | this program |
//! | `server/flightsim-server` | `//server:opt` |
//! | `site/_main/` | the server's runfiles: the page as shipped, built with -c opt (`?opt`), and all its data; the server's root |
//! | `chrome/` | Chrome for Testing, the full one, of the gallery's version (`@chrome//:full`) |
//! | `lib/` | the shared libraries Chrome links against, from Debian, each by its soname |
//!
//! Nothing is written into the bundle. Chrome's profile, the logs, the
//! telemetry and benchmarks the server keeps, and the libraries Chrome
//! is given go under the data directory: `$XDG_DATA_HOME/flightsim`, or
//! `~/.local/share/flightsim`.
//!
//! The bundle's libraries are a fallback: Chrome is given only those
//! the machine has none of by the same name (`fallback`). The machine's
//! own are newer and belong with its graphics driver, which Chrome
//! loads into the same process: Mesa's Vulkan driver linked against
//! Debian's older libdrm would not load.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use clap::Parser;

#[derive(Parser, Debug)]
#[command(about = "Starts flightsim: its server on this machine alone, and Chrome full screen on it")]
struct Cli {
    /// A window of 1280 by 800 instead of the whole screen
    #[arg(long)]
    windowed: bool,

    /// Start the server only: print its address and serve until stopped
    #[arg(long)]
    no_browser: bool,

    /// The page sends what it runs on, its GPU adapter among it, and how
    /// it runs, every second, to the server, which prints it and keeps it
    /// in the data directory's telemetry/ (README, "Telemetry")
    #[arg(long)]
    telemetry: bool,

    /// Open this address in Chrome instead of the simulator, as
    /// chrome://gpu to see what Chrome makes of the GPU
    #[arg(long)]
    open: Option<String>,

    /// Say where each library Chrome needs comes from and print Chrome's
    /// version, then exit
    #[arg(long)]
    check: bool,

    /// A switch for Chrome after the launcher's own, as
    /// --chrome-arg=--force-device-scale-factor=1.25; repeatable
    #[arg(long = "chrome-arg", allow_hyphen_values = true, value_name = "SWITCH")]
    chrome_args: Vec<String>,

    /// Where Chrome's profile, the logs, telemetry and benchmarks go:
    /// $XDG_DATA_HOME/flightsim, or ~/.local/share/flightsim
    #[arg(long)]
    data_dir: Option<PathBuf>,

    /// Another program to start as Chrome, for tests
    #[arg(long, hide = true)]
    chrome: Option<PathBuf>,
}

/// What makes this Chrome draw WebGPU on the machine's Vulkan driver
/// on Linux, as the WebGPU working group's table of implementations
/// gives it for the GPUs Chrome has not shipped WebGPU on: "Behind a
/// flag. Requires launching the browser from the command line with:
/// `--enable-unsafe-webgpu --ozone-platform=x11 --use-angle=vulkan
/// --enable-features=Vulkan,VulkanFromANGLE`"
/// (https://github.com/gpuweb/gpuweb/wiki/Implementation-Status, Linux,
/// 2026-10-02). AMD's are among them: Chrome's GPU blocklist,
/// `gpu/config/software_rendering_list.json`, entry 186 "Disable webgpu
/// on vk via gl interop", holds WebGPU back on Linux for every GPU but
/// Intel's Gen 12 and later and NVIDIA's, so the Steam Deck's needs
/// `--ignore-gpu-blocklist` besides (`gpu/config/gpu_util.cc` skips the
/// list with it). In Chromium's source (main, 161, 2026-12):
///
/// - `--enable-unsafe-webgpu`: `switches::kEnableUnsafeWebGPU`,
///   `gpu/config/gpu_switches.cc`.
/// - `--ignore-gpu-blocklist`: `switches::kIgnoreGpuBlocklist`, the same file.
/// - `--use-angle=vulkan`: `switches::kUseANGLE` and
///   `kANGLEImplementationVulkanName`, `ui/gl/gl_switches.cc`.
/// - `Vulkan` and `VulkanFromANGLE`: `features::kVulkan` ("Enable
///   Vulkan graphics backend for compositing and rasterization") and
///   `features::kVulkanFromANGLE`, `ui/gl/gl_switches.cc`.
/// - `--ozone-platform=x11`: `switches::kOzonePlatform`,
///   `ui/ozone/public/ozone_switches.cc`. Both of SteamOS's sessions
///   have X11: Desktop Mode's Plasma, and Gaming Mode's gamescope
///   through Xwayland.
///
/// The GPU worker's are the same but for the window (`browser/src/lib.rs`,
/// `GPU_WEBGPU`).
const WEBGPU: &[&str] = &[
    "--enable-unsafe-webgpu",
    "--ignore-gpu-blocklist",
    "--use-angle=vulkan",
    "--enable-features=Vulkan,VulkanFromANGLE",
    "--ozone-platform=x11",
];

/// The rest of Chrome's switches:
///
/// - `--autoplay-policy=no-user-gesture-required`:
///   `switches::kAutoplayPolicy` and `switches::autoplay::
///   kNoUserGestureRequiredPolicy`, `media/base/media_switches.cc`. The
///   engine's sound starts with the pad's first press, which is no user
///   activation in the HTML standard ("activation triggering input
///   event": keys, the mouse, touches). Chrome makes one of a press it
///   sees in `getGamepads()` (`NavigatorGamepad::Gamepads`,
///   `third_party/blink/renderer/modules/gamepad/navigator_gamepad.cc`),
///   but only of a button pressed past 0.9 with the page focused; with
///   this switch the sound does not depend on it.
/// - `--password-store=basic`, `--no-first-run`,
///   `--no-default-browser-check`: `chrome/common/chrome_switches.h`.
///   No KDE wallet asked to open, nothing here has a password; no
///   questions at the start.
const SWITCHES: &[&str] = &[
    "--autoplay-policy=no-user-gesture-required",
    "--password-store=basic",
    "--no-first-run",
    "--no-default-browser-check",
];

/// Where a Linux system keeps its shared libraries: Arch's, which
/// SteamOS is, Debian's and Fedora's. What is in none of them is what
/// Chrome takes from the bundle.
const SYSTEM_LIBRARIES: &[&str] = &[
    "/usr/lib",
    "/usr/lib64",
    "/lib64",
    "/lib",
    "/usr/lib/x86_64-linux-gnu",
    "/lib/x86_64-linux-gnu",
    "/usr/local/lib",
];

/// How long the server has to say it listens, and then to answer.
const PATIENCE: Duration = Duration::from_secs(60);

fn other(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

/// The data directory: `--data-dir`, `$XDG_DATA_HOME/flightsim` (an
/// absolute path only, as the XDG Base Directory Specification says),
/// or `~/.local/share/flightsim`.
fn data_dir(given: Option<PathBuf>, xdg: Option<PathBuf>, home: Option<PathBuf>) -> io::Result<PathBuf> {
    if let Some(dir) = given {
        return Ok(dir);
    }
    if let Some(xdg) = xdg.filter(|dir| dir.is_absolute()) {
        return Ok(xdg.join("flightsim"));
    }
    let home = home.filter(|home| home.is_absolute()).ok_or_else(|| other("neither XDG_DATA_HOME nor HOME is set: give --data-dir"))?;
    Ok(home.join(".local/share/flightsim"))
}

/// The bundle's libraries, by soname, that the system has none of in
/// `system`.
fn missing(bundled: &Path, system: &[PathBuf]) -> io::Result<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(bundled)?.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned())).collect::<io::Result<_>>()?;
    names.sort();
    Ok(names.into_iter().filter(|name| !system.iter().any(|dir| dir.join(name).exists())).collect())
}

/// Makes `into` a directory of links to the bundle's libraries that the
/// system lacks, for Chrome's `LD_LIBRARY_PATH`: the bundle's are a
/// fallback, never in front of the system's. Returns their names.
fn fallback(bundled: &Path, system: &[PathBuf], into: &Path) -> io::Result<Vec<String>> {
    let names = missing(bundled, system)?;
    if into.exists() {
        fs::remove_dir_all(into)?;
    }
    fs::create_dir_all(into)?;
    for name in &names {
        std::os::unix::fs::symlink(bundled.join(name), into.join(name))?;
    }
    Ok(names)
}

fn system_libraries() -> Vec<PathBuf> {
    SYSTEM_LIBRARIES.iter().map(PathBuf::from).collect()
}

/// The page's address on the server at `port`: the page built with
/// -c opt, and the telemetry if asked for.
fn address(port: u16, telemetry: bool) -> String {
    format!("http://127.0.0.1:{port}/?opt{}", if telemetry { "&telemetry" } else { "" })
}

/// Chrome's switches, but for its program: the launcher's, then the
/// ones given.
fn chrome_args(cli: &Cli, profile: &Path, url: &str) -> io::Result<Vec<String>> {
    if let Some(bad) = cli.chrome_args.iter().find(|arg| arg.starts_with("--no-sandbox") || arg.starts_with("--disable-setuid-sandbox")) {
        return Err(other(format!("{bad}: Chrome runs with its sandbox")));
    }
    let mut args: Vec<String> = WEBGPU.iter().chain(SWITCHES).map(|s| s.to_string()).collect();
    args.push(format!("--user-data-dir={}", profile.display()));
    if cli.windowed {
        args.push("--window-size=1280,800".into());
    } else {
        // `switches::kKioskMode` (chrome/common/chrome_switches.h) and
        // `switches::kStartFullscreen` (content/public/common/
        // content_switches.cc): the whole screen, nothing of Chrome's
        // own on it.
        args.push("--kiosk".into());
        args.push("--start-fullscreen".into());
    }
    // `switches::kApp` (chrome/common/chrome_switches.h): a window of
    // the page alone, with no tabs or address bar.
    args.push(format!("--app={url}"));
    args.extend(cli.chrome_args.iter().cloned());
    Ok(args)
}

/// Asks the server at `port` for its page until it answers 200, for
/// `patience` at most.
fn wait_for_answer(port: u16, patience: Duration) -> io::Result<()> {
    let start = Instant::now();
    loop {
        let answer = (|| -> io::Result<String> {
            let mut stream = TcpStream::connect(("127.0.0.1", port))?;
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            stream.write_all(b"GET / HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n")?;
            let mut status = [0; 12];
            stream.read_exact(&mut status)?;
            Ok(String::from_utf8_lossy(&status).into_owned())
        })();
        match answer {
            Ok(status) if status.ends_with(" 200") => return Ok(()),
            Ok(status) if start.elapsed() > patience => return Err(other(format!("the server answers {status:?}, not 200"))),
            Err(e) if start.elapsed() > patience => return Err(other(format!("the server does not answer: {e}"))),
            _ => thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// A child that is sent SIGTERM when this process ends, however it
/// ends: Steam stops a game by stopping the program it started.
fn dies_with_us(command: &mut Command) -> &mut Command {
    // SAFETY: between fork and exec only the system call is made.
    unsafe {
        command.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        })
    }
}

/// The server, running, and the port it listens on.
struct Server {
    child: Child,
    port: u16,
}

impl Server {
    /// Starts the bundle's server on the loopback interface, on a port
    /// it picks, and waits until it answers. Its output goes to this
    /// program's and to `log`.
    fn start(bundle: &Path, data: &Path, log: &Path) -> io::Result<Server> {
        let program = bundle.join("server/flightsim-server");
        let mut child = dies_with_us(
            Command::new(&program)
                // Port 0: any free one, which the server says.
                .args(["0", "--address", "127.0.0.1"])
                .arg("--telemetry-dir")
                .arg(data.join("telemetry"))
                .arg("--perf-dir")
                .arg(data.join("perf"))
                // The server's root is its directory: its tars' paths
                // are compiled in relative to it (SITE_TARS).
                .current_dir(bundle.join("site/_main"))
                .stdin(Stdio::null())
                .stdout(Stdio::piped()),
        )
        .spawn()
        .map_err(|e| other(format!("{}: {e}", program.display())))?;
        let stdout = child.stdout.take().expect("piped");
        let mut log = fs::File::create(log)?;
        let (found, port) = mpsc::channel();
        thread::spawn(move || {
            let mut found = Some(found);
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                println!("{line}");
                let _ = writeln!(log, "{line}");
                let listening = line
                    .strip_prefix("flightsim at http://localhost:")
                    .and_then(|rest| rest.split('/').next())
                    .and_then(|port| port.parse::<u16>().ok());
                if let (Some(port), Some(sender)) = (listening, found.take()) {
                    let _ = sender.send(port);
                }
            }
        });
        let mut server = Server { child, port: 0 };
        server.port = match port.recv_timeout(PATIENCE) {
            Ok(port) => port,
            Err(_) => {
                let status = server.child.try_wait()?;
                return Err(other(format!(
                    "the server did not say it was listening within {} s; it {}",
                    PATIENCE.as_secs(),
                    status.map_or("is still running".to_string(), |s| format!("exited, {s}"))
                )));
            }
        };
        wait_for_answer(server.port, PATIENCE)?;
        Ok(server)
    }

    /// Stops the server: SIGTERM, and SIGKILL if it has not gone in five seconds.
    fn stop(mut self) -> io::Result<()> {
        if self.child.try_wait()?.is_some() {
            return Ok(());
        }
        // SAFETY: a signal to our own child, which has not been waited for.
        unsafe { libc::kill(self.child.id() as libc::pid_t, libc::SIGTERM) };
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if self.child.try_wait()?.is_some() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
        self.child.kill()?;
        self.child.wait().map(|_| ())
    }
}

/// Chrome with the bundle's libraries that the system lacks, which it
/// says on standard output.
fn chrome_command(bundle: &Path, data: &Path, given: Option<&Path>) -> io::Result<Command> {
    let program = given.map(Path::to_path_buf).unwrap_or_else(|| bundle.join("chrome/chrome"));
    let libraries = data.join("lib");
    let taken = fallback(&bundle.join("lib"), &system_libraries(), &libraries)?;
    println!(
        "libraries from the bundle, which the system has not got: {}",
        if taken.is_empty() { "none".to_string() } else { taken.join(" ") }
    );
    let path = env::join_paths(std::iter::once(libraries).chain(env::split_paths(&env::var_os("LD_LIBRARY_PATH").unwrap_or_default())))
        .map_err(io::Error::other)?;
    let mut command = Command::new(program);
    command.env("LD_LIBRARY_PATH", path);
    Ok(command)
}

fn run(cli: Cli) -> io::Result<ExitCode> {
    let exe = env::current_exe()?;
    let bundle = exe.parent().ok_or_else(|| other("the launcher has no directory"))?.to_path_buf();
    if !bundle.join("site/_main").is_dir() {
        return Err(other(format!("{}: not the bundle's directory (no site/_main beside the launcher)", bundle.display())));
    }
    let data = data_dir(cli.data_dir.clone(), env::var_os("XDG_DATA_HOME").map(PathBuf::from), env::var_os("HOME").map(PathBuf::from))?;
    fs::create_dir_all(&data)?;

    if cli.check {
        let status = chrome_command(&bundle, &data, cli.chrome.as_deref())?.arg("--version").status()?;
        return Ok(if status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE });
    }

    let server = Server::start(&bundle, &data, &data.join("server.log"))?;
    let url = cli.open.clone().unwrap_or_else(|| address(server.port, cli.telemetry));
    println!("flightsim at {url}");
    if cli.no_browser {
        let mut child = server.child;
        let status = child.wait()?;
        return Ok(if status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE });
    }

    let log = data.join("chrome.log");
    println!("Chrome's output: {}", log.display());
    let args = chrome_args(&cli, &data.join("chrome"), &url)?;
    let log = fs::File::create(&log)?;
    let chrome = dies_with_us(
        chrome_command(&bundle, &data, cli.chrome.as_deref())?
            .args(&args)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log),
    )
    .spawn();
    let status = match chrome {
        Ok(mut chrome) => chrome.wait(),
        Err(e) => Err(e),
    };
    server.stop()?;
    let status = status?;
    println!("Chrome exited, {status}; the server is stopped");
    Ok(if status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("flightsim: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from(env::var_os("TEST_TMPDIR").expect("run by bazel")).join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_data_directory_is_the_users() {
        let home = Some(PathBuf::from("/home/deck"));
        assert_eq!(data_dir(None, None, home.clone()).unwrap(), PathBuf::from("/home/deck/.local/share/flightsim"));
        assert_eq!(data_dir(None, Some("/data".into()), home.clone()).unwrap(), PathBuf::from("/data/flightsim"));
        // A relative XDG_DATA_HOME is to be ignored.
        assert_eq!(data_dir(None, Some("data".into()), home.clone()).unwrap(), PathBuf::from("/home/deck/.local/share/flightsim"));
        assert_eq!(data_dir(Some("/x".into()), Some("/data".into()), home).unwrap(), PathBuf::from("/x"));
        assert!(data_dir(None, None, None).is_err());
    }

    /// Only what the system lacks is taken from the bundle, and the
    /// directory Chrome is given holds nothing else, whatever it held.
    #[test]
    fn the_bundles_libraries_are_a_fallback() {
        let dir = scratch("fallback");
        let (bundled, system, into) = (dir.join("bundle/lib"), dir.join("usr/lib"), dir.join("data/lib"));
        for (dir, names) in [(&bundled, &["libdrm.so.2", "libcups.so.2", "libnss3.so"][..]), (&system, &["libdrm.so.2", "libnss3.so"][..])] {
            fs::create_dir_all(dir).unwrap();
            for name in names {
                fs::write(dir.join(name), name).unwrap();
            }
        }
        fs::create_dir_all(&into).unwrap();
        fs::write(into.join("libstale.so.1"), "").unwrap();
        assert_eq!(fallback(&bundled, &[system.clone(), dir.join("nowhere")], &into).unwrap(), vec!["libcups.so.2"]);
        let mut there: Vec<_> = fs::read_dir(&into).unwrap().map(|e| e.unwrap().file_name()).collect();
        there.sort();
        assert_eq!(there, vec!["libcups.so.2"]);
        assert_eq!(fs::read_to_string(into.join("libcups.so.2")).unwrap(), "libcups.so.2");
        // A system with nothing: everything from the bundle.
        assert_eq!(fallback(&bundled, &[], &into).unwrap().len(), 3);
    }

    #[test]
    fn chrome_keeps_its_sandbox_and_opens_the_page_in_an_app_window() {
        let cli = Cli::parse_from(["flightsim", "--chrome-arg=--force-device-scale-factor=1.25"]);
        let args = chrome_args(&cli, Path::new("/d/chrome"), &address(4242, false)).unwrap();
        assert!(args.contains(&"--app=http://127.0.0.1:4242/?opt".to_string()), "{args:?}");
        assert!(args.contains(&"--kiosk".to_string()));
        assert!(args.contains(&"--user-data-dir=/d/chrome".to_string()));
        assert_eq!(args.last().unwrap(), "--force-device-scale-factor=1.25");
        assert!(!args.iter().any(|a| a.contains("sandbox")), "{args:?}");
        let windowed = chrome_args(&Cli::parse_from(["flightsim", "--windowed", "--telemetry"]), Path::new("/p"), &address(1, true)).unwrap();
        assert!(!windowed.contains(&"--kiosk".to_string()) && windowed.contains(&"--window-size=1280,800".to_string()));
        assert!(windowed.contains(&"--app=http://127.0.0.1:1/?opt&telemetry".to_string()));
        for bad in ["--no-sandbox", "--disable-setuid-sandbox"] {
            let cli = Cli::parse_from(["flightsim", "--chrome-arg", bad]);
            assert!(chrome_args(&cli, Path::new("/p"), "x").is_err(), "{bad}");
        }
    }

    /// Waiting gives up on a port nothing answers on, and says so.
    #[test]
    fn waiting_for_a_server_that_is_not_there_ends() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let error = wait_for_answer(port, Duration::from_millis(200)).unwrap_err();
        assert!(error.to_string().contains("does not answer"), "{error}");
    }
}
