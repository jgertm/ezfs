//! The texts in the project's sources, for the checks of the build: the string
//! literals of Rust, the lines of the tutorial's scripts, the texts of the
//! page, and those of the TOML files whose words a player sees.

use std::path::Path;

/// The texts of a file, by its kind: (line, value).
pub fn texts(path: &Path, text: &str) -> Vec<(usize, String)> {
    match path.extension().and_then(|e| e.to_str()) {
        // The names on the devices are strings too (input/devices/).
        Some("rs" | "json") => literals(text),
        Some("md") => script(text),
        Some("html") => page(text),
        Some("toml") => table(text),
        _ => panic!("{}: no texts in a file of this kind", path.display()),
    }
}

/// The texts of a page: what an element with `data-say` holds, and what a
/// script says, `say("...")`.
pub fn page(text: &str) -> Vec<(usize, String)> {
    let between = |line: &str, open: &str, close: char| -> Vec<String> {
        line.split(open).skip(1).filter_map(|rest| rest.split_once(close)).map(|(text, _)| text.to_string()).collect()
    };
    let of = |line: &str| {
        let held = line.split("data-say").skip(1).filter_map(|rest| rest.split_once('>')?.1.split_once('<')).map(|(text, _)| text.to_string());
        held.chain(between(line, "say(\"", '"')).collect::<Vec<_>>()
    };
    text.lines().enumerate().flat_map(|(n, line)| of(line).into_iter().map(move |text| (n + 1, text.replace("\\n", "\n")))).collect()
}

/// The words for a player in the credits of a module (`use`, `changes`) and
/// in an airframe's file (the names of its armaments, stations, tanks and
/// limits).
pub fn table(text: &str) -> Vec<(usize, String)> {
    let named = ["[[armament]]", "[[loading.station]]", "[[loading.limit]]"];
    let mut section = "";
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.starts_with('[') {
            section = line.trim();
        }
        if let Some(sides) = line.strip_prefix("sides = [") {
            out.extend(sides.split('"').skip(1).step_by(2).map(|side| (n + 1, side.to_string())));
        }
        let Some((key, value)) = line.split_once(" = \"") else { continue };
        if matches!(key.trim(), "use" | "changes") && section == "[[source]]" || key.trim() == "name" && named.contains(&section) {
            out.push((n + 1, value.rsplit_once('"').map_or(value, |(value, _)| value).to_string()));
        }
    }
    out
}

/// The drawn lines of a script in the tutorial's format
/// (`session/src/tutorial.md`): the words after `keys:`, `mouse:`,
/// `pad:`, `stick:`, `touch:` and `text:`, (line, value).
pub fn script(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter_map(|(n, line)| {
            let (kind, words) = line.split_once(": ")?;
            matches!(kind, "keys" | "mouse" | "pad" | "stick" | "touch" | "text").then(|| (n + 1, words.to_string()))
        })
        .collect()
}

/// The string literals of Rust source `text`: (line, value).
pub fn literals(text: &str) -> Vec<(usize, String)> {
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
                            'n' => value.push('\n'),
                            't' | 'r' | '0' => {}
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

#[cfg(test)]
mod tests {
    use super::{literals, page, script, table};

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

    #[test]
    fn reads_the_texts_of_a_page_and_a_table() {
        let html = "<p>no</p>\n<a data-say href=\"\">Reload</a> <b data-say>Go</b>\nx = say(\"Stopped.\");";
        assert_eq!(page(html), vec![(2, "Reload".to_string()), (2, "Go".to_string()), (3, "Stopped.".to_string())]);
        let toml = "[[loading.station]]\nname = \"Pilot\"\n[x]\nname = \"no\"\n[[source]]\nname = \"no\"\nuse = \"The \\\"land\\\".\"";
        assert_eq!(table(toml).len(), 2);
    }
}
