//! Fails the build when a string the page can draw has a character the
//! menus' font has no glyph for: the font draws such a character as `?`
//! (`render::ui::missing_glyphs`), and "LEFT STICK ? ROLL" went out on
//! 2026-12-07 for a ↔ that Departure Mono does not have.
//!
//! It reads every string literal of the Rust sources it is given (the
//! crates whose text is drawn: the menus, the bindings, the
//! instruments, the labels), as the compiler would unescape it, and the
//! drawn lines of the tutorial's script (`.md`, see `script`), and
//! checks each character as drawn, upper case. Comments are skipped. On
//! success it writes `--out`; on failure it prints each string with
//! its file, line and characters, and writes nothing.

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

/// The drawn lines of a script in the tutorial's format
/// (`session/src/tutorial.md`): the words after `keys:`, `mouse:`,
/// `pad:`, `touch:` and `text:`, (line, value).
fn script(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter_map(|(n, line)| {
            let (kind, words) = line.split_once(": ")?;
            matches!(kind, "keys" | "mouse" | "pad" | "touch" | "text").then(|| (n + 1, words.to_string()))
        })
        .collect()
}

/// The string literals of Rust source `text`: (line, value).
fn literals(text: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let (mut i, mut line) = (0, 1);
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\n' => {
                line += 1;
                i += 1;
            }
            '/' if at(i + 1) == '/' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if at(i + 1) == '*' => {
                let mut depth = 0;
                while i < chars.len() {
                    if chars[i] == '/' && at(i + 1) == '*' {
                        depth += 1;
                        i += 2;
                    } else if chars[i] == '*' && at(i + 1) == '/' {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        line += usize::from(chars[i] == '\n');
                        i += 1;
                    }
                }
            }
            // A character literal, or a lifetime or label, which has no
            // closing quote after its first character.
            '\'' => {
                if at(i + 1) == '\\' {
                    i += 3;
                    while i < chars.len() && chars[i] != '\'' {
                        i += 1;
                    }
                    i += 1;
                } else if at(i + 2) == '\'' {
                    i += 3;
                } else {
                    i += 1;
                }
            }
            // A raw string: r"…", r#"…"#, br"…".
            'r' if (at(i + 1) == '"' || at(i + 1) == '#')
                && !(i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_') && chars[i - 1] != 'b') =>
            {
                let mut j = i + 1;
                let mut hashes = 0;
                while at(j) == '#' {
                    hashes += 1;
                    j += 1;
                }
                if at(j) != '"' {
                    i += 1;
                    continue;
                }
                let start_line = line;
                let mut value = String::new();
                j += 1;
                loop {
                    if j >= chars.len() {
                        break;
                    }
                    if chars[j] == '"' && (1..=hashes).all(|h| at(j + h) == '#') {
                        j += 1 + hashes;
                        break;
                    }
                    line += usize::from(chars[j] == '\n');
                    value.push(chars[j]);
                    j += 1;
                }
                out.push((start_line, value));
                i = j;
            }
            '"' => {
                let start_line = line;
                let mut value = String::new();
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' {
                        i += 1;
                        match at(i) {
                            'n' | 't' | 'r' | '0' => {}
                            '\n' => {
                                // A continued line: the next one's leading
                                // white space is not in the string.
                                line += 1;
                                while at(i + 1).is_whitespace() {
                                    line += usize::from(at(i + 1) == '\n');
                                    i += 1;
                                }
                            }
                            'u' => {
                                let end = (i..chars.len()).find(|&k| chars[k] == '}').unwrap_or(i);
                                let hex: String = chars[i + 2..end].iter().collect();
                                value.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                                i = end;
                            }
                            'x' => i += 2,
                            other => value.push(other),
                        }
                    } else {
                        line += usize::from(chars[i] == '\n');
                        value.push(chars[i]);
                    }
                    i += 1;
                }
                i += 1;
                out.push((start_line, value));
            }
            _ => i += 1,
        }
    }
    out
}

fn main() -> ExitCode {
    let args = Args::parse();
    let mut failures = Vec::new();
    let mut count = 0;
    for path in &args.sources {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let strings = if path.extension().is_some_and(|e| e == "md") { script(&text) } else { literals(&text) };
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

#[cfg(test)]
mod tests {
    use super::{literals, script};

    #[test]
    fn reads_the_drawn_lines_of_a_script() {
        let text = "# T\n- `keys:`: a note\n## 01 pitch\nkeys: HOLD [S]\ndone (not shown): x\ntext: A · B\n";
        assert_eq!(script(text), vec![(4, "HOLD [S]".to_string()), (6, "A · B".to_string())]);
    }

    #[test]
    fn reads_literals_as_the_compiler_does() {
        let source = "// \"not this\"\nlet a = 'x'; fn f<'a>(s: &'a str) {}\n\
                      let b = \"one \\u{2194} \\\"two\\\"\"; /* \"nor this\" */\n\
                      let c = r#\"raw \"three\"\"#; let d = '\"'; let q = '\\'';\nlet e = \"four\\\n     five\";";
        let found: Vec<(usize, String)> = literals(source);
        assert_eq!(
            found,
            vec![
                (3, "one ↔ \"two\"".to_string()),
                (4, "raw \"three\"".to_string()),
                (5, "fourfive".to_string()),
            ]
        );
    }
}
