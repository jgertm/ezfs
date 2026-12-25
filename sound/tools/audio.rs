//! The sound of recordings, for `compare`, `guns` and `rhythm`.

use crate::flights::RATE;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The recordings' sound, and what reads it.
#[derive(clap::Args)]
pub struct Audio {
    /// The files of the recordings, each <video>.audio (sound/defs.bzl).
    #[arg(long, num_args = 1.., requires = "ffmpeg")]
    recordings: Vec<PathBuf>,
    /// The ffmpeg program.
    #[arg(long)]
    ffmpeg: Option<PathBuf>,
}

/// A path as the target's own arguments give it, from the runfiles, or as a
/// person does, from where they are.
pub fn found(path: &Path) -> PathBuf {
    match std::env::var_os("BUILD_WORKING_DIRECTORY") {
        Some(dir) if !path.exists() => PathBuf::from(dir).join(path),
        _ => path.into(),
    }
}

impl Audio {
    pub fn ffmpeg(&self) -> PathBuf {
        found(self.ffmpeg.as_ref().expect("--ffmpeg"))
    }

    /// A video's samples between two times, s.
    pub fn of(&self, video: &str, from: f64, to: f64) -> Vec<f32> {
        let path = self
            .recordings
            .iter()
            .find(|p| p.file_stem().is_some_and(|s| *s == *video))
            .unwrap_or_else(|| panic!("{video} is not among the recordings: name it in the `videos` of its target"));
        let made = Command::new(self.ffmpeg())
            .args(["-nostdin", "-v", "error", "-ss", &from.to_string(), "-t", &(to - from).to_string(), "-i"])
            .arg(found(path))
            .args(["-ac", "1", "-ar", &RATE.to_string(), "-f", "f32le", "-"])
            .output()
            .expect("ffmpeg");
        assert!(made.status.success(), "{}: {}", path.display(), String::from_utf8_lossy(&made.stderr));
        let x: Vec<f32> = made.stdout.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        let short = (to - from) - x.len() as f64 / RATE;
        assert!(short < 0.1, "{video} ends {short:.1} s before {to} s");
        x
    }
}
