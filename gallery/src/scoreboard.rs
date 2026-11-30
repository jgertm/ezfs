//! The scoreboard's table, its record, and the comparison with the one
//! before (README, "The Mac worker"): from the reports `/bench` saved in
//! each shard of `//gallery:scoreboard_mac_test`, one row a view.

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::{Deserialize, Serialize};

/// A frame of 60 a second, and of 30, ms.
pub const SIXTY: f64 = 1000.0 / 60.0;
pub const THIRTY: f64 = 1000.0 / 30.0;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Row {
    pub view: String,
    /// The GPU's time a frame, ms: median, 95th percentile and worst.
    pub gpu_median_ms: Option<f64>,
    pub gpu_p95_ms: Option<f64>,
    pub gpu_max_ms: Option<f64>,
    /// From one frame's work done to the next's, the GPU always given
    /// the next: what a frame takes, ms, median and 95th percentile.
    pub frame_ms: f64,
    pub frame_p95_ms: f64,
    pub triangles: u64,
    pub draws: u64,
    /// Each round's median, where the view was timed more than once:
    /// how far they spread is the noise.
    #[serde(default)]
    pub rounds: Vec<f64>,
    /// Tiles of bridges and buildings wanted but undrawn, their arenas
    /// full (`perf::Counts::refused_tiles`): holes in the picture.
    #[serde(default)]
    pub refused_tiles: u64,
}

impl Row {
    pub fn of(run: &perf::Run) -> Row {
        let r = &run.result;
        Row {
            view: run.scene.clone(),
            gpu_median_ms: r.gpu_ms.map(|d| d.median),
            gpu_p95_ms: r.gpu_ms.map(|d| d.p95),
            gpu_max_ms: r.gpu_ms.map(|d| d.max),
            frame_ms: r.throughput_ms.median,
            frame_p95_ms: r.throughput_ms.p95,
            triangles: r.counts.passes.iter().map(|pass| pass.triangles).sum(),
            draws: r.counts.passes.iter().map(|pass| u64::from(pass.draw_calls)).sum(),
            rounds: r.rounds.clone(),
            refused_tiles: r.counts.refused_tiles,
        }
    }

    pub fn fps(&self) -> f64 {
        1000.0 / self.frame_ms
    }

    /// Whether it holds a frame rate: the frame's 95th percentile within it.
    pub fn holds(&self, ms: f64) -> bool {
        self.valid() && self.frame_p95_ms <= ms
    }

    /// Whether the frames were drawn: a frame cannot take less than half
    /// the GPU's time for it. A page that panicked (2026-11-30: the
    /// bridges' buffer past WebGPU's 256 MiB) goes on answering, drawing
    /// nothing, with the last GPU times it had.
    pub fn valid(&self) -> bool {
        self.gpu_median_ms.is_none_or(|gpu| self.frame_ms >= gpu / 2.0)
    }
}

/// One run of the board, as kept in `~/.local/state/flightsim/mac/scoreboard/`.
#[derive(Debug, Serialize, Deserialize)]
pub struct Board {
    /// UTC, when the runner began.
    pub measured: String,
    pub commit: String,
    pub build: String,
    /// Each shard's heading: when, and whether the Mac was fit.
    pub headings: Vec<String>,
    pub rows: Vec<Row>,
    /// The settings every view was timed with, `&`-joined; empty for
    /// the plain board, the reference.
    #[serde(default)]
    pub step: String,
}

fn ms(value: Option<f64>) -> String {
    value.map_or("-".into(), |v| format!("{v:.1}"))
}

