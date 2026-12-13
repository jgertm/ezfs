//! The session record while the program flies: always on, with no
//! setting (record/README.md). The simulator writes its tape on the
//! frame thread (`app::native::Sim::record`); here a writer thread
//! takes each full buffer, compresses it into the session's chunk
//! files, keeps the files within `CAP`, and gives the empty buffer
//! back. The frame thread swaps buffers and sends them: no allocation,
//! no file, no wait. A sender thread sends complete chunks to a server
//! where `record.toml` names one (`upload`), and keeps trying at
//! intervals while the server cannot be reached.
//!
//! Where: `ezfs/records/<session>/` in the data directory
//! (`~/.local/share/ezfs/records/` on the Deck). Each session keeps
//! the program's release it ran (`builds`).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::JoinHandle;
use std::time::Duration;

use app::native::Sim;
use record::files::{self, ChunkWriter};
use record::{Header, Item};

/// The most the records take on disk, bytes: the oldest chunks go
/// first. A frame takes at most 64 bytes on disk
/// (app/tests/headless_replay.rs), 14 MB an hour at 60 frames a second:
/// 1 GiB holds at least 75 hours of flight; on a 90 Hz Deck, which
/// runs some 85 frames a second, some 60 (record/README.md).
pub const CAP: u64 = 1 << 30;

/// The buffers that go round between the frame thread and the writer.
const BUFFERS: usize = 3;

enum Message {
    Items(Vec<u8>, Option<usize>),
    End,
}

pub struct Recorder {
    to_writer: SyncSender<Message>,
    empties: Receiver<Vec<u8>>,
    writer: Option<JoinHandle<()>>,
    /// Buffers taken while no empty one was back: the writer was behind.
    pub late: u32,
}

/// The records' directory: `ezfs/records` in the data directory.
pub fn root() -> PathBuf {
    crate::data_dir().join("records")
}

/// The session's name: its start, UTC, and the process.
pub fn session_name(utc_ms: f64) -> String {
    format!("{}-{:x}", record::stamp(utc_ms), std::process::id())
}

/// The installed release the program runs from, if it runs from the
/// Deck's download (`versions/<release>/`), and that directory.
pub fn release() -> Option<(String, PathBuf)> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let mut dir = exe.parent()?;
    while let Some(parent) = dir.parent() {
        if parent.file_name().is_some_and(|n| n == "versions") {
            return Some((dir.file_name()?.to_string_lossy().into_owned(), dir.to_path_buf()));
        }
        dir = parent;
    }
    None
}

impl Recorder {
    /// Starts to record `sim`'s session in `root`.
    pub fn start(sim: &mut Sim, root: &Path, mut header: Header) -> Result<Recorder, String> {
        std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
        // Chunks a program that stopped left open are complete as they are.
        for session in files::sessions(root) {
            for chunk in session.chunks.iter().filter(|c| !c.done) {
                let _ = std::fs::rename(&chunk.path, chunk.path.with_extension(files::DONE));
            }
        }
        let (to_writer, from_frames) = mpsc::sync_channel(BUFFERS + 1);
        let (to_frames, empties) = mpsc::sync_channel(BUFFERS);
        for _ in 0..BUFFERS - 1 {
            let _ = to_frames.send(Vec::with_capacity(record::TAPE_BYTES));
        }
        let dir = root.join(&header.session);
        let root = root.to_path_buf();
        header.chunk = 0;
        let writer = std::thread::Builder::new()
            .name("record".into())
            .spawn(move || write(from_frames, to_frames, &root, &dir, header))
            .map_err(|e| e.to_string())?;
        sim.record();
        Ok(Recorder { to_writer, empties, writer: Some(writer), late: 0 })
    }

    /// After a frame: the tape's buffer to the writer when it is full,
    /// for an empty one.
    pub fn after_frame(&mut self, sim: &mut Sim) {
        if !sim.tape_full() {
            return;
        }
        match self.empties.try_recv() {
            Ok(empty) => {
                if let Some((items, chunk)) = sim.swap_tape(empty) {
                    let _ = self.to_writer.try_send(Message::Items(items, chunk));
                }
            }
            // The tape grows until a buffer is back.
            Err(_) => self.late += 1,
        }
    }

    /// The last items, and the chunk ended: when the flight ends.
    pub fn finish(mut self, sim: &mut Sim) {
        if let Some((items, chunk)) = sim.swap_tape(Vec::new()) {
            let _ = self.to_writer.send(Message::Items(items, chunk));
        }
        let _ = self.to_writer.send(Message::End);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
        if let Some((frames, total, longest)) = sim.record_cost() {
            crate::log::line(&format!(
                "record: {frames} frames, {:.1} us a frame on average, {:.0} us the longest, {} buffers late",
                total as f64 / frames.max(1) as f64 / 1000.0,
                longest as f64 / 1000.0,
                self.late
            ));
        }
    }
}

