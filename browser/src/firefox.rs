//! Drives the pinned Firefox (third_party/firefox) over WebDriver BiDi.
//!
//! Firefox serves the protocol itself when it starts with
//! `--remote-debugging-port`: no geckodriver. The protocol is JSON over
//! a WebSocket, as Chrome's DevTools protocol is:
//! https://w3c.github.io/webdriver-bidi/
//!
//! Firefox draws WebGPU with wgpu and compiles WGSL with naga. On Linux
//! it draws on Vulkan; on a Mac it draws on Metal, which no test here
//! reaches (browser/README.md, "Limits").
//!
//! It runs only on the GPU worker: Firefox has no software adapter that
//! draws the page in time. There, as Chrome, it runs without its
//! sandbox (`sandboxless`).

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader};
use std::net::TcpStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use base64::Engine;
use serde_json::{Map, Value, json};
use tungstenite::{Message, WebSocket};

use crate::{POOL, Page, Renderer, WORKER_MARK, check_pool, other, sandboxless};

/// The preferences of the test profile. WebGPU is behind
/// `dom.webgpu.enabled` in Firefox's release builds for Linux
/// (Firefox 162), and the worker's GPU is not on its allow list.
/// Firefox sets the preferences a remote-controlled browser needs
/// itself (`remote.prefs.recommended`).
const PREFS: &[(&str, &str)] = &[
    ("dom.webgpu.enabled", "true"),
    ("gfx.webgpu.ignore-blocklist", "true"),
    ("browser.shell.checkDefaultBrowser", "false"),
    ("datareporting.policy.dataSubmissionEnabled", "false"),
];

/// The Firefox processes that run without their sandbox on the rented
/// worker, by the variables that turn each sandbox off.
const NO_SANDBOX: &[&str] = &[
    "MOZ_DISABLE_CONTENT_SANDBOX",
    "MOZ_DISABLE_GPU_SANDBOX",
    "MOZ_DISABLE_RDD_SANDBOX",
    "MOZ_DISABLE_SOCKET_PROCESS_SANDBOX",
    "MOZ_DISABLE_UTILITY_SANDBOX",
    "MOZ_DISABLE_GMP_SANDBOX",
];

const STDERR_LINES: usize = 200;

/// A running Firefox with one page open.
pub struct Firefox {
    child: Child,
    stderr: Arc<Mutex<VecDeque<String>>>,
    socket: WebSocket<TcpStream>,
    context: String,
    sent: u64,
    scratch: PathBuf,
    /// What the page wrote to the console and the errors it threw,
    /// oldest first.
    pub console: Vec<String>,
}

/// One line of a `log.entryAdded` event, as Chrome's console lines read:
/// an error the page did not catch begins with "uncaught: ".
fn console_line(params: &Value) -> String {
    let text = params["text"].as_str().unwrap_or("").to_string();
    match params["type"].as_str() {
        Some("javascript") => format!("uncaught: {text}"),
        _ => text,
    }
}

/// A BiDi remote value as plain JSON: what Chrome's `returnByValue`
/// gives. A number that JSON cannot hold is null.
fn plain(value: &Value) -> Value {
    let inner = &value["value"];
    match value["type"].as_str() {
        Some("string" | "boolean") => inner.clone(),
        Some("number") => match inner {
            Value::Number(_) => inner.clone(),
            Value::String(s) if s == "-0" => json!(0.0),
            _ => Value::Null,
        },
        Some("array" | "set") => Value::Array(inner.as_array().into_iter().flatten().map(plain).collect()),
        Some("object" | "map") => Value::Object(
            inner
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|pair| {
                    let key = match &pair[0] {
                        Value::String(key) => key.clone(),
                        key => plain(key).as_str()?.to_string(),
                    };
                    Some((key, plain(&pair[1])))
                })
                .collect::<Map<_, _>>(),
        ),
        _ => Value::Null,
    }
}

