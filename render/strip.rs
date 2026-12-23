//! Writes the shaders as the site ships them and the programs hold
//! them (`//render:wgsl`): `strip` of each file, its loops over a
//! spectrum `unrolled`.

use std::path::PathBuf;

use clap::Parser;

/// Strip the comments and the layout from the shaders.
#[derive(Parser)]
struct Cli {
    /// The directory to write each shader into, under its own name.
    #[arg(long)]
    out: PathBuf,

    /// The shaders as written, `<name>.wgsl`.
    shaders: Vec<PathBuf>,
}

/// `source` without what a compiler does not read: no comment, no
/// empty line, no space at a line's ends, one space where there were
/// more. A line that stays is still one line, so a directive of
/// `shader::preprocess` stays alone on its line, and a line of a
/// compiler's error is a line of the file as written with its layout
/// taken out.
///
/// WGSL has no text in quotes. A comment is `//` to the line's end or
/// `/*` to its `*/`, and the second kind nests (WGSL, "Comments").
fn strip(source: &str) -> String {
    let mut out = String::new();
    let mut line = String::new();
    let mut depth = 0;
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        if depth > 0 {
            if rest.starts_with("/*") {
                depth += 1;
                rest = &rest[2..];
            } else if rest.starts_with("*/") {
                depth -= 1;
                rest = &rest[2..];
            } else {
                // A line's end inside a comment still ends the line.
                if c == '\n' {
                    line.push('\n');
                }
                rest = &rest[c.len_utf8()..];
            }
        } else if rest.starts_with("/*") {
            depth = 1;
            line.push(' ');
            rest = &rest[2..];
        } else if rest.starts_with("//") {
            rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
        } else {
            line.push(c);
            rest = &rest[c.len_utf8()..];
        }
        if line.ends_with('\n') || rest.is_empty() {
            let words: Vec<&str> = line.split_whitespace().collect();
            if !words.is_empty() {
                out += &words.join(" ");
                out.push('\n');
            }
            line.clear();
        }
    }
    out
}

/// The groups of wavelengths of a spectrum: `GROUPS` in atmosphere.wgsl,
/// whose line this is.
const GROUPS: usize = 4;
const GROUPS_LINE: &str = "const GROUPS = 4u;";

/// The line that starts a loop over a spectrum's groups.
const LOOP: &str = "for (var k = 0u; k < GROUPS; k++) {";

/// `source`, a `strip`ped file, with each loop over a spectrum's groups
/// written out: its body once for each group, in a block of its own, the
/// group's number for `k`. A compiler would do it, but wgpu and the
/// browsers write a count into every loop, so that none runs for ever,
/// and a check into every index that is not a constant, and with those
/// Metal's does not: it holds every spectrum in memory.
fn unrolled(source: &str) -> Result<String, String> {
    let lines: Vec<&str> = source.lines().collect();
    if let Some(line) = lines.iter().find(|l| l.starts_with("const GROUPS") && **l != GROUPS_LINE) {
        return Err(format!("`{line}`, where the loops are written out for `{GROUPS_LINE}`"));
    }
    let mut out = String::new();
    let mut at = 0;
    while at < lines.len() {
        if lines[at] != LOOP {
            out += lines[at];
            out.push('\n');
            at += 1;
            continue;
        }
        // To the line that closes the loop's brace, alone on it.
        let mut depth = 1;
        let length = lines[at + 1..]
            .iter()
            .position(|line| {
                depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
                depth == 0
            })
            .filter(|n| lines[at + 1 + n] == "}")
            .ok_or("a loop over the groups that no line of its own closes")?;
        let body = &lines[at + 1..at + 1 + length];
        if body.iter().any(|line| ["#", "break", "continue", LOOP].iter().any(|word| line.contains(word))) {
            return Err(format!("a loop over the groups that is not written out: `{}`", body.join(" ")));
        }
        for group in 0..GROUPS {
            out += "{\n";
            for line in body {
                out += &with_word(line, "k", &format!("{group}u"));
                out.push('\n');
            }
            out += "}\n";
        }
        at += length + 2;
    }
    Ok(out)
}

/// `line` with `to` for each whole word `word`.
fn with_word(line: &str, word: &str, to: &str) -> String {
    let of_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    line.split_inclusive(|c| !of_word(c))
        .map(|part| {
            let name = part.trim_end_matches(|c| !of_word(c));
            if name == word { part.replacen(word, to, 1) } else { part.to_string() }
        })
        .collect()
}

fn main() -> Result<(), String> {
    let cli = Cli::parse();
    for path in &cli.shaders {
        let source = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let to = cli.out.join(path.file_name().ok_or(format!("{}: not a file", path.display()))?);
        let written = unrolled(&strip(&source)).map_err(|e| format!("{}: {e}", path.display()))?;
        std::fs::write(&to, written).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{strip, unrolled};

    #[test]
    fn a_loop_over_the_groups_is_written_out() {
        let source = "fn f() {\nfor (var k = 0u; k < GROUPS; k++) {\nlet ok = a[k] * b[4u + k];\nif ok > 0.0 {\ns[k] += ok;\n}\n}\nreturn;\n}\n";
        let group = |k: u32| format!("{{\nlet ok = a[{k}u] * b[4u + {k}u];\nif ok > 0.0 {{\ns[{k}u] += ok;\n}}\n}}\n");
        let written = (0..4).map(group).collect::<String>();
        assert_eq!(unrolled(source), Ok(format!("fn f() {{\n{written}return;\n}}\n")));
        // Other loops stay as they are.
        let other = "for (var i = 0u; i < 4u; i++) {\ns[i] = 0.0;\n}\n";
        assert_eq!(unrolled(other), Ok(other.into()));
        // No other number of groups, and no loop that leaves early.
        assert!(unrolled("const GROUPS = 5u;\n").is_err());
        assert!(unrolled("for (var k = 0u; k < GROUPS; k++) {\nbreak;\n}\n").is_err());
    }

    #[test]
    fn comments_and_layout_are_taken_out_and_lines_kept() {
        let source = "// A file.\n\n#if COUNT\n  var  n: u32; // counted\n#endif\nfn f(a: f32,\n     b: f32) -> f32 { /* the /* inner */ sum\n over two lines */ return a + b; }\n\t\n";
        assert_eq!(strip(source), "#if COUNT\nvar n: u32;\n#endif\nfn f(a: f32,\nb: f32) -> f32 {\nreturn a + b; }\n");
    }

    #[test]
    fn a_comment_or_a_layout_changed_changes_nothing() {
        let a = "fn f() -> f32 {\n    return 1.0 / 2.0; // half\n}\n";
        let b = "// Half.\nfn f() -> f32 {\n\n  return 1.0 / 2.0;\n}";
        assert_eq!(strip(a), strip(b));
        // A division is not a comment.
        assert!(strip(a).contains("1.0 / 2.0"));
    }
}