/// The writer thread: each buffer into the chunk it belongs to.
fn write(from_frames: Receiver<Message>, to_frames: SyncSender<Vec<u8>>, root: &Path, dir: &Path, header: Header) {
    let mut chunk: Option<ChunkWriter> = None;
    let mut next = 0u32;
    let mut failed = false;
    let end = |chunk: &mut Option<ChunkWriter>| {
        if let Some(open) = chunk.take()
            && let Err(e) = open.finish()
        {
            crate::log::line(&format!("record: a chunk not ended: {e}"));
        }
        files::prune(root, CAP);
    };
    while let Ok(message) = from_frames.recv() {
        let (items, at) = match message {
            Message::Items(items, at) => (items, at),
            Message::End => break,
        };
        let (before, after) = items.split_at(at.unwrap_or(items.len()));
        if !failed {
            if let Some(open) = chunk.as_mut()
                && !before.is_empty()
                && let Err(e) = open.write(before)
            {
                crate::log::line(&format!("record: not written: {e}"));
                failed = true;
            }
            if at.is_some() {
                end(&mut chunk);
                // The chunk's start is its key item's time.
                let from = match record::first(after) {
                    Some(Item::Key(key)) => key.utc,
                    _ => app::native::utc_ms(),
                };
                match ChunkWriter::create(dir, &Header { chunk: next, from, ..header.clone() }) {
                    Ok(open) => chunk = Some(open),
                    Err(e) => {
                        crate::log::line(&format!("record: no chunk: {e}"));
                        failed = true;
                    }
                }
                next += 1;
            }
            if let Some(open) = chunk.as_mut()
                && !after.is_empty()
                && let Err(e) = open.write(after)
            {
                crate::log::line(&format!("record: not written: {e}"));
                failed = true;
            }
        }
        let _ = to_frames.try_send(items);
    }
    end(&mut chunk);
}

/// Where the sender finds its server and its token: `ezfs/record.toml`
/// in `$XDG_CONFIG_HOME`, or in `~/.config`. Without the file nothing
/// is sent.
pub fn config_path() -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    config.join("ezfs/record.toml")
}

#[derive(serde::Deserialize)]
struct Config {
    /// The server, `http://host:port`.
    server: String,
    /// This machine's token, which the server knows by its hash.
    token: String,
}

/// How often the sender looks for chunks to send.
const SEND_EVERY: Duration = Duration::from_secs(60);

/// Starts the sender, where `record.toml` names a server.
/// The server, as `host:port`, and the token that `record.toml` names,
/// if it names one.
fn config() -> Option<(String, String)> {
    let text = std::fs::read_to_string(config_path()).ok()?;
    let config: Config = match toml::from_str(&text) {
        Ok(config) => config,
        Err(e) => {
            crate::log::line(&format!("record: record.toml: {e}"));
            return None;
        }
    };
    let Some(server) = config.server.strip_prefix("http://").map(|s| s.trim_end_matches('/').to_string()) else {
        crate::log::line("record: record.toml: the server must be http://host:port");
        return None;
    };
    Some((server, config.token))
}

/// How long a send at the program's end waits for the server to answer
/// the connection: a server that is not there delays the end by no more.
const END_CONNECT: Duration = Duration::from_secs(2);

/// Sends the chunks not yet sent once, at the program's end: its last
/// chunk is complete only now. Where the server cannot be reached, the
/// chunks go at a later start.
pub fn send_at_end(root: &Path) {
    let Some((server, token)) = config() else { return };
    match send_all(root, &server, &token, END_CONNECT) {
        Ok(0) => {}
        Ok(n) => crate::log::line(&format!("record: {n} chunks sent at the end")),
        Err(e) => crate::log::line(&format!("record: not sent at the end: {e}")),
    }
}

pub fn upload(root: PathBuf) {
    let Some((server, token)) = config() else { return };
    crate::log::line("record: chunks go to the server record.toml names");
    let _ = std::thread::Builder::new().name("record upload".into()).spawn(move || {
        let mut said = None;
        loop {
            std::thread::sleep(Duration::from_secs(10));
            let outcome = send_all(&root, &server, &token, Duration::from_secs(5));
            // Each change of outcome to the log, not each try.
            let line = match &outcome {
                Ok(0) => None,
                Ok(n) => Some(format!("record: {n} chunks sent")),
                Err(e) => Some(format!("record: not sent: {e}")),
            };
            if line.is_some() && line != said {
                crate::log::line(line.as_deref().unwrap_or_default());
            }
            said = line;
            std::thread::sleep(SEND_EVERY);
        }
    });
}

