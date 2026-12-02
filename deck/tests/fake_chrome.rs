//! Stands in for Chrome in `//deck:bundle_test`: asks the server at the
//! address of its `--app=` switch for the page and the code it loads,
//! writes what it was started with to `$FAKE_CHROME_OUT` as JSON, and
//! exits, as Chrome does when its window is closed.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::{env, fs};

/// The status line's code of a GET of `path` from the server at `host`.
fn status(host: &str, path: &str) -> io::Result<String> {
    let mut stream = TcpStream::connect(host)?;
    write!(stream, "GET {path} HTTP/1.0\r\nHost: {host}\r\n\r\n")?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    let answer = String::from_utf8_lossy(&answer[..answer.len().min(64)]).into_owned();
    Ok(answer.split_whitespace().nth(1).unwrap_or("").to_string())
}

fn main() -> io::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let app = args.iter().find_map(|a| a.strip_prefix("--app=")).ok_or_else(|| io::Error::other("no --app="))?;
    let rest = app.strip_prefix("http://").ok_or_else(|| io::Error::other("not http"))?;
    let (host, page) = rest.split_once('/').unwrap_or((rest, ""));
    let mut fetched = serde_json::Map::new();
    for path in [format!("/{page}"), "/app/opt/app_bg.wasm".into(), "/web/build.txt".into()] {
        fetched.insert(path.clone(), status(host, &path)?.into());
    }
    let out = serde_json::json!({
        "args": args,
        "host": host,
        "fetched": fetched,
        "ld_library_path": env::var("LD_LIBRARY_PATH").unwrap_or_default(),
    });
    fs::write(env::var("FAKE_CHROME_OUT").map_err(io::Error::other)?, out.to_string())
}
