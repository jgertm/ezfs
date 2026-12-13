//! Compares pictures as the gallery does (`gallery::difference`): each
//! pair's share of differing pixels and the move of its mean, against
//! the same-picture limit. For pictures made outside the gallery, as a
//! replay's stills on the Deck (record/README.md).

use clap::Parser;

#[derive(Parser, Debug)]
#[command(about = "Compare pairs of PNG pictures as the gallery does")]
struct Cli {
    /// The pictures, in pairs: first, second, first, second...
    #[arg(required = true, num_args = 2..)]
    pictures: Vec<std::path::PathBuf>,
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    if cli.pictures.len() % 2 != 0 {
        eprintln!("difference: give the pictures in pairs");
        return std::process::ExitCode::FAILURE;
    }
    for pair in cli.pictures.chunks(2) {
        let read = |p: &std::path::Path| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
        match read(&pair[0]).and_then(|a| read(&pair[1]).and_then(|b| gallery::difference(&a, &b))) {
            Ok(d) => println!("{} {}: {d}; {}", pair[0].display(), pair[1].display(), if d.same() { "the same picture" } else { "not the same picture" }),
            Err(e) => {
                eprintln!("difference: {e}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    std::process::ExitCode::SUCCESS
}
