//! Accepts what the gallery's scenes look like now as how they should
//! look: copies the built pictures into gallery/reference/<renderer>/.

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

    /// The built pictures, their records and the page.
    files: Vec<PathBuf>,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let workspace = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .ok_or_else(|| io::Error::other("run this with `bazel run`"))?;
    let reference = PathBuf::from(workspace).join("gallery/reference").join(&cli.renderer);
    fs::create_dir_all(&reference)?;
    for file in &cli.files {
        let name = file.file_name().ok_or_else(|| io::Error::other("a file has a name"))?;
        // Remove first: a copied build output is read-only.
        let to = reference.join(name);
        let _ = fs::remove_file(&to);
        fs::copy(file, &to)?;
        if file.extension().is_some_and(|e| e == "json") {
            let record: gallery::Record = serde_json::from_slice(&fs::read(file)?).map_err(io::Error::other)?;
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
    println!("{}", reference.join("index.html").display());
    Ok(())
}