/// Sends each complete chunk not yet sent; how many were sent.
fn send_all(root: &Path, server: &str, token: &str, connect: Duration) -> Result<usize, String> {
    let mut sent = 0;
    for session in files::sessions(root) {
        for chunk in session.chunks.iter().filter(|c| c.done && !c.sent) {
            let body = std::fs::read(&chunk.path).map_err(|e| e.to_string())?;
            let path = format!("/records/{}/{}", session.name, files::chunk_name(chunk.header.chunk, files::DONE));
            let status = post(server, &path, token, &body, connect)?;
            if !(200..300).contains(&status) {
                return Err(format!("the server answered {status}"));
            }
            std::fs::write(chunk.path.with_extension(files::SENT), b"").map_err(|e| e.to_string())?;
            sent += 1;
        }
    }
    Ok(sent)
}

/// One HTTP/1.1 POST over plain TCP: the status code.
fn post(server: &str, path: &str, token: &str, body: &[u8], connect: Duration) -> Result<u16, String> {
    use std::io::{Read, Write};
    use std::net::ToSocketAddrs;
    let address = server.to_socket_addrs().map_err(|e| format!("{server}: {e}"))?.next().ok_or(format!("{server}: no address"))?;
    let mut stream = std::net::TcpStream::connect_timeout(&address, connect).map_err(|e| format!("{server}: {e}"))?;
    stream.set_write_timeout(Some(Duration::from_secs(60))).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(60))).map_err(|e| e.to_string())?;
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {server}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body)).map_err(|e| format!("{server}: {e}"))?;
    let mut answer = [0u8; 64];
    let n = stream.read(&mut answer).map_err(|e| format!("{server}: {e}"))?;
    let line = std::str::from_utf8(&answer[..n]).unwrap_or("");
    line.split_whitespace().nth(1).and_then(|code| code.parse().ok()).ok_or(format!("{server}: no HTTP answer"))
}

/// Keeps the release a session runs from beside the records, so that a
/// replay can run it after the installer has removed it: each file
/// hard-linked under `ezfs/builds/<release>/` in the data directory,
/// which takes no space while the installer keeps its own. A release
/// that no session on disk names goes. On a thread of its own, a
/// minute after the start.
pub fn keep_build(records: PathBuf) {
    let Some((release, from)) = release() else { return };
    let builds = crate::data_dir().join("builds");
    let _ = std::thread::Builder::new().name("record builds".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        let kept = builds.join(&release);
        if !kept.join(".complete").exists() {
            let _ = std::fs::remove_dir_all(&kept);
            match link_tree(&from, &kept).and_then(|()| std::fs::write(kept.join(".complete"), b"")) {
                Ok(()) => crate::log::line(&format!("record: release {release} kept")),
                Err(e) => crate::log::line(&format!("record: release {release} not kept: {e}")),
            }
        }
        let named: std::collections::BTreeSet<String> = files::sessions(&records).iter().flat_map(|s| s.chunks.iter().map(|c| c.header.release.clone())).collect();
        if let Ok(entries) = std::fs::read_dir(&builds) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name != release && !named.contains(&name) {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
    });
}

fn link_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            link_tree(&entry.path(), &target)?;
        } else if kind.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(entry.path())?, &target)?;
        } else {
            std::fs::hard_link(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_are_named_by_their_start() {
        let name = session_name(1_796_206_272_345.0);
        assert!(name.starts_with("20261202T101112Z-"));
        assert!(files::session_name_ok(&name));
    }

    /// A chunk goes to a server as one POST with the token, and the
    /// status comes back.
    #[test]
    fn a_chunk_is_posted() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let server = listener.local_addr().unwrap().to_string();
        let got = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            while !request.ends_with(b"body") {
                let n = stream.read(&mut buffer).unwrap();
                request.extend_from_slice(&buffer[..n]);
            }
            stream.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n").unwrap();
            String::from_utf8(request).unwrap()
        });
        assert_eq!(post(&server, "/records/s/00000.rec", "secret", b"body", Duration::from_secs(5)), Ok(201));
        let request = got.join().unwrap();
        assert!(request.starts_with("POST /records/s/00000.rec HTTP/1.1\r\n"));
        assert!(request.contains("Authorization: Bearer secret\r\n"));
        assert!(request.contains("Content-Length: 4\r\n"));
    }
}
