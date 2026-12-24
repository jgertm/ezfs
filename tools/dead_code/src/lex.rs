//! Splits Rust and WGSL into names, strings and marks. It drops comments
//! and lifetimes. A number or a character is the mark `0`.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Token<'a> {
    Name(&'a str),
    /// With its quotes.
    String(&'a str),
    Mark(char),
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The length of the word that `text` starts with.
fn word(text: &str) -> usize {
    text.find(|c| !in_word(c)).unwrap_or(text.len())
}

/// The length of a comment, whose blocks nest.
fn comment(text: &str) -> usize {
    if text.starts_with("//") {
        return text.find('\n').unwrap_or(text.len());
    }
    let (mut depth, mut at) = (0, 0);
    let bytes = text.as_bytes();
    while at + 1 < bytes.len() {
        match &bytes[at..at + 2] {
            b"/*" => (depth, at) = (depth + 1, at + 2),
            b"*/" => (depth, at) = (depth - 1, at + 2),
            _ => at += 1,
        }
        if depth == 0 {
            return at;
        }
    }
    text.len()
}

/// The length of what `quote` opens and closes, with its escapes.
fn quoted(text: &str, quote: char) -> usize {
    let mut escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            _ if c == quote => return at + 1,
            _ => {}
        }
    }
    text.len()
}

/// The length of `"…"#`, `"…"##` and so on, after the `r##`.
fn raw(text: &str, hashes: usize) -> usize {
    let close = format!("\"{}", "#".repeat(hashes));
    text[1..].find(&close).map_or(text.len(), |at| 1 + at + close.len())
}

/// The token at the start of `text` and its length, but no token for
/// what is dropped.
fn next(text: &str) -> (Option<Token<'_>>, usize) {
    let Some(first) = text.chars().next() else { return (None, 0) };
    if text.starts_with("//") || text.starts_with("/*") {
        return (None, comment(text));
    }
    if first.is_whitespace() {
        return (None, first.len_utf8());
    }
    if first.is_ascii_digit() {
        return (Some(Token::Mark('0')), word(text));
    }
    if first == '"' {
        let length = quoted(text, '"');
        return (Some(Token::String(&text[..length])), length);
    }
    if first == '\'' {
        // `'a'` and `'\n'` are characters, `'a` is a lifetime.
        let mut after = text[1..].chars();
        return match (after.next(), after.next()) {
            (Some('\\'), _) | (Some(_), Some('\'')) => (Some(Token::Mark('0')), quoted(text, '\'')),
            _ => (None, 1 + word(&text[1..])),
        };
    }
    if in_word(first) {
        let length = word(text);
        let (name, rest) = text.split_at(length);
        let hashes = rest.len() - rest.trim_start_matches('#').len();
        return match name {
            "r" | "br" | "cr" if rest[hashes..].starts_with('"') => {
                let length = length + hashes + raw(&rest[hashes..], hashes);
                (Some(Token::String(&text[..length])), length)
            }
            "b" | "c" if rest.starts_with('"') => (Some(Token::String(&text[..length + quoted(rest, '"')])), length + quoted(rest, '"')),
            "b" if rest.starts_with('\'') => (Some(Token::Mark('0')), length + quoted(rest, '\'')),
            "r" if hashes == 1 && rest[1..].starts_with(in_word) => {
                let length = 2 + word(&rest[1..]);
                (Some(Token::Name(&text[2..length])), length)
            }
            _ => (Some(Token::Name(name)), length),
        };
    }
    (Some(Token::Mark(first)), first.len_utf8())
}

/// The tokens of `text`, each with its line.
pub fn lex(text: &str) -> Vec<(Token<'_>, usize)> {
    let (mut tokens, mut at, mut line) = (Vec::new(), 0, 1);
    while at < text.len() {
        let (token, length) = next(&text[at..]);
        tokens.extend(token.map(|token| (token, line)));
        line += text[at..at + length].bytes().filter(|b| *b == b'\n').count();
        at += length;
    }
    tokens
}
