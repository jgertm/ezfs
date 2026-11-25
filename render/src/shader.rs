//! Shader variants, and how large a shader is.
//!
//! The renderer builds its scene's shaders twice: once to draw, and once
//! to count how much of the picture each draw shades (`Counting` in
//! gpu.rs), where every fragment writes 1 instead of its colour. The few
//! lines that differ are marked in the WGSL with three directives, each
//! alone on its line:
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

/// How large a fragment shader is.
///
/// Counted from the shader as naga reads it, not measured: a number that
/// is the same on every machine and grows when the shader does. Each
/// function is counted in full wherever it is called, both sides of
/// every branch are counted, and a loop's body is counted once however
/// often it runs. A GPU's compiler will do better than that in places
/// and the loop will cost more, so this ranks shaders and shows growth;
/// it is not a time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FragmentCost {
    /// Arithmetic, comparisons, selections, built-in functions,
    /// derivatives and texture reads.
    pub operations: u32,
    /// Of those, the texture samples and loads.
    pub texture_reads: u32,
}

/// What a function does itself, and which functions it calls.
fn own_cost(function: &naga::Function) -> (FragmentCost, Vec<naga::Handle<naga::Function>>) {
    use naga::{Expression as E, Statement as S};

    let mut cost = FragmentCost::default();
    for (_, expression) in function.expressions.iter() {
        match expression {
            E::ImageSample { .. } | E::ImageLoad { .. } => {
                cost.operations += 1;
                cost.texture_reads += 1;
            }
            E::Unary { .. }
            | E::Binary { .. }
            | E::Select { .. }
            | E::Derivative { .. }
            | E::Relational { .. }
            | E::Math { .. }
            | E::As { .. } => cost.operations += 1,
            _ => {}
        }
    }
    fn calls(block: &naga::Block, found: &mut Vec<naga::Handle<naga::Function>>) {
        for statement in block.iter() {
            match statement {
                S::Call { function, .. } => found.push(*function),
                S::Block(block) => calls(block, found),
                S::If { accept, reject, .. } => {
                    calls(accept, found);
                    calls(reject, found);
                }
                S::Switch { cases, .. } => cases.iter().for_each(|case| calls(&case.body, found)),
                S::Loop { body, continuing, .. } => {
                    calls(body, found);
                    calls(continuing, found);
                }
                _ => {}
            }
        }
    }
    let mut called = Vec::new();
    calls(&function.body, &mut called);
    (cost, called)
}

/// The size of a module's fragment shader, or None if it has none.
pub fn fragment_cost(module: &naga::Module) -> Option<FragmentCost> {
    // WGSL has no recursion, so this ends.
    fn total(module: &naga::Module, function: &naga::Function) -> FragmentCost {
        let (mut cost, called) = own_cost(function);
        for callee in called {
            let inner = total(module, &module.functions[callee]);
            cost.operations += inner.operations;
            cost.texture_reads += inner.texture_reads;
        }
        cost
    }
    let entry = module
        .entry_points
        .iter()
        .find(|entry| entry.stage == naga::ShaderStage::Fragment)?;
    Some(total(module, &entry.function))
}

#[cfg(test)]
mod tests {
    use super::{FragmentCost, fragment_cost, preprocess};

    fn cost(source: &str) -> Option<FragmentCost> {
        fragment_cost(&naga::front::wgsl::parse_str(source).expect("valid WGSL"))
    }

    #[test]
    fn a_fragment_shader_is_counted_with_what_it_calls() {
        // A multiplication here, and in `twice` an addition, each time
        // it is called; one texture load.
        let source = "
            @group(0) @binding(0) var image: texture_2d<f32>;
            fn twice(x: f32) -> f32 { return x + x; }
            @vertex fn vs() -> @builtin(position) vec4f { return vec4f(sin(1.0) * 2.0); }
            @fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
                let texel = textureLoad(image, vec2i(0), 0);
                return texel * twice(twice(at.x));
            }";
        assert_eq!(cost(source), Some(FragmentCost { operations: 4, texture_reads: 1 }));
        assert_eq!(cost("@vertex fn vs() -> @builtin(position) vec4f { return vec4f(0.0); }"), None);
    }

    #[test]
    fn branches_and_loops_are_counted_once() {
        let source = "
            fn f(x: f32) -> f32 { return sqrt(x); }
            @fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
                var sum = 0.0;
                for (var i = 0; i < 8; i++) { sum += f(at.x); }
                if at.y > 1.0 { sum = f(sum); } else { sum = -sum; }
                return vec4f(sum);
            }";
        // i < 8, i++, sum +=, two square roots, the comparison, the
        // negation.
        let counted = cost(source).unwrap();
        assert_eq!(counted.texture_reads, 0);
        assert_eq!(counted.operations, 7, "{counted:?}");
    }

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
