//! Finds the session record that covers a window of time, prints what
//! the window shows (`record::summary`), and copies the chunks that a
//! replay of the window needs (README.md, "Replay a window").
//! `deck/flights/replay.py` runs it.

use std::path::{Path, PathBuf};

use clap::Parser;
use record::files::{self, Session};

/// How far before the window a replay needs the record, ms: the replay
/// flies `WARM` (5 s, native/src/replay.rs) from a key item before the
/// window, and a key item comes each `record::KEY_EVERY`.
const LEAD: f64 = 5000.0 + record::KEY_EVERY;

#[derive(Parser, Debug)]
#[command(about = "Find the session record of a window of time, summarise it, and cut it out for a replay")]
struct Cli {
    /// The window's start: an ISO 8601 time with its zone, as
    /// 2026-12-13T10:15:00Z, or POSIX ms
    #[arg(long)]
    from: String,

    /// The window's end, as --from
    #[arg(long)]
    to: String,

    /// Directories of session records, searched to a depth of two
    #[arg(long, required = true)]
    records: Vec<PathBuf>,

    /// Copy the chunks a replay of the window needs to this directory,
    /// with window.json
    #[arg(long)]
    cut: Option<PathBuf>,
}

fn time(text: &str) -> Result<f64, String> {
    record::parse_time(text, 0).ok_or(format!("{text}: not a time as 2026-12-13T10:15:00Z"))
}

/// The session with frames in `from..=to`: the last that started at or
/// before `to` and whose chunks reach `from`.
fn find(roots: &[PathBuf], from: f64, to: f64) -> Result<Session, String> {
    let mut sessions: Vec<Session> = roots.iter().flat_map(|r| files::sessions(r)).collect();
    sessions.sort_by(|a, b| a.started().total_cmp(&b.started()));
    let ends = |s: &Session| s.chunks.last().map_or(f64::NAN, |c| c.header.from + record::CHUNK_EVERY);
    sessions
        .into_iter()
        .rev()
        .find(|s| s.started() <= to && ends(s) >= from)
        .ok_or_else(|| format!("no session record covers {} to {} in {}", record::iso(from), record::iso(to), roots.iter().map(|r| r.display().to_string()).collect::<Vec<_>>().join(", ")))
}

fn cut(session: &Session, from: f64, to: f64, dir: &Path) -> Result<(), String> {
    let into = dir.join(&session.name);
    std::fs::create_dir_all(&into).map_err(|e| format!("{}: {e}", into.display()))?;
    for chunk in files::covering(session, from - LEAD, to) {
        let name = files::chunk_name(chunk.header.chunk, files::DONE);
        std::fs::copy(&chunk.path, into.join(&name)).map_err(|e| format!("{}: {e}", chunk.path.display()))?;
    }
    let header = &session.chunks[0].header;
    let window = serde_json::json!({
        "session": session.name,
        "from": from,
        "to": to,
        "from_utc": record::iso(from),
        "to_utc": record::iso(to),
        "release": header.release,
        "build": header.build,
        "size": header.size,
        "gpu": header.gpu,
    });
    let path = dir.join("window.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&window).unwrap_or_default()).map_err(|e| format!("{}: {e}", path.display()))
}

fn run(cli: Cli) -> Result<(), String> {
    let (from, to) = (time(&cli.from)?, time(&cli.to)?);
    let session = find(&cli.records, from, to)?;
    let header = &session.chunks[0].header;
    println!("session {} in {}", session.name, session.dir.display());
    println!("  started {}; release {}; {}x{}, {}; {}", record::iso(header.started), if header.release.is_empty() { "none" } else { &header.release }, header.size[0], header.size[1], header.present, header.gpu);
    let mut items = Vec::new();
    for chunk in files::covering(&session, from - LEAD, to) {
        items.extend(files::read_chunk_file(&chunk.path)?.items);
    }
    println!("{}", record::summary::summary(&items, from, to));
    if let Some(dir) = &cli.cut {
        cut(&session, from, to, dir)?;
        println!("cut to {}", dir.display());
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run(Cli::parse()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("window: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
