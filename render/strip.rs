//! Writes the shaders as the site ships them and the programs hold
//! them (`//render:wgsl`): `strip` of each file.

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

fn main() -> Result<(), String> {
    let cli = Cli::parse();
    for path in &cli.shaders {
        let source = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let to = cli.out.join(path.file_name().ok_or(format!("{}: not a file", path.display()))?);
        std::fs::write(&to, strip(&source)).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::strip;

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
