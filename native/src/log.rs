//! The program's log: a small text file for a hang or a failure on a machine with no terminal, as the Deck in Gaming Mode.
//! The file is `ezfs/native.log` in the XDG data directory: `~/.local/share/ezfs/native.log` on the Deck.
//! A file larger than `CAP` bytes becomes `native.log.1`, and a new file starts. Two files are kept.
//!
//! Each line has the UTC time, the seconds since the start, and one event.
//! The events are the start, the GPU, the window, the surface, the gamepads, a file that could not be read, and the watchdog (`watchdog`).
//! The log holds no personal data: no user names, no home paths, no positions.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The largest size of one log file, bytes.
pub const CAP: u64 = 256 * 1024;

struct Log {
    path: PathBuf,
    file: File,
    size: u64,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// The log's place: `ezfs/native.log` in `$XDG_DATA_HOME`, or in `~/.local/share`.
pub fn path() -> PathBuf {
    crate::data_dir().join("native.log")
}

/// Opens the log at `path` for this run. A file above `CAP` rotates first.
/// Without a writable directory the program runs with no log.
pub fn open(path: &Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    if size > CAP {
        rotate(path);
    }
    let Ok(file) = OpenOptions::new().create(true).append(true).open(path) else { return };
    let size = file.metadata().map_or(0, |m| m.len());
    if let Ok(mut log) = LOG.lock() {
        *log = Some(Log { path: path.to_path_buf(), file, size });
    }
}

fn rotate(path: &Path) {
    let mut old = path.as_os_str().to_owned();
    old.push(".1");
    let _ = std::fs::rename(path, old);
}

/// Writes one event to the log, and to standard error.
pub fn line(text: &str) {
    eprintln!("ezfs: {text}");
    record(text);
}

/// Writes one event to the log.
fn record(text: &str) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let record = format!("{} {:.3} {text}\n", utc(now.as_secs()), app::native::now() / 1000.0);
    let Ok(mut guard) = LOG.lock() else { return };
    let Some(log) = guard.as_mut() else { return };
    if log.size + record.len() as u64 > CAP {
        rotate(&log.path);
        match OpenOptions::new().create(true).append(true).open(&log.path) {
            Ok(file) => {
                log.file = file;
                log.size = 0;
            }
            Err(_) => {
                *guard = None;
                return;
            }
        }
    }
    if log.file.write_all(record.as_bytes()).is_ok() {
        log.size += record.len() as u64;
    }
}

/// POSIX seconds as an ISO 8601 UTC time, `2026-12-07T09:35:18Z`.
/// The civil date is from Howard Hinnant's `civil_from_days` (https://howardhinnant.github.io/date_algorithms.html).
fn utc(seconds: u64) -> String {
    let days = (seconds / 86400) as i64;
    let rest = seconds % 86400;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest / 60 % 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_utc() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        // `date -u -d @1796665860`: the dock's disconnection in the hang's journal.
        assert_eq!(utc(1796665860), "2026-12-07T17:51:00Z");
        assert_eq!(utc(951782400), "2000-02-29T00:00:00Z");
    }

    /// The log keeps two files, each at most `CAP` bytes, whatever is written.
    #[test]
    fn the_log_rotates_at_its_cap() {
        let dir = std::env::temp_dir().join(format!("ezfs-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("native.log");
        open(&path);
        let text = "x".repeat(1000);
        for _ in 0..(3 * CAP / 1000) {
            record(&text);
        }
        let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
        assert!(size(&path) <= CAP && size(&path) > 0);
        assert!(size(&dir.join("native.log.1")) <= CAP && size(&dir.join("native.log.1")) > CAP / 2);
        assert!(!dir.join("native.log.2").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