/// The table, with the change from `before` where it has the view.
pub fn table(board: &Board, before: Option<&Board>) -> String {
    let mut out = format!(
        "{:<22} {:>8} {:>8} {:>8} {:>8} {:>6} {:>11} {:>6}  60  30{}\n",
        "view",
        "gpu ms",
        "p95",
        "worst",
        "frame",
        "fps",
        "triangles",
        "draws",
        if before.is_some() { "   gpu ms before → now" } else { "" }
    );
    for row in &board.rows {
        let was = before.and_then(|b| b.rows.iter().find(|r| r.view == row.view));
        if !row.valid() {
            out += &format!("{:<22} void: its frames took {:.1} ms against the GPU's {}: the page drew nothing (it had failed)\n", row.view, row.frame_ms, ms(row.gpu_median_ms));
            continue;
        }
        out += &format!(
            "{:<22} {:>8} {:>8} {:>8} {:>8.1} {:>6.1} {:>11} {:>6}  {}  {}{}{}\n",
            row.view,
            ms(row.gpu_median_ms),
            ms(row.gpu_p95_ms),
            ms(row.gpu_max_ms),
            row.frame_ms,
            row.fps(),
            row.triangles,
            row.draws,
            if row.holds(SIXTY) { "✓" } else { "✗" },
            if row.holds(THIRTY) { "✓" } else { "✗" },
            match (was.and_then(|w| w.gpu_median_ms), row.gpu_median_ms) {
                (Some(w), Some(n)) => format!("   {w:.1} → {n:.1} ({:+.0}%)", 100.0 * (n - w) / w),
                _ => String::new(),
            },
            if row.refused_tiles > 0 { format!("   {} tiles undrawn, arenas full", row.refused_tiles) } else { String::new() }
        );
    }
    let held = |ms| board.rows.iter().filter(|r| r.holds(ms)).count();
    let valid = board.rows.iter().filter(|r| r.valid()).count();
    out += &format!("{} of {valid} views hold 60 a second, {} hold 30\n", held(SIXTY), held(THIRTY));
    let holed = board.rows.iter().filter(|r| r.refused_tiles > 0).count();
    out += &format!("{holed} of {} views leave tiles undrawn, their arenas full\n", board.rows.len());
    out
}

/// Where the boards are kept.
pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state/flightsim/mac/scoreboard")
}

/// The newest board kept in `dir` before this one, by name (the names
/// begin with the time).
pub fn previous(dir: &Path) -> Option<Board> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    serde_json::from_slice(&fs::read(files.last()?).ok()?).ok()
}

/// The boards and timings kept of `commit` (its short hash), oldest first.
pub fn on_commit(dir: &Path, commit: &str) -> Vec<Board> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|file| serde_json::from_slice::<Board>(&fs::read(file).ok()?).ok())
        .filter(|board| !commit.is_empty() && board.commit == commit)
        .collect()
}

pub fn keep(dir: &Path, board: &Board) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let stamp: String = board.measured.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let path = dir.join(format!("{stamp}-{}.json", board.commit.split_whitespace().next().unwrap_or("unknown")));
    fs::write(&path, serde_json::to_vec_pretty(board).map_err(io::Error::other)?)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(view: &str, gpu: f64, frame_p95: f64) -> Row {
        Row {
            view: view.into(),
            gpu_median_ms: Some(gpu),
            gpu_p95_ms: Some(gpu),
            gpu_max_ms: Some(gpu),
            frame_ms: frame_p95,
            frame_p95_ms: frame_p95,
            triangles: 1,
            draws: 1,
            rounds: vec![],
            refused_tiles: 0,
        }
    }

    #[test]
    fn a_view_whose_page_drew_nothing_is_void() {
        let mut failed = row("golden-gate", 359.5, 5.1);
        failed.frame_ms = 5.1;
        assert!(!failed.valid() && !failed.holds(SIXTY));
        let board = Board { measured: "a".into(), commit: "c".into(), build: "b".into(), headings: vec![], rows: vec![failed], step: String::new() };
        assert!(table(&board, None).contains("golden-gate            void"), "{}", table(&board, None));
    }

    #[test]
    fn says_what_holds_and_what_changed() {
        let before = Board { measured: "a".into(), commit: "c1".into(), build: "b".into(), headings: vec![], rows: vec![row("kpao-runway", 270.0, 280.0)], step: String::new() };
        let now = Board {
            measured: "b".into(),
            commit: "c2".into(),
            build: "b".into(),
            headings: vec![],
            rows: vec![row("kpao-runway", 135.0, 140.0), row("bay-area-high", 10.0, 15.0)],
            step: String::new(),
        };
        let table = table(&now, Some(&before));
        assert!(table.contains("270.0 → 135.0 (-50%)"), "{table}");
        assert!(table.contains("1 of 2 views hold 60 a second, 1 hold 30"), "{table}");
        let dir = std::env::temp_dir().join(format!("scoreboard-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        keep(&dir, &before).unwrap();
        keep(&dir, &now).unwrap();
        assert_eq!(previous(&dir).unwrap().commit, "c2");
    }
}
