//! Accepts what the gallery's scenes look like now as how they should
//! look: copies the built pictures into gallery/reference/<renderer>/.
//! A picture that is the same picture as its reference, by the measure
//! the tests hold it to (`gallery::Difference::same`), is left as it
//! is: a redraw differs in a few pixels on the edges of triangles, and
//! a reference rewritten for that is a change to no purpose, and a
//! conflict with every other branch that accepted the same day.
//!
//! A record is always taken: its counts become the ones the scene's test
//! holds the next drawing to (`gallery::GROWTH`). The program prints a
//! table of each scene whose counts changed, and by how much.

use std::path::PathBuf;
use std::{env, fs, io};

use clap::Parser;

/// Copy the built gallery into gallery/reference/<renderer>/ in the workspace, and
/// print what drawing each scene took. Run with `bazel run`.
#[derive(Parser)]
struct Cli {
    /// The renderer that drew the pictures, whose references these are:
    /// gallery/reference/<renderer>/. The build gives it.
    #[arg(long)]
    renderer: String,

    /// Take every picture, also one the tests count the same as its
    /// reference: for a change smaller than they allow that is meant.
    #[arg(long)]
    all: bool,

    /// Accept only these scenes (`--scenes a,b` or `--scenes a --scenes
    /// b`): their pictures and records. Every other reference is left as
    /// it is. A name that is no scene of the gallery is an error, and
    /// nothing is written then. All scenes when not given.
    #[arg(long, value_delimiter = ',')]
    scenes: Option<Vec<String>>,

    /// The built pictures, their records and the page.
    files: Vec<PathBuf>,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let workspace = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .ok_or_else(|| io::Error::other("run this with `bazel run`"))?;
    let reference = PathBuf::from(workspace).join("gallery/reference").join(&cli.renderer);
    fs::create_dir_all(&reference)?;
    let scene = |file: &PathBuf| file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if let Some(scenes) = &cli.scenes {
        let drawn: Vec<String> = cli.files.iter().filter(|f| f.extension().is_some_and(|e| e == "png")).map(scene).collect();
        let unknown: Vec<&String> = scenes.iter().filter(|s| !drawn.contains(s)).collect();
        if !unknown.is_empty() {
            return Err(io::Error::other(format!("no such scenes in the gallery: {unknown:?}")));
        }
    }
    // The page that shows them all is no scene's, and taken either way.
    let wanted = |file: &PathBuf| {
        cli.scenes.as_ref().is_none_or(|scenes| file.extension().is_some_and(|e| e == "html") || scenes.contains(&scene(file)))
    };
    let mut kept = 0;
    // Each record taken: the scene, the record it replaces and the new.
    let mut costs = Vec::new();
    for file in cli.files.iter().filter(|f| wanted(f)) {
        let name = file.file_name().ok_or_else(|| io::Error::other("a file has a name"))?;
        // Remove first: a copied build output is read-only.
        let to = reference.join(name);
        if !cli.all && file.extension().is_some_and(|e| e == "png") {
            if let Ok(old) = fs::read(&to) {
                if gallery::difference(&old, &fs::read(file)?).is_ok_and(|d| d.same()) {
                    kept += 1;
                    continue;
                }
            }
        }
        // The record it replaces: none for a new scene, or for a file
        // that is no record.
        let replaced: Option<gallery::Record> = file
            .extension()
            .is_some_and(|e| e == "json")
            .then(|| fs::read(&to).ok().and_then(|old| serde_json::from_slice(&old).ok()))
            .flatten();
        let _ = fs::remove_file(&to);
        fs::copy(file, &to)?;
        if file.extension().is_some_and(|e| e == "json") {
            let record: gallery::Record = serde_json::from_slice(&fs::read(file)?).map_err(io::Error::other)?;
            costs.push((scene(file), replaced, record.clone()));
            let predicted: Vec<String> = record
                .predicted
                .iter()
                .map(|p| format!(", {} ms on {}", p.screen_gpu_ms.unwrap_or(p.gpu_ms), p.device))
                .collect();
            if file.file_stem().is_some_and(|stem| stem == "kpao-runway") {
                if let Some(drawn_on) = &record.drawn_on {
                    println!("drawn on {drawn_on}");
                }
            }
            println!(
                "{:<24} {:>8} triangles, {:>3} draws, {:>3} MiB, shaded {} times over{}",
                file.file_stem().unwrap_or_default().to_string_lossy(),
                record.triangles,
                record.draw_calls,
                record.memory_mib,
                record.overdraw.map_or("?".into(), |overdraw| overdraw.to_string()),
                predicted.concat(),
            );
        }
    }
    let changes = gallery::cost_changes(&costs);
    if changes.is_empty() {
        println!("no scene's counts changed");
    } else {
        println!("counts changed from the accepted records (the tests allow {} % growth over them):\n{changes}", 100.0 * gallery::GROWTH);
    }
    if kept > 0 {
        println!("{kept} pictures are the same as their references, which are kept (--all takes them too)");
    }
    println!("{}", reference.join("index.html").display());
    Ok(())
}
