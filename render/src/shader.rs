//! Shader variants.
//!
//! The renderer draws the same scene on WebGPU and on WebGL2, which
//! differ in a few places: how depth is kept, and whether the surface
//! encodes colours itself. Those places are marked in the WGSL with
//! three directives, each alone on its line:
//!
//! ```text
//! #if NAME
//! ... kept when NAME is defined ...
//! #else
//! ... kept when it is not ...
//! #endif
//! ```
//!
//! `#else` is optional and blocks nest. That is all there is: no values,
//! no expressions, no includes. The names in use are listed where they
//! are defined, in `gpu::defines`.

/// Returns `source` with the blocks for names not in `defined` blanked
/// out. Lines are blanked, not removed, so that the line numbers in a
/// compiler's error still point into the file as written.
pub fn preprocess(source: &str, defined: &[&str]) -> Result<String, String> {
    // For every block that is open: whether its lines are kept, and
    // whether its `#else` has been seen.
    let mut open: Vec<(bool, bool)> = Vec::new();
    let mut out = String::with_capacity(source.len());
    for (number, line) in source.lines().enumerate() {
        let at = |message: &str| format!("line {}: {message}", number + 1);
        let mut words = line.split_whitespace();
        let directive = words.next().filter(|word| word.starts_with('#'));
        match directive {
            Some("#if") => {
                let name = words.next().ok_or_else(|| at("#if needs a name"))?;
                open.push((defined.contains(&name), false));
            }
            Some("#else") => {
                let (keep, seen) = open.last_mut().ok_or_else(|| at("#else without #if"))?;
                if *seen {
                    return Err(at("a second #else"));
                }
                (*keep, *seen) = (!*keep, true);
            }
            Some("#endif") => {
                open.pop().ok_or_else(|| at("#endif without #if"))?;
            }
            Some(other) => return Err(at(&format!("unknown directive {other}"))),
            None => {
                if open.iter().all(|(keep, _)| *keep) {
                    out.push_str(line);
                }
            }
        }
        out.push('\n');
    }
    if open.is_empty() {
        Ok(out)
    } else {
        Err("#if without #endif".into())
    }
}

#[cfg(test)]
mod tests {
    use super::preprocess;

    const SOURCE: &str = "a\n#if X\nb\n  #if Y\nc\n  #endif\n#else\nd\n#endif\ne\n";

    #[test]
    fn keeps_the_blocks_of_defined_names_and_the_line_numbers() {
        assert_eq!(preprocess(SOURCE, &[]).unwrap(), "a\n\n\n\n\n\n\nd\n\ne\n");
        assert_eq!(preprocess(SOURCE, &["X"]).unwrap(), "a\n\nb\n\n\n\n\n\n\ne\n");
        assert_eq!(preprocess(SOURCE, &["X", "Y"]).unwrap(), "a\n\nb\n\nc\n\n\n\n\ne\n");
        // A name defined inside a block that is not kept changes nothing.
        assert_eq!(preprocess(SOURCE, &["Y"]).unwrap(), preprocess(SOURCE, &[]).unwrap());
    }

    #[test]
    fn rejects_what_it_does_not_understand() {
        for bad in ["#if X\n", "#endif\n", "#else\n", "#if X\n#else\n#else\n#endif\n", "#if\n#endif\n", "#define X\n"] {
            assert!(preprocess(bad, &[]).is_err(), "{bad:?}");
        }
    }
}
