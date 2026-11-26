//! Builds the clips of the scenes named, or of all, and says where
//! they are: `bazelisk run //gallery:clips -- bay-low-noon`.
//!
//! A clip is a scene in motion, for judging by eye what a still cannot
//! show: shimmer, crawling edges, detail that swims or pops. Clips are
//! not built by `//...` and no test looks at them, so this builds what
//! is asked for, with the Bazel that ran it and the same renderer and
//! `--//gallery:own_aircraft`.

use std::path::PathBuf;
use std::process::Command;
use std::{env, fs, io};

use clap::Parser;

/// Build the clips of the gallery's scenes and print where they are,
/// most flicker first. Run with `bazel run`.
#[derive(Parser)]
struct Cli {
    /// The renderer that draws the frames. The build gives it.
    #[arg(long, hide = true)]
    renderer: String,

    /// `--//gallery:own_aircraft`. The build gives it.
    #[arg(long, hide = true)]
    own_aircraft: String,

    /// The target that is every scene's clip. The build gives it.
    #[arg(long, hide = true)]
    all: String,

    /// A scene there is. The build gives each.
    #[arg(long = "scene", hide = true)]
    known: Vec<String>,

    /// Copy the clips and their records into this directory, created if
    /// need be, and print those paths: they stay when the next build
    /// replaces Bazel's own.
    #[arg(long)]
    out: Option<PathBuf>,

    /// The Bazel to build with.
    #[arg(long, default_value = "bazelisk")]
    bazel: String,

    /// The scenes whose clips to build, by name as in
    /// gallery/BUILD.bazel. All of them if none is named.
    scenes: Vec<String>,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let from_bazel = |name: &str| {
        env::var_os(name).map(PathBuf::from).ok_or_else(|| io::Error::other("run this with `bazel run`"))
    };
    let workspace = from_bazel("BUILD_WORKSPACE_DIRECTORY")?;
    if let Some(unknown) = cli.scenes.iter().find(|scene| !cli.known.contains(scene)) {
        return Err(io::Error::other(format!("no scene is called {unknown}: one of {}", cli.known.join(", "))));
    }
    let scenes = if cli.scenes.is_empty() { &cli.known } else { &cli.scenes };
    let targets = if cli.scenes.is_empty() {
        vec![cli.all.clone()]
    } else {
        scenes.iter().map(|scene| format!("//gallery:{scene}.clip")).collect()
    };
    let built = Command::new(&cli.bazel)
        .current_dir(&workspace)
        // Bazelisk tells what it runs not to run tools/bazel again, and
        // this program was run by what it ran. This is a build of its
        // own, which needs tools/bazel for the GPU worker.
        .env_remove("BAZELISK_SKIP_WRAPPER")
        .arg("build")
        .arg(format!("--//gallery:renderer={}", cli.renderer))
        .arg(format!("--//gallery:own_aircraft={}", cli.own_aircraft))
        .args(&targets)
        .status()?;
    if !built.success() {
        return Err(io::Error::other(format!("{} build: {built}", cli.bazel)));
    }

    // Where Bazel put them, by its real name: the bazel-bin link moves
    // with the next build.
    let bin = workspace.join("bazel-bin/gallery").canonicalize()?;
    let out = match &cli.out {
        Some(out) => {
            // A relative directory is meant from where the command was typed.
            let out = from_bazel("BUILD_WORKING_DIRECTORY")?.join(out);
            fs::create_dir_all(&out)?;
            out
        }
        None => bin.clone(),
    };
    let suffix = if cli.own_aircraft == "hidden" { ".no-aircraft" } else { "" };
    let mut clips = Vec::new();
    for scene in scenes {
        let stem = format!("{scene}{suffix}.clip");
        let file = |extension: &str| -> io::Result<PathBuf> {
            let name = format!("{stem}.{extension}");
            if out != bin {
                fs::copy(bin.join(&name), out.join(&name))?;
            }
            Ok(out.join(name))
        };
        let (video, record) = (file("webm")?, file("json")?);
        let temporal: gallery::Temporal = serde_json::from_slice(&fs::read(&record)?).map_err(io::Error::other)?;
        clips.push((temporal, video));
    }
    // What flickers most first: where to look first.
    clips.sort_by(|a, b| b.0.flickering.total_cmp(&a.0.flickering));
    println!("flickering %  flicker mean  change mean  worst at  clip");
    for (t, video) in &clips {
        println!(
            "{:>12.3}  {:>12.3}  {:>11.3}  {:>8}  {}{}",
            t.flickering * 100.0,
            t.flicker.mean,
            t.change.mean,
            t.worst_frame,
            video.display(),
            if t.identical > 0 { format!("  ({} frames drawn twice)", t.identical) } else { String::new() },
        );
    }
    Ok(())
}

