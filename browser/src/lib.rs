//! Drives the pinned headless Chrome over the DevTools protocol.
//!
//! Chrome and every library it links against come from the `chrome`
//! module, so this works on a machine with no browser or display. It
//! draws with SwiftShader, a software Vulkan shipped inside Chrome: the
//! real WebGPU implementation, drawn slowly on the CPU.
//!
//! The protocol is JSON over a WebSocket:
//! https://chromedevtools.github.io/devtools-protocol/

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader};
use std::net::TcpStream;
use std::os::fd::{AsRawFd, RawFd};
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

/// Chrome's arguments about its sandbox: none, so that it has one,
/// unless this process is root and the build says that the action opens
/// only our own pages (`CHROME_ENV`, gallery/browser.bzl). Chrome refuses
/// to start as root with its sandbox. BuildBuddy's actions run as root,
/// and as another user Chrome finds no user namespaces on some of its
/// machines ("No usable sandbox!").
fn sandbox(root: bool, allowed: bool) -> &'static [&'static str] {
    if root && allowed { &["--no-sandbox"] } else { &[] }
}

/// What to do about a Chrome that ended with `seen` on its standard
/// error, if the system refused it its sandbox.
fn advice(seen: &str) -> &'static str {
    if !seen.contains("No usable sandbox") {
        return "";
    }
    "\nThis system does not let Chrome make its sandbox, which needs unprivileged user namespaces.
Ubuntu 23.10 and later: the setting is kernel.apparmor_restrict_unprivileged_userns (1 blocks them).
Other systems: user.max_user_namespaces (0 blocks them), or the limits of the container.
browser/README.md, \"Sandbox\", says how to permit them.\n"
}

/// How many of the last lines of Chrome's standard error are kept, for
/// when it dies.
const STDERR_LINES: usize = 200;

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

/// How many Chromes this process has started: each has a scratch
/// directory of its own.
static LAUNCHES: AtomicU64 = AtomicU64::new(0);

/// A running Chrome with one page open.
pub struct Chrome {
    child: Child,
    /// Closed when this process ends, however it does: see `guard`.
    _alive: io::PipeWriter,
    /// The last `STDERR_LINES` lines Chrome wrote to its standard error,
    /// which say why it went away when it does.
    stderr: Arc<Mutex<VecDeque<String>>>,
    socket: WebSocket<TcpStream>,
    session: String,
    sent: u64,
    scratch: PathBuf,
    /// What the page wrote to the console and the exceptions it threw,
    /// oldest first.
    pub console: Vec<String>,
}

