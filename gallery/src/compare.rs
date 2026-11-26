//! Puts each scene that has changed beside its reference, for review.

use std::path::PathBuf;
use std::{env, fs, io};

use clap::Parser;

/// For every scene whose built picture differs from its reference in
/// gallery/reference/<renderer>/, write one PNG with the reference on the left and
/// the new picture on the right, and print its path. A scene with no
/// reference yet is written as it is. Run with `bazel run`.
#[derive(Parser)]
struct Cli {
    /// The renderer that drew the pictures, whose references these are:
    /// gallery/reference/<renderer>/. The build gives it.
    #[arg(long)]
    renderer: String,

    /// Compare with another renderer's references instead of this
    /// renderer's: `--against software` under the gpu renderer puts each
    /// GPU picture beside SwiftShader's. Every scene is written then,
    /// however little it differs.
    #[arg(long)]
    against: Option<String>,

    /// The directory to write the pictures into. Created if need be.
    #[arg(long)]
    out: PathBuf,

    /// The built pictures.
    pictures: Vec<PathBuf>,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    let from_bazel = |name: &str| {
        env::var_os(name).map(PathBuf::from).ok_or_else(|| io::Error::other("run this with `bazel run`"))
    };
    let reference = from_bazel("BUILD_WORKSPACE_DIRECTORY")?.join("gallery/reference").join(cli.against.as_ref().unwrap_or(&cli.renderer));
    // `bazel run` starts a program among its runfiles; a relative
    // directory is meant from where the command was typed.
    let out = from_bazel("BUILD_WORKING_DIRECTORY")?.join(&cli.out);
    fs::create_dir_all(&out)?;

    let mut changed = 0;
    for picture in cli.pictures.iter().filter(|file| file.extension().is_some_and(|e| e == "png")) {
        let name = picture.file_name().ok_or_else(|| io::Error::other("a file has a name"))?;
        let scene = picture.file_stem().unwrap_or_default().to_string_lossy();
        let new = fs::read(picture)?;
        let (what, file) = match fs::read(reference.join(name)) {
            Ok(old) => {
                // Pictures of different sizes cannot be compared, and
                // are different.
                let difference = gallery::difference(&old, &new);
                if difference.as_ref().is_ok_and(gallery::Difference::same) && cli.against.is_none() {
                    continue;
                }
                let what = difference.map_or_else(|e| e, |d| d.to_string());
                let both = gallery::side_by_side(&old, &new).map_err(io::Error::other)?;
                let left = cli.against.as_ref().map_or("reference".to_string(), |other| format!("{other} reference"));
                (format!("{what}; {left} left, new right"), both)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => ("new, no reference".to_string(), new),
            Err(e) => return Err(e),
        };
        let to = out.join(name);
        fs::write(&to, file)?;
        println!("{scene}: {what}\n{}", to.display());
        changed += 1;
    }
    if changed == 0 {
        println!("every scene matches its reference");
    }
    Ok(())
}
