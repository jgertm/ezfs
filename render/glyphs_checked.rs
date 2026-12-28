//! Check uppercase characters in Rust string literals against the menu font. The font displays an unsupported character as `?`.
//! Check the drawn lines of the tutorial's scripts (`.md`) and the texts of a catalogue (`.txt`, //lang) the same way.
//! Read escaped characters as the compiler reads them. Ignore comments.
//! Write `--out` on success. For an unsupported character, report the string, source file, and line.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

#[derive(Parser)]
struct Args {
    /// The stamp written when every string can be drawn.
    #[arg(long)]
    out: PathBuf,
    /// Rust sources to read.
    sources: Vec<PathBuf>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let mut failures = Vec::new();
    let mut count = 0;
    for path in &args.sources {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let strings = match path.extension().is_some_and(|e| e == "txt") {
            true => lang::pairs(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display())).into_iter().map(|(line, _, said)| (line, said)).collect(),
            false => sources::texts(path, &text),
        };
        for (line, value) in strings {
            count += 1;
            let drawn: String = value.chars().filter(|c| !c.is_control()).collect();
            let missing = render::ui::missing_glyphs(&drawn);
            if !missing.is_empty() {
                failures.push(format!("{}:{line}: {value:?} has no glyph for {missing:?}", path.display()));
            }
        }
    }
    if !failures.is_empty() {
        eprintln!(
            "The menus' font (render/font, Departure Mono) has no glyph for these characters, \
             and would draw each as ?:\n{}",
            failures.join("\n")
        );
        return ExitCode::FAILURE;
    }
    std::fs::write(&args.out, format!("{count} strings in {} files, every character in the font\n", args.sources.len()))
        .expect("the stamp");
    ExitCode::SUCCESS
}