fn other(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

/// Leaves a process in this one's group that kills the group when the
/// other end of the pipe `ends` closes. A process that is killed drops
/// nothing, and its Chrome would draw on without it: a test past its time,
/// a capture stopped by hand.
///
/// # Safety
///
/// For a child between fork and exec: only system calls.
unsafe fn guard(ends: RawFd) -> io::Result<()> {
    unsafe {
        match libc::fork() {
            -1 => Err(io::Error::last_os_error()),
            0 => {
                // A `pkill` of the launcher's name reaches this copy of it too.
                let mut all = std::mem::zeroed();
                libc::sigfillset(&mut all);
                libc::sigprocmask(libc::SIG_BLOCK, &all, std::ptr::null_mut());
                // Hold nothing else open: not Chrome's standard error, nor
                // what tells `spawn` that the exec went well.
                let (first, last) = (ends as libc::c_uint, libc::c_uint::MAX);
                if first > 0 {
                    libc::syscall(libc::SYS_close_range, 0, first - 1, 0);
                }
                libc::syscall(libc::SYS_close_range, first + 1, last, 0);
                let mut byte = 0u8;
                while libc::read(ends, (&raw mut byte).cast(), 1) < 0 {}
                libc::kill(0, libc::SIGKILL);
                libc::_exit(0)
            }
            _ => Ok(()),
        }
    }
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
    /// blank page.
    pub fn launch(width: u32, height: u32) -> io::Result<Chrome> {
        let runfiles = runfiles::Runfiles::create().map_err(io::Error::other)?;
        let find = |path: &str| {
            runfiles::rlocation!(runfiles, path)
                .ok_or_else(|| other(format!("{path}: not in runfiles")))
        };
        let chrome = find(env!("CHROME"))?;
        let scratch = env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(env::temp_dir)
            .join(format!("ezfs-chrome-{}-{}", std::process::id(), LAUNCHES.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(scratch.join("profile"))?;

        let mut command = Command::new(chrome);
        // Chrome's libraries and fonts are the chrome module's.
        let libs = find(env!("LIBS_ROOT"))?.parent().expect("a file has a directory").to_path_buf();
        let library_path = env::join_paths(
            [libs.join("usr/lib/x86_64-linux-gnu"), libs.join("lib/x86_64-linux-gnu")]
                .into_iter()
                .chain(env::split_paths(&env::var_os("LD_LIBRARY_PATH").unwrap_or_default())),
        )
        .map_err(io::Error::other)?;
        command
            .env("LD_LIBRARY_PATH", library_path)
            .env("FONTCONFIG_FILE", fonts(&scratch, &libs.join("usr/share/fonts"))?);
        // Keep Chrome and its children in one process group. A surviving child can keep the test output open.
        let (ends, alive) = io::pipe()?;
        // SAFETY: Only system calls run between fork and exec.
        unsafe {
            let ends = ends.as_raw_fd();
            command.pre_exec(move || if libc::setpgid(0, 0) == 0 { guard(ends) } else { Err(io::Error::last_os_error()) });
        }
        let mut child = command
            .args(SOFTWARE_WEBGPU)
            // SAFETY: The system call has no conditions and cannot fail.
            .args(sandbox(unsafe { libc::geteuid() } == 0, env::var_os("CHROME_ROOT_WITHOUT_SANDBOX").is_some()))
            // Set CHROME_TRACE_SECONDS to write a startup trace to chrome-trace.json in the test outputs.
            // The browser process records the trace even if the page stops responding.
            .args(env::var("CHROME_TRACE_SECONDS").ok().filter(|s| s.parse::<u32>().is_ok()).map(|seconds| {
                let out = env::var_os("TEST_UNDECLARED_OUTPUTS_DIR").map(PathBuf::from).unwrap_or_else(env::temp_dir);
                vec![
                    // The main threads' tasks, the GPU process's and
                    // WebGPU's: what a stall is made of. With blink and
                    // v8 a trace of 4 minutes was 228 MB.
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
                return Err(other(format!("Chrome {ended} before listening. Its standard error:\n{seen}{}", advice(&seen))));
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
            _alive: alive,
            stderr: kept,
            socket,
            session: String::new(),
            sent: 0,
            scratch,
            console: Vec::new(),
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

    /// A DevTools command by name, for what has no method here: its result.
    pub fn devtools(&mut self, method: &str, params: Value) -> io::Result<Value> {
        self.call(method, params)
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

    /// How long to wait for a page to load or to draw before taking it
    /// for broken: drawn on the CPU of a busy machine it can take many
    /// minutes.
    pub fn patience(&self) -> Duration {
        PATIENCE
    }

    /// Evaluates `expression` until it is truthy, and returns that value.
    /// Fails after `limit`, with what the page logged.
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

impl Drop for Chrome {
    fn drop(&mut self) {
        // A failing test says what its page logged.
        if thread::panicking() && !self.console.is_empty() {
            eprintln!("The page's console:\n{}", self.console.join("\n"));
        }
        // The whole group: Chrome's other processes with it.
        // SAFETY: the group is the one this Chrome was started as.
        unsafe {
            libc::killpg(self.child.id() as libc::pid_t, libc::SIGKILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.scratch);
    }
}

#[cfg(test)]
mod tests {
    use super::advice;

    #[test]
    fn a_blocked_sandbox_is_named_and_no_other_failure() {
        // What Chrome says where user namespaces are off.
        let seen = "[1225/190000.1:FATAL:content/browser/zygote_host/zygote_host_impl_linux.cc:128] No usable sandbox! If you are running on Ubuntu 23.10+";
        assert!(advice(seen).contains("kernel.apparmor_restrict_unprivileged_userns"));
        assert_eq!(advice("error while loading shared libraries: libnss3.so"), "");
    }
}