/// The WebDriver key value of the key with `KeyboardEvent.code` `code`
/// on a US keyboard: Firefox gives the event that code back.
fn key_value(code: &str) -> io::Result<String> {
    let special = match code {
        "Escape" => "\u{E00C}",
        "Enter" => "\u{E007}",
        "Backspace" => "\u{E003}",
        "Tab" => "\u{E004}",
        "Space" => " ",
        "ArrowLeft" => "\u{E012}",
        "ArrowUp" => "\u{E013}",
        "ArrowRight" => "\u{E014}",
        "ArrowDown" => "\u{E015}",
        _ => "",
    };
    if !special.is_empty() {
        return Ok(special.to_string());
    }
    code.strip_prefix("Key")
        .or_else(|| code.strip_prefix("Digit"))
        .filter(|c| c.len() == 1)
        .map(str::to_lowercase)
        .ok_or_else(|| other(format!("{code}: no WebDriver key for it here (browser/src/firefox.rs, key_value)")))
}

impl Firefox {
    /// Starts Firefox, headless, with a window of `width` by `height`
    /// pixels and a blank page. Only on the GPU worker.
    pub fn launch(width: u32, height: u32, renderer: Renderer) -> io::Result<Firefox> {
        if renderer != Renderer::Gpu || env::var_os(WORKER_MARK).is_none() {
            return Err(other(format!(
                "Firefox draws only on the GPU worker ({WORKER_MARK} set) with the gpu renderer: \
                 it has no software adapter that draws the page in time"
            )));
        }
        check_pool(env::var(POOL).ok().as_deref(), env::var(crate::POOL_WANTED).ok().as_deref())?;
        let pool = env::var(POOL).unwrap_or_else(|_| "shared".into());
        let runfiles = runfiles::Runfiles::create().map_err(io::Error::other)?;
        let find = |path: &str| runfiles::rlocation!(runfiles, path).ok_or_else(|| other(format!("{path}: not in runfiles")));
        // Set by the test that uses Firefox, which alone carries it
        // (app/BUILD.bazel, `firefox_smoke_test`): every other browser
        // test sends only Chrome to the worker.
        let named = |name: &str| env::var(name).map_err(|_| other(format!("{name} is not set: give the test @firefox//:firefox and its libraries")));
        let firefox = find(&named("FIREFOX")?)?;
        let libs = find(&named("FIREFOX_LIBS_ROOT")?)?.parent().expect("a file has a directory").to_path_buf();

        let scratch = env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(env::temp_dir)
            .join(format!("ezfs-firefox-{}", std::process::id()));
        let profile = scratch.join("profile");
        fs::create_dir_all(&profile)?;
        let prefs: String = PREFS.iter().map(|(name, value)| format!("user_pref(\"{name}\", {value});\n")).collect();
        fs::write(profile.join("user.js"), prefs)?;

        let library_path = env::join_paths([libs.join("usr/lib/x86_64-linux-gnu"), libs.join("lib/x86_64-linux-gnu")]).map_err(io::Error::other)?;
        let mut command = Command::new(&firefox);
        command
            .env("LD_LIBRARY_PATH", library_path)
            .env("FONTCONFIG_FILE", crate::fonts(&scratch, &libs.join("usr/share/fonts"))?)
            .env("HOME", &scratch)
            // Firefox's own logs of WebGPU: the adapter it chose, and why
            // it refused one.
            .env("MOZ_LOG", env::var("MOZ_LOG").unwrap_or_else(|_| "WebGPU:3".into()));
        if sandboxless(&pool) {
            for name in NO_SANDBOX {
                command.env(name, "1");
            }
        }
        // One process group, as for Chrome: a child left behind can keep
        // the test's output open.
        // SAFETY: only the system call runs between fork and exec.
        unsafe {
            command.pre_exec(|| if libc::setpgid(0, 0) == 0 { Ok(()) } else { Err(io::Error::last_os_error()) });
        }
        let mut child = command
            .args(["--headless", "--no-remote", "--remote-debugging-port=0"])
            .arg("--profile")
            .arg(&profile)
            .args(["--window-size", &format!("{width},{height}")])
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;

        // Firefox announces the protocol's address on its standard error.
        let mut stderr = BufReader::new(child.stderr.take().expect("stderr is piped"));
        let mut seen = String::new();
        let address = loop {
            let mut line = String::new();
            if stderr.read_line(&mut line)? == 0 {
                let status = child.wait()?;
                return Err(other(format!("Firefox ended ({status}) before listening. Its standard error:\n{seen}")));
            }
            if let Some(at) = line.find("WebDriver BiDi listening on ") {
                break line[at + "WebDriver BiDi listening on ".len()..].trim().to_string();
            }
            seen.push_str(&line);
        };
        let kept = Arc::new(Mutex::new(VecDeque::new()));
        thread::spawn({
            let kept = kept.clone();
            move || {
                for line in stderr.lines().map_while(Result::ok) {
                    if env::var_os("FIREFOX_LOG").is_some() {
                        eprintln!("firefox: {line}");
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
            .ok_or_else(|| other(format!("unexpected BiDi address {address}")))?
            .to_string();
        let stream = TcpStream::connect(&host)?;
        stream.set_read_timeout(Some(Duration::from_secs(300)))?;
        let (socket, _) = tungstenite::client(format!("ws://{host}/session"), stream).map_err(|e| other(format!("BiDi handshake: {e}")))?;
        let mut firefox = Firefox { child, stderr: kept, socket, context: String::new(), sent: 0, scratch, console: Vec::new() };
        firefox.call("session.new", json!({"capabilities": {}}))?;
        firefox.call("session.subscribe", json!({"events": ["log.entryAdded"]}))?;
        let tree = firefox.call("browsingContext.getTree", json!({"maxDepth": 0}))?;
        firefox.context = tree["contexts"][0]["context"].as_str().ok_or_else(|| other(format!("Firefox has no page: {tree}")))?.to_string();
        Ok(firefox)
    }

    /// Sends one command and returns its result, recording console
    /// output that arrives in the meantime.
    fn call(&mut self, method: &str, params: Value) -> io::Result<Value> {
        self.sent += 1;
        let id = self.sent;
        let request = json!({"id": id, "method": method, "params": params});
        if let Err(e) = self.socket.send(Message::text(request.to_string())) {
            return Err(self.lost(method, e));
        }
        loop {
            let message = match self.socket.read() {
                Ok(message) => message,
                Err(e) => return Err(self.lost(method, e)),
            };
            let Message::Text(text) = message else { continue };
            let reply: Value = serde_json::from_str(text.as_str())?;
            if reply["method"] == "log.entryAdded" {
                self.console.push(console_line(&reply["params"]));
            }
            if reply["id"] == id {
                return match reply["type"].as_str() {
                    Some("error") => Err(other(format!("{method}: {}: {}", reply["error"], reply["message"]))),
                    _ => Ok(reply["result"].clone()),
                };
            }
        }
    }

    fn lost(&mut self, method: &str, error: tungstenite::Error) -> io::Error {
        let start = Instant::now();
        let ended = loop {
            match self.child.try_wait() {
                Ok(Some(status)) => break format!("Firefox ended: {status}"),
                Ok(None) if start.elapsed() < Duration::from_secs(5) => thread::sleep(Duration::from_millis(50)),
                _ => break "Firefox is still running".to_string(),
            }
        };
        thread::sleep(Duration::from_millis(200));
        let said: Vec<String> = self.stderr.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect();
        other(format!("{method}: {error}\n{ended}. The last {} lines of its standard error:\n{}", said.len(), said.join("\n")))
    }

    /// The GPU memory that this Firefox's processes hold, MiB, as
    /// `nvidia-smi` gives it: none if Firefox draws without the GPU.
    pub fn gpu_mib(&self) -> io::Result<u64> {
        let said = Command::new("nvidia-smi").args(["--query-compute-apps=pid,used_memory", "--format=csv,noheader,nounits"]).output()?;
        let group = self.child.id().to_string();
        // A process's group is the fifth field of /proc/<pid>/stat, after
        // its name in parentheses.
        let ours = |pid: &str| {
            fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|stat| stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(2).map(|g| g == group)))
                .unwrap_or(false)
        };
        Ok(String::from_utf8_lossy(&said.stdout)
            .lines()
            .filter_map(|line| line.split_once(", "))
            .filter(|(pid, _)| ours(pid.trim()))
            .filter_map(|(_, mib)| mib.trim().parse::<u64>().ok())
            .sum())
    }

    /// The last lines Firefox wrote to its standard error: its WebGPU
    /// log among them.
    pub fn stderr(&self) -> Vec<String> {
        self.stderr.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }
}

impl Page for Firefox {
    fn browser(&self) -> &'static str {
        "Firefox"
    }

    fn open(&mut self, url: &str) -> io::Result<()> {
        let context = self.context.clone();
        self.call("browsingContext.navigate", json!({"context": context, "url": url, "wait": "complete"})).map(|_| ())
    }

    fn evaluate(&mut self, expression: &str) -> io::Result<Value> {
        let context = self.context.clone();
        let result = self.call(
            "script.evaluate",
            json!({"expression": expression, "target": {"context": context}, "awaitPromise": true, "resultOwnership": "none"}),
        )?;
        match result["type"].as_str() {
            Some("success") => Ok(plain(&result["result"])),
            _ => Err(other(format!("{expression}: {}", result["exceptionDetails"]["text"].as_str().unwrap_or("threw")))),
        }
    }

    fn key(&mut self, code: &str, down: bool) -> io::Result<()> {
        let context = self.context.clone();
        let kind = if down { "keyDown" } else { "keyUp" };
        let action = json!({"type": "key", "id": "keyboard", "actions": [{"type": kind, "value": key_value(code)?}]});
        self.call("input.performActions", json!({"context": context, "actions": [action]})).map(|_| ())
    }

    fn screenshot(&mut self) -> io::Result<Vec<u8>> {
        let context = self.context.clone();
        let result = self.call("browsingContext.captureScreenshot", json!({"context": context}))?;
        base64::engine::general_purpose::STANDARD.decode(result["data"].as_str().unwrap_or("")).map_err(io::Error::other)
    }

    fn console(&self) -> &[String] {
        &self.console
    }

    fn patience(&self) -> Duration {
        Duration::from_secs(120)
    }
}

impl Drop for Firefox {
    fn drop(&mut self) {
        if thread::panicking() {
            if !self.console.is_empty() {
                eprintln!("The page's console:\n{}", self.console.join("\n"));
            }
            eprintln!("Firefox's standard error, last lines:\n{}", self.stderr().join("\n"));
        }
        match Command::new("nvidia-smi").args(["--query-compute-apps=pid,used_memory", "--format=csv,noheader"]).output() {
            Ok(said) => eprintln!("The GPU's memory by process: {}", String::from_utf8_lossy(&said.stdout).trim().replace('\n', "; ")),
            Err(e) => eprintln!("nvidia-smi: {e}"),
        }
        // SAFETY: a signal to this Firefox's own process group.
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
    use super::*;

    #[test]
    fn remote_values_read_as_plain_json() {
        let value = json!({"type": "object", "value": [
            ["a", {"type": "array", "value": [{"type": "number", "value": 1}, {"type": "number", "value": "NaN"}]}],
            ["b", {"type": "null"}],
            ["c", {"type": "string", "value": "x"}],
        ]});
        assert_eq!(plain(&value), json!({"a": [1, null], "b": null, "c": "x"}));
    }

    #[test]
    fn keys_by_code() {
        assert_eq!(key_value("KeyX").unwrap(), "x");
        assert_eq!(key_value("Escape").unwrap(), "\u{E00C}");
        assert!(key_value("F13").is_err());
    }
}
