//! Makes the keeper's kit: what times the scene page on a rented host
//! before the keeper takes it (README, "The page time").
//!
//! The kit holds the pinned Chrome and its libraries, a server, the
//! script that runs them (`probe.sh`), and the part of the scene site
//! that one scene fetches. This tool finds that part: it opens the
//! scene in Chrome on the software renderer against the scene server,
//! which prints each file that the page asks for.

use std::collections::BTreeSet;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use clap::Parser;

#[derive(Parser)]
struct Cli {
    /// The scene server, with its site in its runfiles
    #[arg(long)]
    server: PathBuf,
    /// The server that the kit carries: it serves a plain directory
    #[arg(long)]
    plain_server: PathBuf,
    /// chrome-headless-shell; the kit takes all files of its directory
    #[arg(long)]
    chrome: PathBuf,
    /// The ROOT file of Chrome's libraries; the kit takes its directory
    #[arg(long)]
    libs_root: PathBuf,
    /// The script that times the page on a host
    #[arg(long)]
    script: PathBuf,
    /// The query of the scene, as the script gives it
    #[arg(long)]
    query: String,
    /// The kit: a gzip tar
    #[arg(long)]
    out: PathBuf,
}

fn other(e: impl ToString) -> io::Error {
    io::Error::other(e.to_string())
}

/// The paths the page fetched for `query`, from the request lines of the
/// scene server (`--log-requests`: status, bytes, address).
fn fetched(server: &Path, query: &str) -> io::Result<(PathBuf, BTreeSet<String>, u16, impl FnOnce())> {
    let executable = server.canonicalize()?;
    let mut root = executable.clone().into_os_string();
    root.push(".runfiles/_main");
    let root = PathBuf::from(root);
    let mut child = Command::new(&executable).args(["0", "--address", "127.0.0.1", "--log-requests"]).current_dir(&root).stdout(Stdio::piped()).spawn()?;
    let stdout = child.stdout.take().expect("piped");
    let (port_found, port) = mpsc::channel();
    let (line_read, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            match line.strip_prefix("ezfs at http://localhost:").and_then(|rest| rest.split('/').next()).and_then(|port| port.parse::<u16>().ok()) {
                Some(port) => drop(port_found.send(port)),
                None => drop(line_read.send(line)),
            }
        }
    });
    let stop = move || {
        let mut child = child;
        let _ = child.kill();
        let _ = child.wait();
    };
    let port = match port.recv_timeout(Duration::from_secs(30)) {
        Ok(port) => port,
        Err(_) => {
            stop();
            return Err(other("the scene server did not say its port in 30 s"));
        }
    };
    let drawn = (|| {
        let mut chrome = browser::Chrome::launch(1280, 720, browser::Renderer::Software)?;
        chrome.open(&format!("http://localhost:{port}/?{query}"))?;
        chrome.wait_for("document.body?.dataset.settled === 'true'", chrome.patience())?;
        Ok(())
    })();
    if let Err(e) = drawn {
        stop();
        return Err(e);
    }
    let mut paths = BTreeSet::new();
    for line in lines.try_iter() {
        let mut fields = line.split(' ');
        let (Some(status), Some(_), Some(address)) = (fields.next(), fields.next(), fields.next()) else { continue };
        if !address.starts_with('/') {
            continue;
        }
        if !status.starts_with('2') {
            stop();
            return Err(other(format!("the scene server answered {status} for {address}")));
        }
        paths.insert(address.split('?').next().unwrap_or(address).to_string());
    }
    Ok((root, paths, port, stop))
}

/// The content of `path` as the server at `port` gives it.
fn get(port: u16, path: &str) -> io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    let end = answer.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| other(format!("{path}: no end of the headers")))?;
    let head = String::from_utf8_lossy(&answer[..end]).to_ascii_lowercase();
    if !head.starts_with("http/1.1 200") || head.contains("transfer-encoding") || head.contains("content-encoding") {
        return Err(other(format!("{path}: {}", head.lines().next().unwrap_or_default())));
    }
    Ok(answer.split_off(end + 4))
}

/// Every regular file under `dir`, links followed, with its path from `dir`.
fn tree(dir: &Path) -> io::Result<Vec<(PathBuf, PathBuf)>> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(next) = dirs.pop() {
        for entry in std::fs::read_dir(&next).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", next.display())))? {
            let path = entry?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.is_file() {
                files.push((path.strip_prefix(dir).map_err(other)?.to_path_buf(), path));
            }
        }
    }
    files.sort();
    Ok(files)
}

fn read(file: &Path) -> io::Result<Vec<u8>> {
    std::fs::read(file).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", file.display())))
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let (root, paths, port, stop) = fetched(&cli.server, &cli.query)?;
    let site: io::Result<Vec<(PathBuf, Vec<u8>)>> = paths
        .iter()
        .map(|path| {
            let file = site::resolve(&root, path).ok_or_else(|| other(format!("{path}: not a path of the site")))?;
            Ok((Path::new("site").join(file.strip_prefix(&root).map_err(other)?), get(port, path)?))
        })
        .collect();
    stop();
    let site = site?;
    let fetched: usize = site.iter().map(|(_, content)| content.len()).sum();
    println!("the scene fetches {} files of {:.1} MB", site.len(), fetched as f64 / 1e6);

    let parent = |file: &Path| file.parent().map(Path::to_path_buf).ok_or_else(|| other(format!("{}: no directory", file.display())));
    let mut files: Vec<(PathBuf, Vec<u8>, bool)> = site.into_iter().map(|(path, content)| (path, content, false)).collect();
    for (into, dir) in [("chrome", parent(&cli.chrome)?), ("libs", parent(&cli.libs_root)?)] {
        for (path, file) in tree(&dir)? {
            let executable = path.file_name().is_some_and(|name| name == "chrome-headless-shell");
            files.push((Path::new(into).join(path), read(&file)?, executable));
        }
    }
    files.push((PathBuf::from("server"), read(&cli.plain_server)?, true));
    let script = String::from_utf8(read(&cli.script)?).map_err(other)?.replace("@QUERY@", &cli.query);
    files.push((PathBuf::from("probe.sh"), script.into_bytes(), true));
    files.sort_by(|a, b| a.0.cmp(&b.0));

    // The same bytes for the same files: no times, no owners.
    let gzip = flate2::write::GzEncoder::new(std::fs::File::create(&cli.out)?, flate2::Compression::fast());
    let mut tar = tar::Builder::new(gzip);
    for (path, content, executable) in &files {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(if *executable { 0o755 } else { 0o644 });
        header.set_mtime(0);
        tar.append_data(&mut header, path, content.as_slice())?;
    }
    tar.into_inner()?.finish()?.flush()?;
    println!("{}: {} files, {:.1} MB", cli.out.display(), files.len(), std::fs::metadata(&cli.out)?.len() as f64 / 1e6);
    Ok(())
}
