//! Drives the pinned headless Chrome over the DevTools protocol.
//!
//! Chrome and every library it links against come from the `chrome`
//! module, so this works on a machine with no browser, display or GPU.
//! WebGPU runs on SwiftShader, a software Vulkan shipped inside Chrome:
//! the real WebGPU implementation, drawn slowly on the CPU. Chrome can
//! also be started without WebGPU, as a browser that has only WebGL2.
//!
//! The protocol is JSON over a WebSocket:
//! https://chromedevtools.github.io/devtools-protocol/

use std::io::{self, BufRead, BufReader};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use base64::Engine;
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

/// What makes Chrome offer a WebGPU adapter without a GPU. SwiftShader
/// stands in for the GPU three times: under ANGLE for drawing the page,
/// as Chrome's own Vulkan for sharing the canvas with the page, and
/// under Dawn for WebGPU itself.
const WEBGPU: &[&str] = &[
    "--enable-unsafe-webgpu",
    "--enable-features=Vulkan",
    "--use-angle=swiftshader",
    "--use-vulkan=swiftshader",
    "--use-webgpu-adapter=swiftshader",
];

/// What leaves Chrome with WebGL2 and no WebGPU: SwiftShader under ANGLE
/// alone. Chrome wants to be told that drawing a page's WebGL on the CPU
/// is intended.
const WEBGL2: &[&str] = &[
    "--use-angle=swiftshader",
    "--enable-unsafe-swiftshader",
    "--disable-features=WebGPU",
];

/// The graphics APIs Chrome offers a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Graphics {
    /// WebGPU, and WebGL2 with it.
    WebGpu,
    /// WebGL2 only, as in a browser without WebGPU.
    WebGl2,
}

/// How long Chrome may take to answer one command. Generous, because a
/// frame drawn on the CPU takes seconds, and many times longer when the
/// machine is busy with other builds.
const PATIENCE: Duration = Duration::from_secs(900);

/// A running Chrome with one page open.
pub struct Chrome {
    child: Child,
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
    pub fn launch(width: u32, height: u32, graphics: Graphics) -> io::Result<Chrome> {
        let runfiles = runfiles::Runfiles::create().map_err(io::Error::other)?;
        let find = |path: &str| {
            runfiles::rlocation!(runfiles, path)
                .ok_or_else(|| other(format!("{path}: not in runfiles")))
        };
        let chrome = find(env!("CHROME"))?;
        let libs = find(env!("LIBS_ROOT"))?
            .parent()
            .expect("a file has a directory")
            .to_path_buf();

        let scratch = env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(env::temp_dir)
            .join(format!("flightsim-chrome-{}", std::process::id()));
        fs::create_dir_all(scratch.join("profile"))?;

        let library_path = env::join_paths(
            [
                libs.join("usr/lib/x86_64-linux-gnu"),
                libs.join("lib/x86_64-linux-gnu"),
            ]
            .into_iter()
            .chain(env::split_paths(
                &env::var_os("LD_LIBRARY_PATH").unwrap_or_default(),
            )),
        )
        .map_err(io::Error::other)?;

        let mut child = Command::new(chrome)
            .args(match graphics {
                Graphics::WebGpu => WEBGPU,
                Graphics::WebGl2 => WEBGL2,
            })
            .arg("--remote-debugging-port=0")
            .arg(format!("--window-size={width},{height}"))
            .arg(format!(
                "--user-data-dir={}",
                scratch.join("profile").display()
            ))
            .arg("about:blank")
            .env("LD_LIBRARY_PATH", library_path)
            .env(
                "FONTCONFIG_FILE",
                fonts(&scratch, &libs.join("usr/share/fonts"))?,
            )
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
                let _ = child.kill();
                return Err(other(format!("Chrome exited before listening:\n{seen}")));
            }
            if let Some(address) = line.trim().strip_prefix("DevTools listening on ") {
                break address.to_string();
            }
            seen.push_str(&line);
        };
        // Keep the pipe drained, or Chrome blocks once it fills.
        thread::spawn(move || {
            for line in stderr.lines().map_while(Result::ok) {
                if env::var_os("CHROME_LOG").is_some() {
                    eprintln!("chrome: {line}");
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
        self.socket
            .send(Message::text(request.to_string()))
            .map_err(|e| other(format!("{method}: {e}")))?;
        loop {
            let message = self
                .socket
                .read()
                .map_err(|e| other(format!("{method}: {e}")))?;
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
                details["exception"]["description"]
                    .as_str()
                    .unwrap_or("threw")
            ))),
            None => Ok(result["result"]["value"].clone()),
        }
    }

    /// Evaluates `expression` until it is truthy, and returns that value.
    /// Fails after `limit`, with what the page logged.
    pub fn wait_for(&mut self, expression: &str, limit: Duration) -> io::Result<Value> {
        let start = Instant::now();
        loop {
            let value = self.evaluate(expression)?;
            let falsy = matches!(&value, Value::Null | Value::Bool(false))
                || value == json!("")
                || value == json!(0);
            if !falsy {
                return Ok(value);
            }
            if start.elapsed() > limit {
                return Err(other(format!(
                    "{expression} still not true after {limit:?}. Console:\n{}",
                    self.console.join("\n")
                )));
            }
            thread::sleep(Duration::from_millis(250));
        }
    }

    /// The page as it is drawn now, as a PNG file.
    pub fn screenshot(&mut self) -> io::Result<Vec<u8>> {
        let result = self.call("Page.captureScreenshot", json!({"format": "png"}))?;
        base64::engine::general_purpose::STANDARD
            .decode(result["data"].as_str().unwrap_or(""))
            .map_err(io::Error::other)
    }
}

impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.scratch);
    }
}
