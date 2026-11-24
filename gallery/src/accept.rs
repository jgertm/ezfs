//! Accepts what the gallery's scenes look like now as how they should
//! look: copies the built pictures into gallery/reference/.

use std::path::PathBuf;
use std::{env, fs, io};

use clap::Parser;

/// Copy the built gallery into gallery/reference/ in the workspace, and
/// print what drawing each scene took. Run with `bazel run`.
#[derive(Parser)]
struct Cli {
    /// The built pictures, their records and the page.
    files: Vec<PathBuf>,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let workspace = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .ok_or_else(|| io::Error::other("run this with `bazel run`"))?;
    let reference = PathBuf::from(workspace).join("gallery/reference");
    fs::create_dir_all(&reference)?;
    for file in &cli.files {
        let name = file.file_name().ok_or_else(|| io::Error::other("a file has a name"))?;
        // Remove first: a copied build output is read-only.
        let to = reference.join(name);
        let _ = fs::remove_file(&to);
        fs::copy(file, &to)?;
        if file.extension().is_some_and(|e| e == "json") {
            let record = fs::read_to_string(file)?.split_whitespace().collect::<Vec<_>>().join(" ");
            println!("{:<28} {record}", file.file_stem().unwrap_or_default().to_string_lossy());
        }
    }
    println!("{}", reference.join("index.html").display());
    Ok(())
}
